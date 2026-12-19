import AppKit
import SwiftUI

// Keep a freshly authenticated browser alive for session-only sign-ins.
// Only act on a direct Chrome child of the verified HTTP worker, never the
// frontmost application, a personal Chrome profile or another MCP's window.
@MainActor
struct LoginWindow {
    private var hidden: NSRunningApplication?

    mutating func update(_ peer: Snapshot?) {
        guard let peer, peer.isShared, peer.active, peer.background == false,
              let pid = peer.chromePid, pid > 0 else {
            hidden = nil
            return
        }
        if hidden?.isTerminated == true || hidden?.processIdentifier != pid { hidden = nil }
        let reveal = peer.state == "sign_in"
        guard (peer.signedIn && hidden == nil) || reveal,
              let chrome = NSRunningApplication(processIdentifier: pid),
              chrome.bundleIdentifier == "com.google.Chrome" else { return }
        var info = proc_bsdinfo()
        let size = Int32(MemoryLayout<proc_bsdinfo>.size)
        guard proc_pidinfo(pid, PROC_PIDTBSDINFO, 0, &info, size) == size,
              info.pbi_ppid == peer.pid else { return }
        if reveal {
            // AppKit may apply a hide asynchronously even if hide() returned
            // false. Recheck actual visibility on a Microsoft challenge.
            hidden = nil
            if chrome.isHidden { _ = chrome.unhide() }
        } else if chrome.isHidden || chrome.hide() {
            // Respect a manual restore until the next sign-in.
            hidden = chrome
        }
    }
}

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
    private var loginWindow = LoginWindow()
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
        loginWindow.update(live.first(where: \.isShared))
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
                if action == .end || action == .signOut { choice = .restricted }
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
        guard mode != peer.policy, mode != .full || peer.signedIn else { return }
        if mode == .full {
            let alert = NSAlert()
            alert.alertStyle = .warning
            alert.messageText = "Allow Full Read?"
            let who = peer.isShared ? "All clients with the HTTP token" : "This client"
            alert.informativeText = who + " can navigate, search and read without asking. After one hour of inactivity, access returns to Restricted. Opening mail may mark it as read."
            alert.addButton(withTitle: "Cancel")
            alert.addButton(withTitle: "Allow Full Read")
            guard alert.runModal() == .alertSecondButtonReturn else { return }
        }
        send(.select, to: peer, policy: mode)
    }

    func signOut(_ peer: Snapshot) {
        guard peer.canSignOut, !busy else { return }
        let alert = NSAlert()
        alert.alertStyle = .warning
        alert.messageText = "Sign out of Outlook MCP?"
        alert.informativeText = peer.isShared
            ? "All connected clients lose access. This removes the Outlook MCP profile and cached mail from this Mac. Other Chrome profiles and devices are unaffected."
            : "This closes the private Outlook window and clears this session."
        alert.addButton(withTitle: "Cancel")
        alert.addButton(withTitle: "Sign Out")
        guard alert.runModal() == .alertSecondButtonReturn else { return }
        send(.signOut, to: peer)
    }

    func setHTTP(running: Bool) {
        guard serviceInstalled, !busy else { return }
        let http = peers.first(where: \.isShared)
        guard running == (http == nil), http?.phase.changing != true else { return }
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
        for peer in await control.scan() where peer.phase != .closed && peer.phase != .signingOut {
            _ = await control.request(peer.pid, Command(action: .end, revision: peer.revision))
        }
    }
}
