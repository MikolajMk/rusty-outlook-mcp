import SwiftUI

struct Panel: View {
    @ObservedObject var model: MenuModel
    let quit: () -> Void
    private var peer: Snapshot? { model.current }
    private var sessionColor: Color {
        guard let peer else { return .secondary }
        if peer.error != nil || peer.state == "network_error" { return .red }
        if peer.paused || peer.phase == .requested || peer.state == "sign_in" { return .orange }
        if peer.phase == .starting || peer.phase == .closing || peer.phase == .forgetting { return .blue }
        return peer.active && peer.state == "mail_list" ? .green : .secondary
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            switch model.page {
            case .dashboard:
                header
                server
                session
                navigation("Permissions", icon: "lock.shield", value: model.policy.title, page: .permissions)
                navigation("Activity", icon: "clock.arrow.circlepath", page: .activity)
                footer
            case .permissions:
                back("Permissions")
                permissions
            case .activity:
                back("Activity")
                activity
            }
            if let warning = model.warning {
                Text(warning).font(.callout).foregroundStyle(.orange).fixedSize(horizontal: false, vertical: true)
            }
        }
        .padding(14).frame(width: 336)
    }

    private var header: some View {
        HStack(spacing: 7) {
            Image(systemName: "envelope.fill").foregroundStyle(.blue)
            Text("Outlook MCP").font(.system(size: 14, weight: .semibold))
            Spacer(minLength: 4)
            if let peer {
                if model.peers.count > 1 {
                    Menu {
                        ForEach(model.peers) { connection in
                            Button { model.follow(connection.pid) } label: {
                                let label = "\(connection.clientLabel) · \(connection.status)"
                                if peer.id == connection.id { Label(label, systemImage: "checkmark") }
                                else { Text(label) }
                            }
                        }
                    } label: {
                        Text(peer.clientLabel)
                    }
                    .menuStyle(.borderlessButton).fixedSize().disabled(model.busy)
                    .help("Select a connection")
                } else {
                    Text(peer.clientLabel).foregroundStyle(.secondary)
                }
            }
        }
        .font(.system(size: 12)).padding(.horizontal, 4)
    }

    private func card<Content: View>(@ViewBuilder _ content: () -> Content) -> some View {
        VStack(alignment: .leading, spacing: 8, content: content)
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.horizontal, 12).padding(.vertical, 11)
            .background(.primary.opacity(0.05), in: RoundedRectangle(cornerRadius: 12))
            .overlay(RoundedRectangle(cornerRadius: 12).strokeBorder(.primary.opacity(0.06)))
    }

    private func status(_ title: String, _ value: String, _ color: Color) -> some View {
        HStack(spacing: 6) {
            Text(title).font(.system(size: 13, weight: .semibold))
            Spacer(minLength: 2)
            Circle().fill(color).frame(width: 7, height: 7)
            Text(value).font(.system(size: 12, weight: .medium)).lineLimit(1).minimumScaleFactor(0.88)
        }
    }

    private var server: some View {
        card {
            status("MCP Server", peer == nil ? "Inactive" : "Active", peer == nil ? .secondary : .green)
            if !model.setupExpanded {
                Text(verbatim: peer?.isShared == false ? "stdio --menu" : ClientSetup.endpoint)
                    .font(.system(size: 12, design: .monospaced)).foregroundStyle(.secondary)
            }
            HStack {
                Button {
                    if !model.setupExpanded { model.setupHTTP = peer?.isShared != false }
                    model.setupExpanded.toggle()
                } label: {
                    Label("Client Setup", systemImage: model.setupExpanded ? "chevron.down" : "chevron.right")
                        .font(.system(size: 12, weight: .medium))
                }
                .buttonStyle(.plain).foregroundStyle(.tint)
                .accessibilityValue(model.setupExpanded ? "Expanded" : "Collapsed")
                Spacer()
                if model.serviceInstalled {
                    if let peer, peer.isShared {
                        Button("Stop Server") { model.setHTTP(running: false) }
                            .disabled(model.busy || peer.phase != .closed)
                            .help(peer.phase == .closed ? "Disconnect all HTTP clients" : "End the Outlook session first")
                    } else if !model.peers.contains(where: \.isShared) {
                        Button("Start HTTP") { model.setHTTP(running: true) }.disabled(model.busy)
                    }
                }
            }.controlSize(.small).frame(minHeight: 20)
            if model.setupExpanded {
                Divider()
                ClientSetup(http: $model.setupHTTP, copied: $model.copied)
            }
        }
    }

    private var session: some View {
        card {
            status("Microsoft Outlook", peer?.status ?? "Unavailable", sessionColor)
            if let peer {
                HStack(spacing: 8) {
                    if peer.active {
                        if let seconds = peer.remaining {
                            let time = String(format: "%d:%02d", seconds / 60, seconds % 60)
                            Text(peer.isShared ? "Access \(time)" : "Session \(time)")
                                .font(.system(size: 12)).monospacedDigit().foregroundStyle(.secondary)
                                .help(peer.isShared ? "Time until agent access pauses" : "Time until the session closes")
                        }
                        Spacer(minLength: 2)
                        Button(peer.paused ? "Resume" : "Pause") {
                            model.send(peer.paused ? .resume : .pause, to: peer)
                        }
                        Button(peer.isShared ? "Close Window" : "End Session", role: .destructive) { model.send(.end, to: peer) }
                            .help(peer.isShared ? "End access for all HTTP clients and keep the local profile" : "End this session")
                    } else if peer.phase == .starting || peer.phase == .closing || peer.phase == .forgetting {
                        ProgressView().controlSize(.small)
                    } else {
                        if peer.phase == .requested {
                            Button("Deny") { model.send(.end, to: peer) }
                        } else if peer.canForget {
                            Button("Forget Sign-In…") { model.forgetSignIn(peer) }
                        }
                        Spacer()
                        Button(peer.savedProfile == true ? "Allow Access…" : "Open Outlook…") { model.send(.start, to: peer, policy: model.choice) }
                            .buttonStyle(.borderedProminent)
                            .help(peer.isShared ? "Start a shared session for all HTTP clients" : "Start a private session")
                    }
                }.controlSize(.small).frame(minHeight: 20).disabled(model.busy)
            }
        }
    }

    private func navigation(_ title: String, icon: String, value: String? = nil, page: MenuModel.Page) -> some View {
        Button { model.page = page } label: {
            card {
                HStack(spacing: 7) {
                    Image(systemName: icon).frame(width: 16)
                    Text(title).font(.system(size: 13, weight: .medium))
                    Spacer()
                    if let value {
                        Text(value).font(.system(size: 12))
                            .foregroundStyle(model.policy == .full ? Color.orange : .secondary)
                    }
                    Image(systemName: "chevron.right").font(.system(size: 10, weight: .semibold))
                        .foregroundStyle(.secondary)
                }
            }.contentShape(Rectangle())
        }.buttonStyle(.plain)
    }

    private func back(_ title: String) -> some View {
        HStack {
            Button { model.showDashboard() } label: {
                Label(title, systemImage: "chevron.left").font(.system(size: 14, weight: .semibold))
            }.buttonStyle(.plain).accessibilityLabel("Back to Outlook MCP")
            Spacer()
            if let peer { Text(peer.clientLabel).font(.callout).foregroundStyle(.secondary) }
        }.padding(.horizontal, 4)
    }

    private var permissions: some View {
        card {
            ForEach(Policy.allCases, id: \.self) { mode in
                let selected = model.policy == mode
                let locked = mode == .full && peer?.active != true
                if mode != .headers { Divider() }
                Button { model.choose(mode) } label: {
                    HStack(spacing: 10) {
                        Image(systemName: mode.symbol).frame(width: 18)
                            .foregroundStyle(selected ? Color.accentColor : .secondary)
                        VStack(alignment: .leading, spacing: 3) {
                            Text(mode.title).fontWeight(.medium)
                            Text(locked ? "Open Outlook first" : mode.description)
                                .font(.system(size: 12)).foregroundStyle(.secondary)
                        }
                        Spacer(minLength: 2)
                        if selected {
                            Image(systemName: "checkmark").fontWeight(.semibold).foregroundStyle(.tint)
                        }
                    }
                    .padding(.vertical, 4).contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityAddTraits(selected ? .isSelected : [])
                .disabled(locked || model.busy || peer?.paused == true || peer?.phase == .starting || peer?.phase == .closing || peer?.phase == .forgetting)
            }
        }
    }

    private var activity: some View {
        card {
            if let entries = peer?.history, !entries.isEmpty {
                ForEach(Array(entries.enumerated()), id: \.offset) { _, entry in
                    HStack {
                        Text(Date(timeIntervalSince1970: entry.time), format: .dateTime.locale(Locale(identifier: "en_GB")).hour().minute().second())
                            .monospacedDigit().foregroundStyle(.secondary)
                        Text(entry.description).lineLimit(1)
                        Spacer()
                        Text(entry.result).foregroundStyle(entry.outcome == "ok" ? Color.secondary : .orange)
                    }.font(.system(size: 12))
                }
            } else {
                Text("No recent activity").foregroundStyle(.secondary).frame(maxWidth: .infinity, minHeight: 48)
            }
        }
    }

    private var footer: some View {
        HStack {
            Button { Task { await model.refresh() } } label: {
                Label("Refresh", systemImage: "arrow.clockwise")
            }
            .buttonStyle(.plain).foregroundStyle(.secondary).keyboardShortcut("r").disabled(model.busy)
            Spacer()
            Button("Quit Outlook MCP", action: quit).keyboardShortcut("q")
                .help("End all sessions and quit the menu. The HTTP server stays available.")
        }.font(.system(size: 12)).controlSize(.small).padding(.horizontal, 4)
    }
}
