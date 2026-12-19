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
         "accepted":true,"paused":false,"remaining":842,"full_remaining":null,"error":null,
         "version":"test","history":[{"operation":"read","time":100,"outcome":"denied"},
         {"operation":"list","time":90,"outcome":"ok"}]}
        """#.utf8)
        let session = try decoder.decode(Snapshot.self, from: data)
        precondition(session.isShared)
        precondition(session.status == "Skrzynka gotowa" && session.remaining == 842)
        precondition(session.history.first?.result == "Odmowa")
        precondition(model.choice == .restricted)
        model.choose(.full)
        precondition(model.choice == .restricted)
        model.choose(.headers)
        precondition(model.choice == .headers)
        model.follow(42)
        precondition(model.choice == .restricted)
        for policy in Policy.allCases {
            precondition(NSImage(systemSymbolName: policy.symbol, accessibilityDescription: nil) != nil)
        }
        for state in ["offline", "active", "history", "multiple"] {
            if state == "active" { model.peers = [session] }
            if state == "multiple" {
                var other = try JSONSerialization.jsonObject(with: data) as! [String: Any]
                other["pid"] = 43
                other["paused"] = true
                other["shared"] = nil
                model.peers.append(try decoder.decode(Snapshot.self, from: JSONSerialization.data(withJSONObject: other)))
                model.follow(43)
                precondition(model.current?.isShared == false)
                precondition(model.current?.status == "Dostęp wstrzymany")
                model.follow(42)
                precondition(model.current == session)
            }
            model.history = state == "history"
            let panel = Panel(model: model, quit: {})
            let view = NSHostingView(rootView: panel.background(Color(nsColor: .windowBackgroundColor)))
            let size = view.fittingSize
            precondition(size.width == 366 && size.height > 320 && size.height < 630)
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
