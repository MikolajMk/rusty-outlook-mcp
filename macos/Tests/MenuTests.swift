import AppKit
import SwiftUI

@main
@MainActor
struct MenuTests {
    static func main() async throws {
        let _ = NSApplication.shared
        let model = MenuModel()
        let decoder = JSONDecoder()
        decoder.keyDecodingStrategy = .convertFromSnakeCase
        let data = Data(#"""
        {"pid":42,"phase":"running","state":"mail_list","policy":"restricted","revision":"fixture","shared":true,
         "accepted":true,"error":null,
         "version":"test","history":[{"operation":"read","time":100,"outcome":"denied"},
         {"operation":"list","time":90,"outcome":"ok"}]}
        """#.utf8)
        let session = try decoder.decode(Snapshot.self, from: data)
        precondition(session.policy == .headers) // Legacy policy never grants body access.
        precondition(session.isShared && session.clientLabel == "Shared HTTP")
        precondition(session.status == "Signed in" && session.signedIn && session.canSignOut)
        precondition(session.history.first?.result == "Denied")
        precondition(Policy.allCases == [.headers, .full])
        precondition(Policy.allCases.map(\.title) == ["Headers", "Full Access"])
        precondition(model.policy == .headers)
        model.choose(.full)
        precondition(model.policy == .headers)
        model.choose(.headers)
        precondition(model.policy == .headers)
        model.page = .permissions
        model.follow(42)
        precondition(model.policy == .headers && model.page == .dashboard)
        for policy in Policy.allCases {
            precondition(NSImage(systemSymbolName: policy.symbol, accessibilityDescription: nil) != nil)
        }
        let path = "/Applications/Test \"fixture\".app/Contents/MacOS/outlook-mcp"
        let config = try ClientSetup.configuration(command: path)
        let root = try JSONSerialization.jsonObject(with: Data(config.utf8)) as! [String: Any]
        let servers = root["mcpServers"] as! [String: [String: Any]]
        precondition(servers["outlook"]?["command"] as? String == path)
        precondition(servers["outlook"]?["args"] as? [String] == ["stdio", "--menu"])
        precondition(!config.contains("token") && !config.contains("Authorization"))
        precondition(ClientSetup.endpoint == "http://127.0.0.1:40617/mcp")
        model.serviceInstalled = true

        func changing(_ fields: [String: Any]) throws -> Snapshot {
            var dict = try JSONSerialization.jsonObject(with: data) as! [String: Any]
            dict.merge(fields) { _, new in new }
            return try decoder.decode(Snapshot.self, from: JSONSerialization.data(withJSONObject: dict))
        }
        // The optional Rust GUI test owns a disposable offline Chrome child.
        // Exercise the real AppKit behavior with the same parent check as the menu.
        if CommandLine.arguments.count == 3, CommandLine.arguments[1] == "--login-window",
           let pid = Int32(CommandLine.arguments[2]) {
            var window = LoginWindow()
            let ready = try changing(["chrome_pid": pid, "pid": getppid(), "background": false])
            let challenge = try changing(["chrome_pid": pid, "pid": getppid(), "background": false, "state": "sign_in"])
            let unrelated = try changing(["chrome_pid": pid, "pid": getpid(), "background": false])
            func expectHidden(_ expected: Bool, line: Int = #line) async throws {
                try await Task.sleep(for: .milliseconds(700))
                for _ in 0..<30 {
                    if NSRunningApplication(processIdentifier: pid)?.isHidden == expected { return }
                    try await Task.sleep(for: .milliseconds(100))
                }
                let result = "Unexpected Chrome visibility at line \(line), expected hidden=\(expected)\n"
                FileHandle.standardError.write(Data(result.utf8))
                exit(1)
            }
            window.update(unrelated)
            try await Task.sleep(for: .milliseconds(300))
            try await expectHidden(false)
            window.update(ready)
            try await expectHidden(true)
            window.update(challenge)
            try await expectHidden(false)
            window.update(ready)
            try await expectHidden(true)
            print("Dedicated login window hidden, revealed and hidden again")
            return
        }
        let local = try changing(["pid": 43, "shared": NSNull()])
        let closed = try changing(["phase": "closed", "state": NSNull(), "history": []])
        let requested = try changing(["phase": "requested", "state": NSNull()])
        let full = try changing(["policy": "full"])
        model.peers = [full]
        precondition(model.policy == .full)
        model.peers = [closed]
        precondition(model.policy == .headers)
        let saved = try changing(["phase": "closed", "state": NSNull(), "saved_profile": true])
        let signIn = try changing(["state": "sign_in"])
        let reconnecting = try changing(["background": true, "state": NSNull(), "can_show": false])
        let stalled = try changing(["background": true, "state": "unconfirmed", "can_show": true])
        let interactive = try changing(["background": false, "chrome_pid": 12345])
        precondition(reconnecting.status == "Reconnecting…" && !reconnecting.signedIn)
        precondition(stalled.canShow == true && stalled.status == "Sign-in may be needed")
        precondition(interactive.chromePid == 12345 && interactive.signedIn)
        let silent = try changing(["background": true, "can_show": false])
        precondition(silent.status == "Signed in" && silent.chromePid == nil)
        let removing = try changing(["phase": "signing_out", "state": NSNull(), "saved_profile": true])
        let failed = try changing(["phase": "closed", "state": NSNull(), "saved_profile": true, "error": "sign_out_failed"])
        precondition(saved.canSignOut && !saved.signedIn && saved.status == "Profile saved")
        precondition(signIn.canSignOut && !signIn.signedIn && signIn.status == "Sign in via Chrome")
        precondition(!removing.canSignOut && removing.status == "Signing out…")
        precondition(failed.canSignOut && failed.status == "Sign-out failed")
        precondition(!closed.canSignOut && !requested.canSignOut && local.canSignOut)
        let command = try JSONEncoder().encode(Command(action: .signOut, revision: session.revision))
        let wire = try JSONSerialization.jsonObject(with: command) as! [String: String]
        precondition(wire == ["action": "sign_out", "revision": "fixture"])
        for state in ["saved", "signin", "reconnecting", "stalled", "signingout", "failed", "offline", "closed", "requested", "active", "full",
                      "permissions", "activity", "empty", "multiple", "setup", "stdio", "private", "dark"] {
            model.peers = [session]
            model.follow(42)
            switch state {
            case "saved": model.peers = [saved]
            case "signin": model.peers = [signIn]
            case "reconnecting": model.peers = [reconnecting]
            case "stalled": model.peers = [stalled]
            case "signingout": model.peers = [removing]
            case "failed": model.peers = [failed]
            case "offline": model.peers = []
            case "closed": model.peers = [closed]
            case "requested": model.peers = [requested]
            case "full": model.peers = [full]
            case "permissions": model.page = .permissions
            case "activity": model.page = .activity
            case "empty": model.peers = [closed]; model.page = .activity
            case "multiple", "setup", "stdio", "private":
                model.peers.append(local)
                model.follow(43)
                precondition(model.current?.isShared == false)
                precondition(model.current?.status == "Signed in")
                if state != "private" { model.follow(42) }
                model.setupExpanded = state == "setup" || state == "stdio"
                model.setupHTTP = state != "stdio"
            default: break
            }
            let panel = Panel(model: model, quit: {})
            let view = NSHostingView(rootView: panel.background(Color(nsColor: .windowBackgroundColor)))
            view.appearance = NSAppearance(named: state == "dark" ? .darkAqua : .aqua)
            let size = view.fittingSize
            precondition(size.width == 336 && size.height > 70 && size.height < 550, "\(state) \(size)")
            if state == "active" || state == "closed" { precondition(size.height < 380) }
            if let directory = CommandLine.arguments.dropFirst().first {
                view.setFrameSize(size)
                view.layoutSubtreeIfNeeded()
                let rep = view.bitmapImageRepForCachingDisplay(in: view.bounds)!
                view.cacheDisplay(in: view.bounds, to: rep)
                let file = URL(fileURLWithPath: directory).appendingPathComponent("panel-\(state).png")
                try rep.representation(using: .png, properties: [:])!.write(to: file)
            }
        }
        print("Menu tests passed with synthetic states")
    }
}
