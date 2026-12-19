import Foundation
import Darwin

enum Policy: String, Codable, CaseIterable {
    case headers, full

    init(from decoder: Decoder) throws {
        let container = try decoder.singleValueContainer()
        let raw = try container.decode(String.self)
        guard let policy = Policy(rawValue: raw == "restricted" ? "headers" : raw) else {
            throw DecodingError.dataCorruptedError(in: container, debugDescription: "Unknown access mode")
        }
        self = policy
    }

    var title: String {
        switch self {
        case .headers: "Headers"
        case .full: "Full Access"
        }
    }

    var description: String {
        switch self {
        case .headers: "Sender, subject and date"
        case .full: "Browse folders, search and read"
        }
    }

    var symbol: String {
        switch self {
        case .headers: "list.bullet"
        case .full: "lock.open"
        }
    }
}

struct Entry: Decodable, Equatable {
    let time: TimeInterval
    let operation, outcome: String
    var description: String {
        switch operation {
        case "list": "List headers"
        case "search": "Search"
        case "navigate": "Change view"
        case "folders": "List folders"
        case "read": "Read message"
        case "start": "Open session"
        case "close": "End session"
        case "sign_out": "Sign out"
        default: Policy(rawValue: operation)?.title ?? "Change access"
        }
    }
    var result: String {
        switch outcome {
        case "ok": "OK"
        case "denied": "Denied"
        case "cancelled": "Cancelled"
        case "idle": "1 hour idle"
        case "reauth": "Sign-in required"
        default: "Error"
        }
    }
}

enum Phase: String, Decodable {
    case closed, requested, starting, running, closing, signingOut = "signing_out"

    var changing: Bool { self == .starting || self == .closing || self == .signingOut }
}

struct Snapshot: Decodable, Equatable, Identifiable {
    let pid: Int32
    let revision, version: String
    let phase: Phase
    let policy: Policy
    // Older stdio processes can remain alive until their host reconnects.
    let shared: Bool?
    var isShared: Bool { shared == true }
    var clientLabel: String { isShared ? "Shared HTTP" : "stdio · PID \(pid)" }
    let accepted: Bool
    let savedProfile: Bool?
    let background, canShow: Bool?
    let chromePid: Int32?
    var canSignOut: Bool {
        active || phase == .starting || (isShared && savedProfile == true && (phase == .closed || phase == .requested))
    }
    var signedIn: Bool { active && state == "mail_list" }
    let state, error: String?
    let history: [Entry]
    var id: Int32 { pid }
    var active: Bool { phase == .running }
    var status: String {
        switch phase {
        case .closed:
            if error == "sign_out_failed" { return "Sign-out failed" }
            if error == "profile_unavailable" { return "Profile unavailable" }
            if error == "network_error" { return "Offline" }
            if error != nil { return "Chrome unavailable" }
            return canSignOut ? "Profile saved" : "Signed out"
        case .signingOut: return "Signing out…"
        case .requested: return "Sign-in requested"
        case .starting: return background == true ? "Reconnecting…" : "Opening…"
        case .closing: return "Closing…"
        case .running:
            if background == true && !signedIn {
                if state == "network_error" { return "Offline" }
                return canShow == true ? "Sign-in may be needed" : "Reconnecting…"
            }
            switch state {
            case "mail_list": return "Signed in"
            case "sign_in": return "Sign in via Chrome"
            case "network_error": return "Offline"
            case "outside_mail", "outside_outlook": return "Open mail in Outlook"
            default: return "Waiting for mail"
            }
        }
    }
}

struct Command: Encodable, Sendable {
    enum Action: String, Encodable { case status, start, show, select, end, signOut = "sign_out" }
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

// Only manage the existing per-user LaunchAgent. Never run shell commands or
// accept a label, path, or port from an MCP client.
extension Control {
    private static let service = "com.github.mikolajmk.rusty-outlook-mcp.http"
    private var serviceFile: URL {
        FileManager.default.homeDirectoryForCurrentUser
            .appendingPathComponent("Library/LaunchAgents/\(Self.service).plist")
    }
    var serviceInstalled: Bool {
        guard let data = try? Data(contentsOf: serviceFile),
              let plist = try? PropertyListSerialization.propertyList(from: data, format: nil) as? [String: Any]
        else { return false }
        return plist["Label"] as? String == Self.service &&
            plist["ProgramArguments"] as? [String] == [binary, "http"]
    }

    func setHTTP(running: Bool) -> Bool {
        guard serviceInstalled else { return false }
        let domain = "gui/\(geteuid())"
        let task = Process()
        task.executableURL = URL(fileURLWithPath: "/bin/launchctl")
        task.arguments = running ? ["bootstrap", domain, serviceFile.path] : ["bootout", "\(domain)/\(Self.service)"]
        task.standardOutput = FileHandle.nullDevice
        task.standardError = FileHandle.nullDevice
        do { try task.run() } catch { return false }
        task.waitUntilExit()
        return task.terminationStatus == 0
    }
}
