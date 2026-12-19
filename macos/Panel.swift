import SwiftUI

struct Panel: View {
    @ObservedObject var model: MenuModel
    let quit: () -> Void
    private var peer: Snapshot? { model.current }
    private var active: Bool { peer?.active == true }
    private let blue = Color(nsColor: .systemBlue)
    private var statusColor: Color {
        guard let peer else { return .secondary }
        if peer.paused || peer.phase == .requested || peer.state == "sign_in" { return .orange }
        if peer.error != nil || peer.state == "network_error" { return .red }
        return peer.state == "mail_list" ? .green : .secondary
    }

    private func duration(_ seconds: Int) -> String {
        String(format: "%d:%02d", max(0, seconds) / 60, max(0, seconds) % 60)
    }

    var body: some View {
        VStack(spacing: 14) {
            HStack(spacing: 11) {
                Image(systemName: "envelope.fill")
                    .font(.system(size: 19, weight: .medium)).foregroundStyle(.white)
                    .frame(width: 38, height: 38)
                    .background(blue.gradient, in: RoundedRectangle(cornerRadius: 10, style: .continuous))
                VStack(alignment: .leading, spacing: 4) {
                    Text("Outlook MCP").font(.system(size: 16, weight: .semibold))
                    HStack(spacing: 5) {
                        Circle().fill(statusColor).frame(width: 7, height: 7)
                        Text(peer?.status ?? "Czekam na klienta MCP").font(.callout).foregroundStyle(.secondary)
                    }
                }
                Spacer(minLength: 0)
                if let seconds = peer?.remaining, active {
                    Label(duration(seconds), systemImage: "timer")
                        .monospacedDigit().foregroundStyle(.secondary).font(.callout)
                        .help("Czas do zamknięcia sesji")
                }
            }
            if model.peers.count > 1, let peer {
                Menu {
                    ForEach(model.peers) { session in
                        Button {
                            model.follow(session.pid)
                        } label: {
                            let title = "\(session.clientLabel) · \(session.status)"
                            if peer.pid == session.pid { Label(title, systemImage: "checkmark") }
                            else { Text(title) }
                        }
                    }
                } label: {
                    Label(peer.clientLabel, systemImage: peer.isShared ? "link" : "desktopcomputer")
                }.disabled(model.busy)
            }
            if peer?.isShared == true {
                Label("HTTP · Dostęp, pauza i zamknięcie sesji dotyczą wszystkich połączonych wątków.", systemImage: "person.2")
                    .font(.callout).foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
                    .frame(maxWidth: .infinity, alignment: .leading)
            }
            Picker("Widok", selection: $model.history) {
                Text("Dostęp").tag(false)
                Text("Aktywność").tag(true)
            }.labelsHidden().pickerStyle(.segmented)
            if model.history { history } else { permissions }
            if let warning = model.warning {
                Text(warning).font(.callout).foregroundStyle(.orange).fixedSize(horizontal: false, vertical: true)
            }
            actions
            Divider()
            HStack {
                Label("Tylko odczyt", systemImage: "lock.shield")
                    .help("Bez wysyłania, usuwania i pobierania załączników")
                Spacer()
                Text(Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String ?? "")
                Button(action: quit) { Image(systemName: "power").frame(width: 22, height: 16) }
                    .buttonStyle(.plain).help("Zakończ wszystkie sesje i zamknij Outlook MCP")
                    .accessibilityLabel("Zamknij Outlook MCP")
            }.font(.callout).foregroundStyle(.secondary)
        }.padding(17).frame(width: 366)
    }

    private var permissions: some View {
        VStack(alignment: .leading, spacing: 4) {
            ForEach(Policy.allCases, id: \.self) { mode in
                let selected = model.policy == mode
                let unavailable = mode == .full && !active
                Button { model.choose(mode) } label: {
                    HStack(alignment: .center, spacing: 11) {
                        Image(systemName: mode.symbol).font(.system(size: 15))
                            .foregroundStyle(selected ? blue : Color.secondary).frame(width: 19)
                        VStack(alignment: .leading, spacing: 3) {
                            HStack(spacing: 5) {
                                Text(mode.title).fontWeight(.medium)
                                if mode == .full, let seconds = peer?.fullRemaining {
                                    Text(duration(seconds)).monospacedDigit().foregroundStyle(.orange)
                                }
                            }
                            Text(unavailable ? "Po otwarciu sesji możesz włączyć go na 10 minut." : mode.description)
                                .font(.callout).foregroundStyle(.secondary)
                                .fixedSize(horizontal: false, vertical: true).multilineTextAlignment(.leading)
                        }
                        Spacer(minLength: 0)
                        Image(systemName: selected ? "checkmark.circle.fill" : "circle")
                            .foregroundStyle(selected ? blue : Color.secondary.opacity(0.5)).font(.system(size: 15))
                    }
                    .padding(.horizontal, 10).frame(minHeight: 60)
                    .background(selected ? blue.opacity(0.10) : .clear, in: RoundedRectangle(cornerRadius: 10))
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityAddTraits(selected ? .isSelected : [])
                .disabled(unavailable || model.busy || peer?.paused == true || peer?.phase == .starting || peer?.phase == .closing)
            }
        }
    }

    private var history: some View {
        VStack(spacing: 8) {
            if let entries = peer?.history, !entries.isEmpty {
                ForEach(Array(entries.enumerated()), id: \.offset) { _, entry in
                    HStack {
                        Text(Date(timeIntervalSince1970: entry.time), format: .dateTime.hour().minute().second())
                            .monospacedDigit().foregroundStyle(.secondary)
                        Text(entry.description).lineLimit(1)
                        Spacer()
                        Text(entry.result).foregroundStyle(entry.outcome == "ok" ? Color.secondary : .orange)
                    }.font(.callout)
                }
            } else {
                Spacer()
                Image(systemName: "clock.arrow.circlepath").font(.title).foregroundStyle(.secondary)
                Text("Brak ostatnich operacji").fontWeight(.medium)
            }
            Spacer()
            Text("Ostatnie 8 operacji. Bez tematów, treści i zapytań.")
                .font(.callout).foregroundStyle(.secondary)
        }.frame(height: 252)
    }

    @ViewBuilder private var actions: some View {
        if let peer {
            if active {
                HStack(spacing: 10) {
                    Button { model.send(peer.paused ? .resume : .pause, to: peer) } label: {
                        Label(peer.paused ? "Wznów" : "Wstrzymaj", systemImage: peer.paused ? "play.fill" : "pause.fill")
                            .frame(maxWidth: .infinity)
                    }.buttonStyle(.bordered)
                    Button(role: .destructive) { model.send(.end, to: peer) } label: {
                        Text("Zakończ sesję").frame(maxWidth: .infinity)
                    }.buttonStyle(.borderedProminent).tint(.red)
                }.controlSize(.large).disabled(model.busy)
            } else if peer.phase == .starting || peer.phase == .closing {
                ProgressView().controlSize(.small).frame(height: 32)
            } else {
                HStack {
                    if peer.phase == .requested {
                        Button("Odmów") { model.send(.end, to: peer) }
                    }
                    Button { model.send(.start, to: peer, policy: model.choice) } label: {
                        Label("Otwórz Outlooka", systemImage: "arrow.up.forward.app")
                            .frame(maxWidth: .infinity)
                    }.buttonStyle(.borderedProminent)
                }.controlSize(.large).disabled(model.busy)
            }
        } else {
            Text("Czekam na lokalną usługę HTTP lub klienta uruchomionego z opcją stdio --menu.")
                .font(.callout).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
        }
    }
}
