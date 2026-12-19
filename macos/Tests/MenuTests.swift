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
         "accepted":true,"paused":false,"remaining":842,"error":null,
         "version":"test","history":[{"operation":"read","time":100,"outcome":"denied"},
         {"operation":"list","time":90,"outcome":"ok"}]}
        """#.utf8)
        let session = try decoder.decode(Snapshot.self, from: data)
        precondition(session.isShared && session.clientLabel == "Shared HTTP")
        precondition(session.status == "Ready" && session.remaining == 842)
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
        let local = try changing(["pid": 43, "paused": true, "shared": NSNull()])
        let closed = try changing(["phase": "closed", "state": NSNull(), "history": []])
        let requested = try changing(["phase": "requested", "state": NSNull()])
        let full = try changing(["policy": "full"])
        let saved = try changing(["phase": "closed", "state": NSNull(), "saved_profile": true])
        let expired = try changing(["paused": true, "remaining": NSNull(), "saved_profile": true])
        let removing = try changing(["phase": "forgetting", "saved_profile": true])
        precondition(saved.canForget && saved.status == "Profile saved")
        precondition(expired.expired && expired.status == "Access expired")
        precondition(!expired.canForget && !removing.canForget && !local.canForget)
        precondition(!closed.canForget && !session.canForget)
        for state in ["saved", "expired", "forgetting", "offline", "closed", "requested", "active", "full", "permissions", "activity", "empty",
                      "multiple", "setup", "stdio", "paused", "dark"] {
            model.peers = [session]
            model.follow(42)
            switch state {
            case "saved": model.peers = [saved]
            case "expired": model.peers = [expired]
            case "forgetting": model.peers = [removing]
            case "offline": model.peers = []
            case "closed": model.peers = [closed]
            case "requested": model.peers = [requested]
            case "full": model.peers = [full]
            case "permissions": model.page = .permissions
            case "activity": model.page = .activity
            case "empty": model.peers = [closed]; model.page = .activity
            case "multiple", "setup", "stdio", "paused":
                model.peers.append(local)
                model.follow(43)
                precondition(model.current?.isShared == false)
                precondition(model.current?.status == "Paused")
                if state != "paused" { model.follow(42) }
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
