import AppKit
import SwiftUI

struct ClientSetup: View {
    @Binding var http: Bool
    @Binding var copied: String?

    static let endpoint = "http://127.0.0.1:40617/mcp"
    static let command = Bundle.main.bundleURL.appendingPathComponent("Contents/MacOS/outlook-mcp").path
    static let tokenFile = FileManager.default.homeDirectoryForCurrentUser
        .appendingPathComponent(".rusty-outlook-mcp/http.token")

    static func configuration(command: String) throws -> String {
        let config: [String: Any] = ["mcpServers": ["outlook": [
            "command": command, "args": ["stdio", "--menu"]
        ]]]
        let data = try JSONSerialization.data(withJSONObject: config, options: [.prettyPrinted, .sortedKeys, .withoutEscapingSlashes])
        return String(decoding: data, as: UTF8.self)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Picker("Client transport", selection: $http) {
                Text("Streamable HTTP").tag(true)
                Text("stdio").tag(false)
            }.labelsHidden().pickerStyle(.segmented)
            if http {
                HStack {
                    Text(verbatim: Self.endpoint).font(.system(size: 11, design: .monospaced))
                        .lineLimit(1).minimumScaleFactor(0.9).textSelection(.enabled)
                    Spacer(minLength: 2)
                    copyButton("Copy URL", value: Self.endpoint)
                }
                Divider()
                HStack {
                    Label("Bearer token", systemImage: "key")
                    Spacer()
                    Button("Show in Finder") {
                        NSWorkspace.shared.activateFileViewerSelecting([Self.tokenFile])
                    }.help("Locate http.token without displaying or copying the secret")
                }
            } else {
                Text(verbatim: Self.command).font(.system(size: 11, design: .monospaced))
                    .textSelection(.enabled).fixedSize(horizontal: false, vertical: true)
                HStack {
                    Text("stdio --menu").font(.system(size: 11, design: .monospaced))
                    Spacer(minLength: 4)
                    copyButton("Copy Path", value: Self.command)
                    if let config = try? Self.configuration(command: Self.command) {
                        copyButton("Copy JSON", value: config)
                    }
                }
            }
        }
        .font(.system(size: 12)).controlSize(.small)
        .onChange(of: http) { copied = nil }
        .task(id: copied) {
            guard copied != nil else { return }
            do { try await Task.sleep(for: .seconds(2)) } catch { return }
            copied = nil
        }
    }

    private func copyButton(_ title: String, value: String) -> some View {
        Button(copied == title ? "Copied" : title) {
            let board = NSPasteboard.general
            board.prepareForNewContents(with: .currentHostOnly)
            if board.setString(value, forType: .string) { copied = title }
        }
    }
}
