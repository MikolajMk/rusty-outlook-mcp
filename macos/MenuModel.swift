import AppKit
import SwiftUI

@MainActor
final class MenuModel: ObservableObject {
    @Published var peers: [Snapshot] = []
    @Published var selected: Int32?
    @Published var choice = Policy.restricted
    enum Page { case dashboard, permissions, activity }
    @Published var page = Page.dashboard
    @Published var setupExpanded = false
    @Published var setupHTTP = true
    @Published var copied: String?
    @Published var serviceInstalled = false
    @Published private(set) var warning: String?
    @Published private(set) var busy = false
    private let control = Control()
    private var generation = 0
    private var polling: Task<Void, Never>?
    private var activity: NSObjectProtocol?
    var onRefresh: (() -> Void)?

    var current: Snapshot? { peers.first { $0.pid == selected } ?? peers.first }
    var policy: Policy {
        if let current, current.active { return current.policy }
        return choice
    }

    func showDashboard() {
        page = .dashboard
        setupExpanded = false
        copied = nil
    }

    func follow(_ pid: Int32) {
        selected = pid
        warning = nil
        choice = .restricted
        showDashboard()
    }

    func start() {
        polling = Task { [weak self] in
            while !Task.isCancelled {
                guard let self else { return }
                await refresh()
                try? await Task.sleep(for: .seconds(peers.isEmpty ? 2 : 1))
            }
        }
    }

    func refresh() async {
        guard !busy else { return }
        let stamp = generation
        let live = await control.scan()
        let installed = await control.serviceInstalled
        guard stamp == generation else { return }
        if serviceInstalled != installed { serviceInstalled = installed }
        let newShared = !peers.contains(where: \.isShared) && live.first?.isShared == true
        let preferShared = newShared && current?.active != true
        if peers != live { peers = live }
        if selected == nil || preferShared {
            selected = live.first?.pid
        } else if !live.contains(where: { $0.pid == selected }) {
            if let pid = live.first?.pid { follow(pid) }
            else { selected = nil; choice = .restricted; showDashboard() }
        }
        let needsLease = live.contains { $0.active || $0.phase == .starting }
        if needsLease && activity == nil {
            activity = ProcessInfo.processInfo.beginActivity(options: [.userInitiatedAllowingIdleSystemSleep],
                reason: "Monitor Outlook access")
        } else if !needsLease, let activity {
            ProcessInfo.processInfo.endActivity(activity)
            self.activity = nil
        }
        onRefresh?()
    }

    func send(_ action: Command.Action, to peer: Snapshot, policy: Policy? = nil) {
        guard !busy else { return }
        busy = true
        generation += 1
        warning = nil
        Task {
            let cmd = Command(action: action, revision: peer.revision, policy: policy)
            let result = await control.request(peer.pid, cmd)
            if let result, result.accepted {
                if let index = peers.firstIndex(where: { $0.pid == peer.pid }) { peers[index] = result }
                if action == .end || action == .forget { choice = .restricted }
            } else {
                warning = "Session changed. Check permissions."
            }
            busy = false
            await refresh()
        }
    }

    func choose(_ mode: Policy) {
        guard let peer = current, peer.active else {
            if mode != .full { choice = mode }
            return
        }
        guard !peer.paused, mode != peer.policy else { return }
        if mode == .full {
            let alert = NSAlert()
            alert.alertStyle = .warning
            alert.messageText = "Allow Full Read for this session?"
            let who = peer.isShared ? "All clients with the HTTP token" : "This client"
            alert.informativeText = who + " can search and read without asking. Opening mail may mark it as read. Pause or end the session to revoke access."
            alert.addButton(withTitle: "Cancel")
            alert.addButton(withTitle: "Allow Full Read")
            guard alert.runModal() == .alertSecondButtonReturn else { return }
        }
        send(.select, to: peer, policy: mode)
    }

    func forgetSignIn(_ peer: Snapshot) {
        guard peer.canForget, !busy else { return }
        let alert = NSAlert()
        alert.alertStyle = .warning
        alert.messageText = "Forget the Outlook sign-in?"
        alert.informativeText = "This deletes the local Outlook MCP profile and cached mail on this Mac. Other Chrome profiles and devices are unaffected."
        alert.addButton(withTitle: "Cancel")
        alert.addButton(withTitle: "Forget Sign-In")
        guard alert.runModal() == .alertSecondButtonReturn else { return }
        send(.forget, to: peer)
    }

    func setHTTP(running: Bool) {
        guard serviceInstalled, !busy else { return }
        let http = peers.first(where: \.isShared)
        guard running == (http == nil), http == nil || http?.phase == .closed else { return }
        busy = true
        generation += 1
        warning = nil
        Task {
            let success = await control.setHTTP(running: running)
            if !success {
                warning = running ? "Couldn’t start the HTTP server." : "Couldn’t stop the HTTP server."
            }
            busy = false
            await refresh()
        }
    }

    func endAll() async {
        polling?.cancel()
        generation += 1
        for peer in await control.scan() where peer.phase != .closed {
            _ = await control.request(peer.pid, Command(action: .end, revision: peer.revision))
        }
    }
}
