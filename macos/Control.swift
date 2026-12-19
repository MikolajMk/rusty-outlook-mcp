import Foundation
import Darwin

enum Policy: String, Codable, CaseIterable {
    case headers, restricted, strict, full

    var title: String {
        switch self {
        case .headers: "Tylko nagłówki"
        case .restricted: "Ograniczony"
        case .strict: "Pytaj za każdym razem"
        case .full: "Pełny odczyt"
        }
    }

    var description: String {
        switch self {
        case .headers: "Tylko widoczna lista. Bez treści i szukania."
        case .restricted: "Nagłówki od razu. Zgoda na każdy mail i wyszukanie."
        case .strict: "Sprawdzaj też każdy wynik przed przekazaniem."
        case .full: "Odczyt i szukanie bez pytań przez 10 minut."
        }
    }

    var symbol: String {
        switch self {
        case .headers: "list.bullet"
        case .restricted: "checkmark.shield"
        case .strict: "hand.raised"
        case .full: "lock.open"
        }
    }
}

struct Entry: Decodable, Equatable {
    let time: TimeInterval
    let operation, outcome: String
    var description: String {
        switch operation {
        case "list": "Lista nagłówków"
        case "search": "Wyszukiwanie"
        case "read": "Odczyt wiadomości"
        case "start": "Otwarcie sesji"
        case "close": "Zamknięcie sesji"
        case "pause": "Wstrzymanie"
        case "resume": "Wznowienie"
        default: Policy(rawValue: operation)?.title ?? "Zmiana uprawnień"
        }
    }
    var result: String {
        switch outcome {
        case "ok": "OK"
        case "denied": "Odmowa"
        case "cancelled": "Anulowano"
        case "expired": "Koniec 10 min"
        default: "Błąd"
        }
    }
}

enum Phase: String, Decodable { case closed, requested, starting, running, closing }

struct Snapshot: Decodable, Equatable, Identifiable {
    let pid: Int32
    let revision, version: String
    let phase: Phase
    let policy: Policy
    // Older stdio processes can remain alive until their host reconnects.
    let shared: Bool?
    var isShared: Bool { shared == true }
    var clientLabel: String { isShared ? "Wspólna sesja HTTP" : "Lokalny proces · PID \(pid)" }
    let accepted, paused: Bool
    let remaining, fullRemaining: Int?
    let state, error: String?
    let history: [Entry]
    var id: Int32 { pid }
    var active: Bool { phase == .running }
    var status: String {
        if paused { return "Dostęp wstrzymany" }
        switch phase {
        case .closed: return error == nil ? "Sesja zamknięta" : "Nie udało się otworzyć Chrome"
        case .requested: return "Agent prosi o otwarcie sesji"
        case .starting: return "Otwieranie Outlooka…"
        case .closing: return "Zamykanie sesji…"
        case .running:
            switch state {
            case "mail_list": return "Skrzynka gotowa"
            case "sign_in": return "Zaloguj się w Chrome"
            case "network_error": return "Brak połączenia"
            case "outside_mail", "outside_outlook": return "Otwórz pocztę w oknie Outlooka"
            default: return "Czekam na widok poczty"
            }
        }
    }
}

struct Command: Encodable, Sendable {
    enum Action: String, Encodable { case status, start, select, pause, resume, end }
    let action: Action
    var revision: String?
    var policy: Policy?
}

// The IPC protocol carries state and owner actions only. Socket I/O stays off
// the main actor. Never trust an arbitrary process that created a .sock file.
actor Control {
    private let directory = FileManager.default.homeDirectoryForCurrentUser
        .appendingPathComponent(".rusty-outlook-mcp", isDirectory: true)
    private let binary = Bundle.main.bundleURL.appendingPathComponent("Contents/MacOS/outlook-mcp")
        .resolvingSymlinksInPath().path

    func scan() -> [Snapshot] {
        let names = (try? FileManager.default.contentsOfDirectory(atPath: directory.path)) ?? []
        return names.compactMap { name -> Snapshot? in
            guard name.hasSuffix(".sock"), let pid = Int32(name.dropLast(5)), pid > 0 else { return nil }
            return request(pid, Command(action: .status))
        }.sorted { $0.isShared != $1.isShared ? $0.isShared : $0.pid < $1.pid }
    }

    private func trusted(_ fd: Int32, pid: Int32) -> Bool {
        var peer: Int32 = 0
        var size = socklen_t(MemoryLayout<Int32>.size)
        var uid: uid_t = 0
        var gid: gid_t = 0
        guard getpeereid(fd, &uid, &gid) == 0, uid == geteuid(),
              getsockopt(fd, 0, LOCAL_PEERPID, &peer, &size) == 0, pid == peer else { return false }
        var path = [CChar](repeating: 0, count: 4096)
        let count = proc_pidpath(pid, &path, UInt32(path.count))
        guard count > 0 else { return false }
        return path.withUnsafeBufferPointer { String(cString: $0.baseAddress!) } == binary
    }

    func request(_ pid: Int32, _ command: Command) -> Snapshot? {
        let fd = socket(AF_UNIX, SOCK_STREAM, 0)
        guard fd >= 0 else { return nil }
        defer { close(fd) }
        var timeout = timeval(tv_sec: 0, tv_usec: 400_000)
        var flag: Int32 = 1
        for opt in [SO_RCVTIMEO, SO_SNDTIMEO] {
            guard setsockopt(fd, SOL_SOCKET, opt, &timeout, socklen_t(MemoryLayout<timeval>.size)) == 0 else { return nil }
        }
        guard setsockopt(fd, SOL_SOCKET, SO_NOSIGPIPE, &flag, socklen_t(MemoryLayout<Int32>.size)) == 0 else { return nil }
        var address = sockaddr_un()
        address.sun_family = sa_family_t(AF_UNIX)
        address.sun_len = UInt8(MemoryLayout<sockaddr_un>.size)
        let path = directory.appendingPathComponent("\(pid).sock").path.utf8CString
        guard path.count <= MemoryLayout.size(ofValue: address.sun_path) else { return nil }
        withUnsafeMutableBytes(of: &address.sun_path) { $0.copyBytes(from: path.map { UInt8(bitPattern: $0) }) }
        let connected = withUnsafePointer(to: &address) { ptr in
            ptr.withMemoryRebound(to: sockaddr.self, capacity: 1) {
                Darwin.connect(fd, $0, socklen_t(MemoryLayout<sockaddr_un>.size))
            }
        }
        guard connected == 0, trusted(fd, pid: pid), var data = try? JSONEncoder().encode(command) else { return nil }
        data.append(10)
        guard data.withUnsafeBytes({ Darwin.write(fd, $0.baseAddress!, $0.count) }) == data.count else { return nil }
        var reply = Data()
        var bytes = [UInt8](repeating: 0, count: 4096)
        while reply.count < 8192 {
            let count = Darwin.read(fd, &bytes, bytes.count)
            guard count > 0 else { return nil }
            reply.append(contentsOf: bytes.prefix(count))
            if reply.last == 10 { break }
        }
        guard reply.last == 10 else { return nil }
        let decoder = JSONDecoder()
        decoder.keyDecodingStrategy = .convertFromSnakeCase
        guard let snapshot = try? decoder.decode(Snapshot.self, from: reply), snapshot.pid == pid else { return nil }
        return snapshot
    }
}
