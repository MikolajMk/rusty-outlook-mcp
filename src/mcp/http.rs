//! One loopback listener owns one mailbox worker. RMCP handles the transport
//! and protocol negotiation. Disconnecting an HTTP client never closes mail.
use super::{MAX_LINE, Mode, Outlook, Queue, Worker};
use crate::menu::private_dir;
use http_body_util::{BodyExt, Full, combinators::BoxBody};
use hyper::{
    Request, Response, StatusCode,
    body::{Bytes, Incoming},
    header,
    server::conn::http1,
    service::service_fn,
};
use hyper_util::rt::{TokioIo, TokioTimer};
use rmcp::transport::streamable_http_server::{
    StreamableHttpServerConfig, StreamableHttpService, session::never::NeverSessionManager,
};
use std::convert::Infallible;
use std::fs::OpenOptions;
use std::io::{self, Read, Write};
use std::net::Ipv4Addr;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use subtle::ConstantTimeEq;
use tokio::{net::TcpListener, task::JoinSet, time::timeout};

const PORT: u16 = 40617;
const MAX_CONNECTIONS: usize = 32;
// The service is loopback-only. Do not spend the full header deadline on a
// speculative socket that has not sent even the start of an HTTP request.
const FIRST_BYTE: Duration = Duration::from_millis(750);
const MAX_LIFETIME: Duration = Duration::from_secs(110);
type Reply = Response<BoxBody<Bytes, Infallible>>;
type Service = StreamableHttpService<Outlook, NeverSessionManager>;

fn token_path() -> io::Result<PathBuf> {
    let home = std::env::var_os("HOME").ok_or_else(|| io::Error::other("Missing home"))?;
    Ok(private_dir(Path::new(&home))?.join("http.token"))
}

// Neither command arguments nor the launch agent contain the bearer credential.
struct Token([u8; 64]);
impl Token {
    fn load(path: &Path) -> io::Result<Self> {
        let mut file = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(path)?;
        let meta = file.metadata()?;
        // SAFETY: geteuid has no preconditions.
        if !meta.is_file()
            || meta.uid() != unsafe { libc::geteuid() }
            || meta.mode() & 0o777 != 0o600
            || meta.nlink() != 1
            || meta.len() != 64
        {
            return Err(io::Error::other("Invalid local token file or permissions"));
        }
        let mut token = [0; 64];
        file.read_exact(&mut token)?;
        if !token.iter().all(u8::is_ascii_hexdigit) {
            return Err(io::Error::other("Invalid local token"));
        }
        Ok(Self(token))
    }
    fn create(path: &Path) -> io::Result<()> {
        match Self::load(path) {
            Ok(_) => return Ok(()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
        let mut secret = [0; 32];
        getrandom::fill(&mut secret).map_err(|_| io::Error::other("Randomness unavailable"))?;
        let mut file = tempfile::NamedTempFile::new_in(
            path.parent()
                .ok_or_else(|| io::Error::other("Missing token directory"))?,
        )?;
        file.as_file()
            .set_permissions(std::fs::Permissions::from_mode(0o600))?;
        for byte in secret {
            write!(file, "{byte:02x}")?;
        }
        file.as_file().sync_all()?;
        file.persist_noclobber(path).map_err(|e| e.error)?;
        Self::load(path).map(|_| ())
    }
    fn accepts(&self, headers: &hyper::HeaderMap) -> bool {
        let mut values = headers.get_all(header::AUTHORIZATION).iter();
        let Some(value) = values.next() else {
            return false;
        };
        if values.next().is_some() {
            return false;
        }
        let Some((scheme, token)) = value.as_bytes().split_at_checked(7) else {
            return false;
        };
        scheme.eq_ignore_ascii_case(b"Bearer ") && bool::from(self.0.ct_eq(token))
    }
}

pub fn init() -> io::Result<()> {
    Token::create(&token_path()?)
}

struct Endpoint {
    token: Token,
    authority: String,
    service: Service,
}
impl Endpoint {
    fn new(port: u16, token: Token, worker: Queue) -> Self {
        let authority = format!("127.0.0.1:{port}");
        let config = StreamableHttpServerConfig::default()
            .with_allowed_hosts([authority.clone()])
            .enforce_origin_validation()
            .with_legacy_session_mode(false)
            .with_json_response(true)
            .with_max_request_body_bytes(MAX_LINE);
        let service = StreamableHttpService::new(
            move || {
                Ok(Outlook {
                    mode: Mode::Http,
                    worker: worker.clone(),
                })
            },
            Arc::new(NeverSessionManager::default()),
            config,
        );
        Self {
            token,
            authority,
            service,
        }
    }

    async fn handle(&self, mut req: Request<Incoming>) -> Reply {
        let headers = req.headers();
        if req.uri().path() != "/mcp"
            || req.uri().query().is_some()
            || req.uri().authority().is_some()
        {
            return empty(StatusCode::NOT_FOUND);
        }
        if headers.get_all(header::HOST).iter().count() != 1
            || headers
                .get(header::HOST)
                .is_none_or(|v| v.as_bytes() != self.authority.as_bytes())
            || headers.contains_key(header::ORIGIN)
            || headers
                .keys()
                .any(|k| k.as_str() == "forwarded" || k.as_str().starts_with("x-forwarded-"))
        {
            return empty(StatusCode::FORBIDDEN);
        }
        if !self.token.accepts(headers) {
            let mut denied = empty(StatusCode::UNAUTHORIZED);
            denied.headers_mut().insert(
                header::WWW_AUTHENTICATE,
                header::HeaderValue::from_static("Bearer realm=\"outlook-mcp\""),
            );
            return denied;
        }
        // Do not put authorization material in MCP context extensions.
        req.headers_mut().remove(header::AUTHORIZATION);
        self.service.handle(req).await
    }
}
fn empty(status: StatusCode) -> Reply {
    let mut reply = Response::new(Full::new(Bytes::new()).boxed());
    *reply.status_mut() = status;
    reply
}
async fn listen(socket: TcpListener, token: Token, worker: Queue) -> io::Result<()> {
    let addr = socket.local_addr()?;
    if addr.ip() != Ipv4Addr::LOCALHOST {
        return Err(io::Error::other("Loopback required"));
    }
    let endpoint = Arc::new(Endpoint::new(addr.port(), token, worker));
    let mut tasks = JoinSet::new();
    loop {
        tokio::select! {
            _=tasks.join_next(),if !tasks.is_empty()=>{},
            connection=socket.accept(),if tasks.len()<MAX_CONNECTIONS=>{
                let (stream,peer)=connection?;
                if !peer.ip().is_loopback(){continue}
                let endpoint=endpoint.clone();
                tasks.spawn(async move{
                    if !matches!(timeout(FIRST_BYTE, stream.peek(&mut [0])).await, Ok(Ok(1))) {
                        return;
                    }
                    let handler=service_fn(move|request|{
                        let endpoint=endpoint.clone();
                        async move{
                            let mut reply=endpoint.handle(request).await;
                            reply.headers_mut().insert(header::CACHE_CONTROL,header::HeaderValue::from_static("no-store"));
                            Ok::<_,Infallible>(reply)
                        }
                    });
                    let connection=http1::Builder::new().timer(TokioTimer::new())
                        .keep_alive(false).header_read_timeout(Duration::from_secs(5))
                        .max_headers(64).max_buf_size(32*1024)
                        .serve_connection(TokioIo::new(stream),handler);
                    let _=timeout(MAX_LIFETIME,connection).await;
                });
            }
        }
    }
}

pub fn serve() -> io::Result<()> {
    let token = Token::load(&token_path()?)?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    runtime.block_on(async move {
        let socket = TcpListener::bind((Ipv4Addr::LOCALHOST, PORT)).await?;
        let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
        let (_worker, queue) = Worker::spawn(Mode::Http)?;
        tokio::select! {
            result=listen(socket,token,queue)=>result,
            _=term.recv()=>Ok(()),
            _=tokio::signal::ctrl_c()=>Ok(()),
        }
    })
}

#[cfg(test)]
mod tests;
