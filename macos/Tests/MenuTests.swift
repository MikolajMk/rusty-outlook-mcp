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
        precondition(session.isShared && session.clientLabel == "Shared HTTP")
        precondition(session.status == "Signed in" && session.signedIn && session.canSignOut)
        precondition(session.history.first?.result == "Denied")
        precondition(Policy.allCases == [.headers, .restricted, .full])
        precondition(Policy.allCases.map(\.title) == ["Headers Only", "Restricted", "Full Read"])
        precondition(model.choice == .restricted)
        model.choose(.full)
        precondition(model.choice == .restricted)
        model.choose(.headers)
        precondition(model.choice == .headers)
        model.page = .permissions
        model.follow(42)
        precondition(model.choice == .restricted && model.page == .dashboard)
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
        let local = try changing(["pid": 43, "shared": NSNull()])
        let closed = try changing(["phase": "closed", "state": NSNull(), "history": []])
        let requested = try changing(["phase": "requested", "state": NSNull()])
        let full = try changing(["policy": "full"])
        let saved = try changing(["phase": "closed", "state": NSNull(), "saved_profile": true])
        let signIn = try changing(["state": "sign_in"])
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
        for state in ["saved", "signin", "signingout", "failed", "offline", "closed", "requested", "active", "full",
                      "permissions", "activity", "empty", "multiple", "setup", "stdio", "private", "dark"] {
            model.peers = [session]
            model.follow(42)
            switch state {
            case "saved": model.peers = [saved]
            case "signin": model.peers = [signIn]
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
