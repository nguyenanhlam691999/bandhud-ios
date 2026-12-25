import SwiftUI

struct HudSettingsView: View {
    @ObservedObject var appState: BandHudAppState
    @State private var apiKeyDraft: String = ""

    var body: some View {
        Form {
            Section {
                SecureField("Nhập Google Routes API Key…", text: $apiKeyDraft)
                    .textInputAutocapitalization(.never)
                    .autocorrectionDisabled()
                HStack {
                    Button("Lưu API Key vào Keychain") {
                        appState.saveGoogleRoutesApiKey(apiKeyDraft)
                    }
                    .buttonStyle(.borderedProminent)
                    Spacer()
                    if !appState.googleRoutesApiKey.isEmpty {
                        Image(systemName: "checkmark.shield.fill")
                            .foregroundStyle(.green)
                    }
                }
            } header: {
                Text("Google Routes API v2")
            } footer: {
                Text("Bật Routes API trong Google Cloud Console. Lưu an toàn trong iOS Keychain trên máy cá nhân.")
            }

            Section("Phương tiện & Tuyến đường") {
                Picker(
                    "Chế độ di chuyển",
                    selection: Binding(
                        get: { appState.config.travelMode },
                        set: { mode in appState.updateConfig { $0.travelMode = mode } }
                    )
                ) {
                    Text("Xe máy (TWO_WHEELER)").tag(TravelMode.twoWheeler)
                    Text("Ô tô (DRIVE)").tag(TravelMode.drive)
                    Text("Đi bộ (WALK)").tag(TravelMode.walk)
                }

                Picker(
                    "Đơn vị tốc độ",
                    selection: Binding(
                        get: { appState.config.speedUnit },
                        set: { unit in appState.updateConfig { $0.speedUnit = unit } }
                    )
                ) {
                    Text("km/h").tag(SpeedUnit.kmh)
                    Text("mph").tag(SpeedUnit.mph)
                }
            }

            Section("Hiển thị HUD trên Mi Band 10") {
                Picker(
                    "Bố cục HUD",
                    selection: Binding(
                        get: { appState.config.layoutPreset },
                        set: { p in appState.updateConfig { $0.layoutPreset = p } }
                    )
                ) {
                    Text("Tối giản").tag(HudLayoutPreset.minimal)
                    Text("Tiêu chuẩn").tag(HudLayoutPreset.standard)
                    Text("Chi tiết (Telemetry)").tag(HudLayoutPreset.telemetry)
                }

                Picker(
                    "Kiểu tiêu đề HUD Nhạc",
                    selection: Binding(
                        get: { appState.config.musicHudTitleStyle },
                        set: { s in appState.updateConfig { $0.musicHudTitleStyle = s } }
                    )
                ) {
                    Text("Chữ rõ (150 m · Rẽ phải)").tag(MusicHudTitleStyle.clean)
                    Text("Nổi bật ([Rẽ phải] 150 m)").tag(MusicHudTitleStyle.bracket)
                    Text("Mũi tên (↱ 150 m · Rẽ phải)").tag(MusicHudTitleStyle.arrow)
                }

                Toggle(
                    "Bật HUD màn hình Nhạc (AMS)",
                    isOn: Binding(
                        get: { appState.config.musicHudEnabled },
                        set: { v in appState.updateConfig { $0.musicHudEnabled = v } }
                    )
                )

                Toggle(
                    "Giữ nền bằng silent audio (cá nhân)",
                    isOn: Binding(
                        get: { appState.config.silentAudioKeepalive },
                        set: { v in appState.updateConfig { $0.silentAudioKeepalive = v } }
                    )
                )

                Toggle(
                    "Đọc giọng nói rẽ (Tiếng Việt TTS)",
                    isOn: Binding(
                        get: { appState.config.voiceTtsEnabled },
                        set: { v in appState.updateConfig { $0.voiceTtsEnabled = v } }
                    )
                )

                Toggle(
                    "Tạm nhường khi đang nghe nhạc",
                    isOn: Binding(
                        get: { appState.config.yieldWhenMusicPlaying },
                        set: { v in appState.updateConfig { $0.yieldWhenMusicPlaying = v } }
                    )
                )
            }

            Section("Thông báo ANCS & Cảnh báo rẽ") {
                Toggle(
                    "Phản chiếu thông báo ANCS lên Mi Band",
                    isOn: Binding(
                        get: { appState.config.mirrorViaNotification },
                        set: { v in appState.updateConfig { $0.mirrorViaNotification = v } }
                    )
                )

                Stepper(
                    "Ngưỡng báo trước: \(appState.config.alertThresholdMeters) m",
                    value: Binding(
                        get: { Int(appState.config.alertThresholdMeters) },
                        set: { v in appState.updateConfig { $0.alertThresholdMeters = Int32(v) } }
                    ),
                    in: 50...500,
                    step: 50
                )

                Stepper(
                    "Chu kỳ keep-alive: \(appState.config.keepAliveIntervalSec)s",
                    value: Binding(
                        get: { Int(appState.config.keepAliveIntervalSec) },
                        set: { v in appState.updateConfig { $0.keepAliveIntervalSec = Int32(v) } }
                    ),
                    in: 0...120,
                    step: 10
                )

                Toggle(
                    "Tương phản cao AMOLED",
                    isOn: Binding(
                        get: { appState.config.highContrastOled },
                        set: { v in appState.updateConfig { $0.highContrastOled = v } }
                    )
                )

                Toggle(
                    "Giao diện tối",
                    isOn: Binding(
                        get: { appState.config.darkThemeEnabled },
                        set: { v in appState.updateConfig { $0.darkThemeEnabled = v } }
                    )
                )
            }
        }
        .onAppear {
            apiKeyDraft = appState.googleRoutesApiKey
        }
    }
}
