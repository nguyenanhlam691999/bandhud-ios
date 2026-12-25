import SwiftUI

struct HudDashboardView: View {
    @ObservedObject var appState: BandHudAppState

    var body: some View {
        ScrollView {
            VStack(spacing: 18) {
                // 1. Live Status Strip
                statusStrip

                // 2. Destination Input / Google Routes API v2 Bar
                destinationCard

                // 3. Mi Band 10 Capsule Preview
                MiBandHudPreview(
                    pdu: appState.pdu,
                    preset: appState.config.layoutPreset,
                    isConnected: appState.bleConnectionStatus == .connected || appState.isMusicHudActive,
                    highContrast: appState.config.highContrastOled
                )

                // 4. 3-Column Metrics
                HStack {
                    metricItem(title: "Rẽ sau", value: appState.pdu.distanceLabel, color: .cyan)
                    Spacer()
                    metricItem(title: "Tốc độ", value: appState.pdu.speedLabel, color: .primary)
                    Spacer()
                    metricItem(title: "ETA", value: appState.pdu.etaLabel, color: .green)
                }
                .padding(.horizontal, 12)

                // 5. MediaSession (AMS) & Control Card
                musicHudControlCard

                if let banner = appState.statusBanner, !banner.isEmpty {
                    Text(banner)
                        .font(.footnote)
                        .foregroundStyle(.secondary)
                        .multilineTextAlignment(.center)
                        .padding(.horizontal)
                }
            }
            .padding(.horizontal, 20)
            .padding(.vertical, 12)
        }
    }

    private var statusStrip: some View {
        HStack(spacing: 8) {
            Circle()
                .fill(appState.navigation.isActive ? Color.green : (appState.googleRoutesApiKey.isEmpty ? Color.orange : Color.cyan))
                .frame(width: 8, height: 8)
            Text(statusHeadline)
                .font(.subheadline.weight(.semibold))
                .lineLimit(1)
            Spacer()
            Text(appState.isMusicHudActive ? "AMS Live" : appState.bleConnectionStatus.rawValue)
                .font(.caption.weight(.medium))
                .foregroundStyle(appState.isMusicHudActive ? .green : .secondary)
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 10)
        .background(Color(.secondarySystemBackground), in: RoundedRectangle(cornerRadius: 14))
    }

    private var statusHeadline: String {
        if appState.navigation.isActive && appState.navigation.isSimulated {
            return "Đang thử phát HUD Nhạc (AMS)"
        }
        if appState.navigation.isActive {
            return appState.navigation.offRoute ? "Đang tính lại tuyến Google Routes…" : "Đang dẫn đường Google Routes"
        }
        if appState.googleRoutesApiKey.isEmpty {
            return "Chưa nhập Google Routes API Key"
        }
        return "Sẵn sàng · Nhập điểm đến hoặc Chia sẻ Maps"
    }

    private var destinationCard: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 8) {
                TextField("Địa chỉ, tọa độ hoặc dán link Google Maps…", text: $appState.destinationInput)
                    .textFieldStyle(.roundedBorder)
                    .submitLabel(.go)
                    .onSubmit {
                        appState.startNavigationToInput(appState.destinationInput)
                    }

                Button {
                    if let clip = UIPasteboard.general.string, !clip.isEmpty {
                        appState.destinationInput = clip
                    }
                } label: {
                    Image(systemName: "doc.on.clipboard")
                }
                .buttonStyle(.bordered)
                .accessibilityLabel("Dán từ bộ nhớ tạm")
            }

            HStack(spacing: 10) {
                Button {
                    appState.startNavigationToInput(appState.destinationInput)
                } label: {
                    HStack {
                        if appState.isRouting {
                            ProgressView().controlSize(.small)
                        } else {
                            Image(systemName: "arrow.triangle.turn.up.right.diamond.fill")
                        }
                        Text(appState.isRouting ? "Đang tìm…" : "Dẫn đường")
                    }
                    .frame(maxWidth: .infinity)
                }
                .buttonStyle(.borderedProminent)
                .disabled(appState.isRouting || appState.destinationInput.trimmingCharacters(in: .whitespaces).isEmpty)

                if appState.navigation.isActive {
                    Button(role: .destructive) {
                        appState.stopNavigation()
                    } label: {
                        Label("Dừng", systemImage: "stop.fill")
                    }
                    .buttonStyle(.bordered)
                }
            }
        }
        .padding(14)
        .background(Color(.secondarySystemBackground), in: RoundedRectangle(cornerRadius: 18))
    }

    private var musicHudControlCard: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Label("HUD màn hình Nhạc (AMS)", systemImage: "music.note")
                    .font(.headline)
                Spacer()
                if let cmd = appState.lastWristCommand {
                    Text(cmd)
                        .font(.caption2)
                        .foregroundStyle(.cyan)
                }
            }

            VStack(alignment: .leading, spacing: 4) {
                Text(appState.pdu.musicTitle)
                    .font(.subheadline.weight(.bold))
                Text(appState.pdu.musicArtist)
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }

            HStack(spacing: 10) {
                Button {
                    appState.startMusicHudTest()
                } label: {
                    Label("Thử HUD 1 chạm", systemImage: "play.fill")
                        .frame(maxWidth: .infinity)
                }
                .buttonStyle(.bordered)

                if appState.navigation.isSimulated {
                    Button {
                        appState.nextMusicHudTestStep()
                    } label: {
                        Label("Bước tiếp", systemImage: "forward.fill")
                    }
                    .buttonStyle(.borderedProminent)
                } else {
                    Button {
                        appState.openGoogleMapsSideBySide()
                    } label: {
                        Label("Mở Maps", systemImage: "map.fill")
                    }
                    .buttonStyle(.bordered)
                }
            }
        }
        .padding(16)
        .background(Color(.secondarySystemBackground), in: RoundedRectangle(cornerRadius: 18))
    }

    private func metricItem(title: String, value: String, color: Color) -> some View {
        VStack(spacing: 4) {
            Text(title)
                .font(.caption)
                .foregroundStyle(.secondary)
            Text(value)
                .font(.title3.weight(.bold))
                .foregroundStyle(color)
        }
    }
}
