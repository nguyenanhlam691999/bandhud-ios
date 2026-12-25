import SwiftUI

struct DebugConsoleView: View {
    @ObservedObject var appState: BandHudAppState
    @Environment(\.dismiss) private var dismiss
    @State private var copiedNotice = false

    var body: some View {
        NavigationStack {
            List {
                Section("ECU & AUTOSAR Telemetry") {
                    LabeledContent("Rust Core", value: "bandhud-core (UniFFI)")
                    LabeledContent("Hex PDU", value: appState.pdu.hexFramePreview)
                        .font(.caption.monospaced())
                    LabeledContent("AMS Tx", value: "\(appState.nowPlayingDriver.txCount)")
                }

                Section("Sự kiện DEM (\(appState.diagnostics.count))") {
                    ForEach(Array(appState.diagnostics.enumerated()), id: \.offset) { _, ev in
                        VStack(alignment: .leading, spacing: 3) {
                            HStack {
                                Text("\(ev.layer)/\(ev.dtcCode)")
                                    .font(.caption.bold().monospaced())
                                    .foregroundStyle(colorFor(ev.severity))
                                Spacer()
                            }
                            Text(ev.message)
                                .font(.caption)
                                .foregroundStyle(.primary)
                        }
                    }
                }
            }
            .navigationTitle("Log Debug Realtime")
            .toolbar {
                ToolbarItem(placement: .navigationBarLeading) {
                    Button("Xóa", role: .destructive) {
                        appState.clearDiagnostics()
                    }
                }
                ToolbarItem(placement: .navigationBarTrailing) {
                    HStack {
                        Button(copiedNotice ? "Đã chép" : "Sao chép") {
                            UIPasteboard.general.string = appState.buildDebugLogReport()
                            copiedNotice = true
                        }
                        Button("Đóng") { dismiss() }
                    }
                }
            }
        }
    }

    private func colorFor(_ sev: DiagnosticSeverity) -> Color {
        switch sev {
        case .info: return .cyan
        case .warning: return .orange
        case .fault: return .red
        }
    }
}
