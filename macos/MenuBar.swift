import AppKit
import SwiftUI

@main
@MainActor
final class MenuBar: NSObject, NSApplicationDelegate {
    private let model = MenuModel()
    private let popover = NSPopover()
    private var item: NSStatusItem!
    private var prompted = Set<String>()
    private var closing = false

    static func main() {
        let app = NSApplication.shared
        let delegate = MenuBar()
        app.delegate = delegate
        app.setActivationPolicy(.accessory)
        withExtendedLifetime(delegate) { app.run() }
    }

    func applicationDidFinishLaunching(_ notification: Notification) {
        item = NSStatusBar.system.statusItem(withLength: NSStatusItem.variableLength)
        item.button?.target = self
        item.button?.action = #selector(toggle)
        item.button?.setAccessibilityLabel("Outlook MCP")
        let view = Panel(model: model) { NSApp.terminate(nil) }
        let controller = NSHostingController(rootView: view)
        controller.sizingOptions = [.preferredContentSize]
        popover.behavior = .transient
        popover.contentViewController = controller
        model.onRefresh = { [weak self] in self?.update() }
        update()
        model.start()
    }

    private func update() {
        let peers = model.peers
        let pending = peers.filter { $0.phase == .requested }
        let symbol = if !pending.isEmpty { "envelope.badge" }
                     else if peers.contains(where: { $0.active && !$0.paused }) { "envelope.fill" }
                     else if peers.contains(where: { $0.paused }) { "pause.circle" }
                     else { "envelope" }
        let icon = NSImage(systemSymbolName: symbol, accessibilityDescription: "Outlook MCP")
        icon?.isTemplate = true
        item.button?.image = icon
        if icon == nil { item.button?.title = "MCP" }
        item.button?.toolTip = "Outlook MCP · " + (model.current?.status ?? "Czekam na klienta")
        prompted.formIntersection(pending.map(\.revision))
        if !popover.isShown, !closing, NSApp.modalWindow == nil,
           let peer = pending.first(where: { !prompted.contains($0.revision) }) {
            prompted.insert(peer.revision)
            if model.selected != peer.pid { model.follow(peer.pid) }
            model.history = false
            toggle()
        }
    }

    @objc private func toggle() {
        guard let button = item.button else { return }
        if popover.isShown { popover.performClose(nil); return }
        NSApp.activate()
        if let view = popover.contentViewController?.view { popover.contentSize = view.fittingSize }
        popover.show(relativeTo: button.bounds, of: button, preferredEdge: .minY)
        popover.contentViewController?.view.window?.makeKey()
    }

    func applicationShouldTerminate(_ sender: NSApplication) -> NSApplication.TerminateReply {
        if closing { return .terminateLater }
        closing = true
        Task {
            await model.endAll()
            sender.reply(toApplicationShouldTerminate: true)
        }
        return .terminateLater
    }
}
