//! Local control endpoint. No mail data, credentials or URLs cross this socket.
//! Only the menu executable beside the running server may issue owner commands.
use super::{Command, Controller};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{DirBuilderExt, FileTypeExt, MetadataExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::Duration;
use std::{fs, thread};

pub struct Listener {
    path: PathBuf,
    stop: Arc<AtomicBool>,
    thread: Option<thread::JoinHandle<()>>,
}
pub(crate) fn private_dir(home: &Path) -> io::Result<PathBuf> {
    let dir = home.join(".rusty-outlook-mcp");
    if let Err(e) = fs::DirBuilder::new().mode(0o700).create(&dir)
        && e.kind() != io::ErrorKind::AlreadyExists
    {
        return Err(e);
    }
    let meta = dir.symlink_metadata()?;
    // SAFETY: geteuid has no preconditions.
    if !meta.is_dir() || meta.uid() != unsafe { libc::geteuid() } || meta.mode() & 0o077 != 0 {
        return Err(io::Error::other("Unsafe Outlook MCP control directory"));
    }
    Ok(dir)
}
fn trusted(stream: &UnixStream, expected: &Path) -> bool {
    let fd = stream.as_raw_fd();
    let (mut uid, mut gid, mut pid) = (0, 0, 0i32);
    let mut size = std::mem::size_of_val(&pid) as libc::socklen_t;
    let mut buf = [0u8; 4096];
    // SAFETY: fd is borrowed from a connected UnixStream. The pointers refer
    // to initialized, writable storage of the lengths passed to Darwin.
    let len = unsafe {
        if libc::getpeereid(fd, &mut uid, &mut gid) != 0
            || uid != libc::geteuid()
            || libc::getsockopt(
                fd,
                0,
                libc::LOCAL_PEERPID,
                (&mut pid as *mut i32).cast(),
                &mut size,
            ) != 0
            || size as usize != std::mem::size_of_val(&pid)
            || pid <= 0
        {
            return false;
        }
        libc::proc_pidpath(pid, buf.as_mut_ptr().cast(), buf.len() as u32)
    };
    len > 0 && buf.split(|&v| v == 0).next() == Some(expected.as_os_str().as_encoded_bytes())
}
fn serve(stream: UnixStream, expected: &Path, controller: &Controller) -> io::Result<()> {
    if !trusted(&stream, expected) {
        return Ok(());
    }
    stream.set_read_timeout(Some(Duration::from_millis(300)))?;
    stream.set_write_timeout(Some(Duration::from_millis(300)))?;
    let mut bytes = Vec::new();
    BufReader::new((&stream).take(512)).read_until(b'\n', &mut bytes)?;
    if bytes.last() != Some(&b'\n') {
        return Ok(());
    }
    let Ok(command) = serde_json::from_slice::<Command>(&bytes) else {
        return Ok(());
    };
    let mut response = serde_json::to_vec(&controller.handle(command))?;
    response.push(b'\n');
    (&stream).write_all(&response)
}
impl Listener {
    pub fn start(controller: Controller) -> io::Result<Self> {
        let exe = std::env::current_exe()?.canonicalize()?;
        let menu = exe.with_file_name("OutlookMCPMenu").canonicalize()?;
        let bundle = exe
            .ancestors()
            .nth(3)
            .ok_or_else(|| io::Error::other("Missing menu app"))?;
        if bundle.extension().is_none_or(|v| v != "app") || menu.parent() != exe.parent() {
            return Err(io::Error::other(
                "Run --menu from the installed Outlook MCP app",
            ));
        }
        let home = std::env::var_os("HOME").ok_or_else(|| io::Error::other("Missing home"))?;
        let path = private_dir(Path::new(&home))?.join(format!("{}.sock", std::process::id()));
        if path
            .symlink_metadata()
            .is_ok_and(|m| m.file_type().is_socket())
        {
            fs::remove_file(&path)?;
        }
        let socket = UnixListener::bind(&path)?;
        let stop = Arc::new(AtomicBool::new(false));
        let done = stop.clone();
        let thread = thread::Builder::new()
            .name("outlook-menu".into())
            .spawn(move || {
                for incoming in socket.incoming() {
                    if done.load(Ordering::Acquire) {
                        break;
                    }
                    if let Ok(stream) = incoming {
                        let _ = serve(stream, &menu, &controller);
                    }
                }
            })?;
        let listener = Self {
            path,
            stop,
            thread: Some(thread),
        };
        let status = std::process::Command::new("/usr/bin/open")
            .args(["-g", "-j"])
            .arg(bundle)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()?;
        if !status.success() {
            return Err(io::Error::other("Cannot start Outlook MCP menu"));
        }
        Ok(listener)
    }
}
impl Drop for Listener {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        let _ = UnixStream::connect(&self.path);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        let _ = fs::remove_file(&self.path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{PermissionsExt, symlink};
    #[test]
    fn refuses_links_and_shared_directories() {
        let home = tempfile::tempdir().unwrap();
        let dir = private_dir(home.path()).unwrap();
        assert_eq!(dir.metadata().unwrap().mode() & 0o777, 0o700);
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(private_dir(home.path()).is_err());
        fs::remove_dir(&dir).unwrap();
        symlink(home.path(), dir).unwrap();
        assert!(private_dir(home.path()).is_err());
    }
    #[test]
    fn verifies_actual_socket_peer_and_rejects_unexpected_executables() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("m");
        let listener = UnixListener::bind(&path).unwrap();
        let mut client = UnixStream::connect(&path).unwrap();
        let (server, _) = listener.accept().unwrap();
        let exe = std::env::current_exe().unwrap().canonicalize().unwrap();
        assert!(!trusted(&server, Path::new("/usr/bin/false")));
        assert!(trusted(&server, &exe));
        client.write_all(b"{\"action\":\"status\"}\n").unwrap();
        serve(server, &exe, &Controller::default()).unwrap();
        let response: serde_json::Value = serde_json::from_reader(client).unwrap();
        assert_eq!(response["phase"], "closed");
    }
}
