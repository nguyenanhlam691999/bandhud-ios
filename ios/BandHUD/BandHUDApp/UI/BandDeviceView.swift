import SwiftUI
import UniformTypeIdentifiers

struct BandDeviceView: View {
    @ObservedObject var appState: BandHudAppState

    @State private var authKeyDraft: String = ""
    @State private var showLogImporter = false
    @State private var showRpkImporter = false
    @State private var exportedZipUrl: URL?

    var body: some View {
        List {
            // 1. Xiaomi Band BLE Connection Hero
            Section("Xiaomi Smart Band (CoreBluetooth)") {
                HStack(spacing: 14) {
                    Image(systemName: appState.bleConnectionStatus == .connected ? "applewatch.radiowaves.left.and.right" : "applewatch")
                        .font(.title2)
                        .foregroundStyle(appState.bleConnectionStatus == .connected ? .green : .cyan)
                        .frame(width: 44, height: 44)
                        .background(Color(.tertiarySystemFill), in: RoundedRectangle(cornerRadius: 12))

                    VStack(alignment: .leading, spacing: 3) {
                        Text(appState.bleDeviceName ?? "Xiaomi Smart Band 10")
                            .font(.headline)
                        Text(appState.bleStatusDetail)
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    }
                }

                HStack(spacing: 12) {
                    if appState.bleConnectionStatus == .connected {
                        Button(role: .destructive) {
                            appState.bleDriver.disconnect()
                        } label: {
                            Label("Ngắt kết nối", systemImage: "xmark.circle")
                                .frame(maxWidth: .infinity)
                        }
                        .buttonStyle(.bordered)
                    } else if appState.bleConnectionStatus == .scanning {
                        Button {
                            appState.bleDriver.stopScan()
                        } label: {
                            Label("Dừng quét", systemImage: "stop.circle")
                                .frame(maxWidth: .infinity)
                        }
                        .buttonStyle(.bordered)
                    } else {
                        Button {
                            appState.bleDriver.startScan()
                        } label: {
                            Label("Quét Mi Band", systemImage: "dot.radiowaves.left.and.right")
                                .frame(maxWidth: .infinity)
                        }
                        .buttonStyle(.borderedProminent)
                    }
                }
            }

            // 2. Discovered BLE Devices
            if !appState.discoveredBands.isEmpty {
                Section("Thiết bị tìm thấy (\(appState.discoveredBands.count))") {
                    ForEach(appState.discoveredBands) { band in
                        Button {
                            appState.bleDriver.connect(deviceId: band.id)
                        } label: {
                            HStack {
                                VStack(alignment: .leading, spacing: 2) {
                                    Text(band.name)
                                        .font(.subheadline.weight(band.isXiaomiBand ? .semibold : .regular))
                                        .foregroundStyle(.primary)
                                    Text(band.id.uuidString.prefix(18) + "…")
                                        .font(.caption2.monospaced())
                                        .foregroundStyle(.secondary)
                                }
                                Spacer()
                                Text("\(band.rssi) dBm")
                                    .font(.caption.monospacedDigit())
                                    .foregroundStyle(band.isXiaomiBand ? .cyan : .secondary)
                            }
                        }
                    }
                }
            }

            // 3. iOS Permissions Checklist
            Section("Quyền hệ thống iOS") {
                permissionRow(
                    title: "Vị trí GPS nền (Always)",
                    ok: appState.hasLocationPermission,
                    actionTitle: "Cấp quyền"
                ) {
                    appState.locationDriver.requestPermissions()
                }
                permissionRow(
                    title: "Thông báo ANCS lên Mi Band",
                    ok: appState.hasNotificationPermission,
                    actionTitle: "Bật"
                ) {
                    appState.notificationDriver.requestPermission()
                }
                permissionRow(
                    title: "Bluetooth LE",
                    ok: appState.isBluetoothOn,
                    actionTitle: "Làm mới"
                ) {
                    appState.refreshPermissions()
                }
            }

            // 4. Personal Vela OS Lab (Auth Key + BLE 0xFE95 RPK + HTTP Bridge :8765)
            Section("Vela OS Lab (Cá nhân · Rust Wear v3)") {
                VStack(alignment: .leading, spacing: 8) {
                    Text("Xiaomi Auth Key (32 ký tự hex)")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                    HStack {
                        TextField("0123456789abcdef…", text: $authKeyDraft)
                            .font(.caption.monospaced())
                            .textInputAutocapitalization(.never)
                            .autocorrectionDisabled()
                            .textFieldStyle(.roundedBorder)
                        Button("Lưu") {
                            appState.saveBandAuthKey(authKeyDraft)
                        }
                        .buttonStyle(.bordered)
                    }
                    HStack(spacing: 10) {
                        Button {
                            showLogImporter = true
                        } label: {
                            Label("Quét từ file log/zip", systemImage: "doc.text.magnifyingglass")
                                .font(.caption)
                        }
                        .buttonStyle(.bordered)

                        Button {
                            showRpkImporter = true
                        } label: {
                            Label("Chọn tệp .rpk", systemImage: "shippingbox")
                                .font(.caption)
                        }
                        .buttonStyle(.bordered)
                    }
                    if let scanMsg = appState.authScanMessage {
                        Text(scanMsg)
                            .font(.caption2)
                            .foregroundStyle(.secondary)
                    }
                }

                if let pkg = appState.selectedRpkInfo {
                    VStack(alignment: .leading, spacing: 4) {
                        Text("Gói hiện tại: \(pkg.fileName)")
                            .font(.subheadline.weight(.semibold))
                        Text("\(pkg.packageName) · v\(pkg.versionName) · \(pkg.sizeBytes) B · MD5 \(pkg.md5Hex.prefix(8))…")
                            .font(.caption2.monospaced())
                            .foregroundStyle(.secondary)
                    }
                }

                VStack(alignment: .leading, spacing: 8) {
                    Button {
                        appState.startExperimentalBleRpkInstall()
                    } label: {
                        Label("Nạp .rpk thử nghiệm qua BLE 0xFE95", systemImage: "bolt.horizontal.circle.fill")
                            .frame(maxWidth: .infinity)
                    }
                    .buttonStyle(.borderedProminent)
                    .disabled(appState.bleConnectionStatus != .connected)

                    if appState.rpkProgressPercent > 0 {
                        ProgressView(value: Double(appState.rpkProgressPercent), total: 100.0)
                    }
                    Text(appState.rpkStatusMessage)
                        .font(.caption2)
                        .foregroundStyle(.secondary)
                }

                Toggle(
                    "Vela Interconnect HTTP Bridge (:8765)",
                    isOn: Binding(
                        get: { appState.config.velaBridgeServerEnabled },
                        set: { val in appState.updateConfig { $0.velaBridgeServerEnabled = val; $0.velaQuickAppEnabled = val } }
                    )
                )

                if let zipUrl = exportedZipUrl {
                    ShareLink(item: zipUrl) {
                        Label("Chia sẻ BandHUD-Vela-QuickApp.zip", systemImage: "square.and.arrow.up")
                    }
                } else {
                    Button {
                        exportedZipUrl = appState.exportVelaProjectZipFile()
                    } label: {
                        Label("Xuất mã nguồn Vela QuickApp (.zip)", systemImage: "doc.zipper")
                    }
                }
            }
        }
        .onAppear {
            authKeyDraft = appState.bandAuthKey
            appState.refreshPermissions()
        }
        .fileImporter(
            isPresented: $showLogImporter,
            allowedContentTypes: [.plainText, .json, .zip, .data],
            allowsMultipleSelection: false
        ) { result in
            if case .success(let urls) = result, let first = urls.first {
                appState.importAuthKeyLogFile(from: first)
                authKeyDraft = appState.bandAuthKey
            }
        }
        .fileImporter(
            isPresented: $showRpkImporter,
            allowedContentTypes: [.data, .zip],
            allowsMultipleSelection: false
        ) { result in
            if case .success(let urls) = result, let first = urls.first {
                appState.importExternalRpk(from: first)
            }
        }
    }

    private func permissionRow(title: String, ok: Bool, actionTitle: String, action: @escaping () -> Void) -> some View {
        HStack {
            Image(systemName: ok ? "checkmark.circle.fill" : "exclamationmark.circle.fill")
                .foregroundStyle(ok ? .green : .orange)
            Text(title)
                .font(.subheadline)
            Spacer()
            if !ok {
                Button(actionTitle, action: action)
                    .buttonStyle(.bordered)
                    .controlSize(.small)
            }
        }
    }
}
