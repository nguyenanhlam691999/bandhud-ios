import CoreLocation
import Foundation
import SwiftUI
import UIKit

/// Presentation + AUTOSAR Runtime Container for iOS.
/// Bridges the Rust `BandHudEngine` (UniFFI) to all iOS MCAL drivers and SwiftUI views.
@MainActor
final class BandHudAppState: ObservableObject {
    private static let configDefaultsKey = "bandhud_ios_config_v1"
    private static let apiKeyKeychainKey = "google_routes_api_key"
    private static let authKeyKeychainKey = "xiaomi_band_auth_key"

    let engine: BandHudEngine
    let locationDriver = LocationDriver()
    let nowPlayingDriver = NowPlayingHudDriver()
    let notificationDriver = NotificationDriver()
    let bleDriver = CoreBluetoothDriver()
    let velaBridge = VelaBridgeServer()

    @Published var config: HudConfigSignal
    @Published var ecuMode: EcuMode = .standby
    @Published var navigation: NavigationSignal
    @Published var pdu: HudFramePdu
    @Published var diagnostics: [DiagnosticEvent] = []

    @Published var destinationInput: String = ""
    @Published var isRouting: Bool = false
    @Published var statusBanner: String?

    @Published var googleRoutesApiKey: String = ""
    @Published var bandAuthKey: String = ""

    // Mirrored MCAL states for SwiftUI reactivity
    @Published var hasLocationPermission: Bool = false
    @Published var hasNotificationPermission: Bool = false
    @Published var isBluetoothOn: Bool = false
    @Published var bleConnectionStatus: BleConnectionStatus = .disconnected
    @Published var bleDeviceName: String?
    @Published var bleStatusDetail: String = "Sẵn sàng quét Xiaomi Smart Band 10"
    @Published var bleBatteryPercent: Int?
    @Published var discoveredBands: [DiscoveredBleBand] = []

    @Published var isMusicHudActive: Bool = false
    @Published var lastWristCommand: String?
    @Published var isVelaBridgeRunning: Bool = false

    @Published var selectedRpkInfo: RpkPackageInfo?
    @Published var rpkPhase: RpkBlePhase = .idle
    @Published var rpkProgressPercent: Int = 0
    @Published var rpkStatusMessage: String = "Sẵn sàng nạp .rpk thử nghiệm qua BLE 0xFE95"
    @Published var authScanMessage: String?

    private var loadedRpkBytes: Data?
    private var keepAliveTimer: Timer?
    private var rerouteTask: Task<Void, Never>?

    init() {
        let initialConfig = Self.loadSavedConfig()
        self.config = initialConfig
        self.engine = BandHudEngine(initialConfig: initialConfig)
        let bootPlan = engine.stopNavigation(nowMs: Self.nowMs())
        self.navigation = bootPlan.navigation
        self.pdu = bootPlan.pdu
        self.googleRoutesApiKey = KeychainStore.load(forKey: Self.apiKeyKeychainKey)
        self.bandAuthKey = KeychainStore.load(forKey: Self.authKeyKeychainKey)
        self.diagnostics = engine.recentDiagnostics()

        wireDrivers()
        refreshPermissions()
        loadBuiltInDefaultRpk()
    }

    private func wireDrivers() {
        locationDriver.onAuthorizationChanged = { [weak self] _ in
            Task { @MainActor in
                self?.hasLocationPermission = self?.locationDriver.hasLocationPermission ?? false
            }
        }

        locationDriver.onGpsSample = { [weak self] loc in
            Task { @MainActor in
                self?.handleGpsFix(loc)
            }
        }

        locationDriver.onLog = { [weak self] code, msg in
            Task { @MainActor in self?.log(code, layer: "Location", message: msg) }
        }

        nowPlayingDriver.onLog = { [weak self] code, msg in
            Task { @MainActor in self?.log(code, layer: "MusicHud", message: msg) }
        }
        nowPlayingDriver.onWristPlayPause = { [weak self] in
            Task { @MainActor in
                guard let self else { return }
                self.lastWristCommand = self.nowPlayingDriver.lastWristCommand
                let plan = self.engine.repushActiveHud(nowMs: Self.nowMs())
                self.applyDispatchPlan(plan)
            }
        }
        nowPlayingDriver.onWristNext = { [weak self] in
            Task { @MainActor in
                guard let self else { return }
                self.lastWristCommand = self.nowPlayingDriver.lastWristCommand
                let plan = self.engine.cycleLayoutPreset(nowMs: Self.nowMs())
                self.config = self.engine.currentConfig()
                Self.saveConfig(self.config)
                self.applyDispatchPlan(plan)
            }
        }
        nowPlayingDriver.onWristPrevious = { [weak self] in
            Task { @MainActor in
                guard let self else { return }
                self.lastWristCommand = self.nowPlayingDriver.lastWristCommand
                let plan = self.engine.repushActiveHud(nowMs: Self.nowMs())
                self.applyDispatchPlan(plan)
            }
        }
        nowPlayingDriver.onWristStop = { [weak self] in
            Task { @MainActor in
                self?.stopNavigation()
            }
        }

        notificationDriver.onLog = { [weak self] code, msg in
            Task { @MainActor in self?.log(code, layer: "ANCS", message: msg) }
        }

        bleDriver.onStateUpdated = { [weak self] in
            Task { @MainActor in self?.syncBleSnapshot() }
        }
        bleDriver.onLog = { [weak self] code, msg in
            Task { @MainActor in self?.log(code, layer: "BLE", message: msg) }
        }
        bleDriver.onRpkProgress = { [weak self] phase, pct, msg in
            Task { @MainActor in
                self?.rpkPhase = phase
                self?.rpkProgressPercent = pct
                self?.rpkStatusMessage = msg
            }
        }

        velaBridge.onLog = { [weak self] code, msg in
            Task { @MainActor in
                self?.isVelaBridgeRunning = self?.velaBridge.isRunning ?? false
                self?.log(code, layer: "VelaBridge", message: msg)
            }
        }
    }

    func refreshPermissions() {
        hasLocationPermission = locationDriver.hasLocationPermission
        notificationDriver.refreshAuthorizationStatus { [weak self] ok in
            self?.hasNotificationPermission = ok
        }
        bleDriver.syncSystemConnectedBands()
        syncBleSnapshot()
    }

    private func syncBleSnapshot() {
        isBluetoothOn = bleDriver.isBluetoothPoweredOn
        bleConnectionStatus = bleDriver.connectionStatus
        bleDeviceName = bleDriver.connectedDeviceName
        bleStatusDetail = bleDriver.statusDetail
        bleBatteryPercent = bleDriver.batteryPercent
        discoveredBands = bleDriver.discoveredBands
    }

    // MARK: - Incoming Share URL (from Share Extension or `bandhud://share?q=...`)

    func handleIncomingUrl(_ url: URL) {
        guard url.scheme?.lowercased() == "bandhud" else { return }
        let comps = URLComponents(url: url, resolvingAgainstBaseURL: false)
        if let raw = comps?.queryItems?.first(where: { $0.name == "q" })?.value,
           !raw.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            destinationInput = raw
            log("SHARE_RX", layer: "ShareExt", message: "Nhận điểm đến từ Google Maps: \(raw.prefix(64))")
            startNavigationToInput(raw)
        }
    }

    // MARK: - Google Routes API v2 Navigation Flow

    func startNavigationToInput(_ rawInput: String) {
        let trimmed = rawInput.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else {
            statusBanner = "Vui lòng nhập địa chỉ, tọa độ hoặc dán link Google Maps"
            return
        }
        guard !googleRoutesApiKey.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
            statusBanner = "Hãy nhập Google Routes API Key trong tab Cấu hình trước"
            return
        }

        isRouting = true
        statusBanner = "Đang tính tuyến Google Routes (\(travelModeLabel(config.travelMode)))…"
        locationDriver.startNavigationUpdates()

        Task {
            defer { isRouting = false }

            // 1. Parse destination via Rust ASW; expand maps.app.goo.gl if needed
            var target = engine.parseDestination(rawInput: trimmed)
            if target.needsUrlExpansion && !target.sourceUrl.isEmpty {
                if let expanded = await GoogleRoutesNetworkDriver.expandShortMapsUrl(target.sourceUrl) {
                    let reparsed = engine.parseDestination(rawInput: "\(target.title)\n\(expanded)")
                    target = reparsed
                    log("URL_EXPAND", layer: "ShareParser", message: "Giải nén link rút gọn -> \(target.address)")
                }
            }

            // 2. Wait briefly for a real CoreLocation GPS origin if not locked yet
            let origin = await resolveOriginCoordinate()
            guard let origin else {
                statusBanner = "Chưa lấy được vị trí GPS hiện tại — hãy cấp quyền Vị trí"
                return
            }

            await computeAndStartRoute(origin: origin, target: target)
        }
    }

    private func computeAndStartRoute(origin: LatLng, target: RouteTarget) async {
        do {
            let req = try engine.buildRoutesRequest(origin: origin, target: target)
            let responseJson = try await GoogleRoutesNetworkDriver.computeRoutes(
                urlString: req.url,
                fieldMask: req.fieldMask,
                bodyJson: req.bodyJson,
                apiKey: googleRoutesApiKey
            )
            let plan = try engine.startGoogleRoute(
                target: target,
                routesResponseJson: responseJson,
                nowMs: Self.nowMs(),
                tzOffsetSec: Int32(TimeZone.current.secondsFromGMT())
            )
            applyDispatchPlan(plan)
            startKeepAliveTimer()
            statusBanner = "Đang dẫn đường tới \(target.title) — mở mục Nhạc trên Mi Band"
        } catch {
            log("ROUTES_ERR", layer: "GoogleRoutes", severity: .warning, message: error.localizedDescription)
            statusBanner = error.localizedDescription
        }
    }

    private func resolveOriginCoordinate() async -> LatLng? {
        if let loc = locationDriver.latestLocation {
            return LatLng(latitude: loc.coordinate.latitude, longitude: loc.coordinate.longitude)
        }
        locationDriver.requestSingleFix()
        for _ in 0..<20 {
            try? await Task.sleep(nanoseconds: 250_000_000)
            if let loc = locationDriver.latestLocation {
                return LatLng(latitude: loc.coordinate.latitude, longitude: loc.coordinate.longitude)
            }
        }
        return nil
    }

    private func handleGpsFix(_ loc: CLLocation) {
        let speedKmh = loc.speed >= 0 ? Int32((loc.speed * 3.6).rounded()) : 0
        let heading = loc.course >= 0 ? Int32(loc.course.rounded()) : 0
        let sample = GpsSample(
            latitude: loc.coordinate.latitude,
            longitude: loc.coordinate.longitude,
            speedKmh: speedKmh,
            headingDegrees: heading,
            accuracyMeters: Float(loc.horizontalAccuracy),
            timestampMs: Int64(loc.timestamp.timeIntervalSince1970 * 1000.0)
        )
        let plan = engine.onGpsSample(sample: sample, tzOffsetSec: Int32(TimeZone.current.secondsFromGMT()))
        applyDispatchPlan(plan)

        if plan.shouldRequestReroute, let target = engine.activeTarget() {
            triggerAutoReroute(
                origin: LatLng(latitude: loc.coordinate.latitude, longitude: loc.coordinate.longitude),
                target: target
            )
        }
    }

    private func triggerAutoReroute(origin: LatLng, target: RouteTarget) {
        rerouteTask?.cancel()
        rerouteTask = Task {
            statusBanner = "Đi lệch tuyến — đang tính lại đường qua Google Routes…"
            await computeAndStartRoute(origin: origin, target: target)
        }
    }

    // MARK: - 1-Tap Music HUD Test Mode & Open Google Maps Side-by-Side

    func startMusicHudTest() {
        let plan = engine.startMusicHudTest(
            nowMs: Self.nowMs(),
            tzOffsetSec: Int32(TimeZone.current.secondsFromGMT())
        )
        applyDispatchPlan(plan)
        startKeepAliveTimer()
        statusBanner = "Đang phát HUD Nhạc thử — mở màn hình Nhạc trên Mi Band để kiểm tra"
    }

    func nextMusicHudTestStep() {
        let plan = engine.nextMusicHudTestStep(
            nowMs: Self.nowMs(),
            tzOffsetSec: Int32(TimeZone.current.secondsFromGMT())
        )
        applyDispatchPlan(plan)
    }

    func stopNavigation() {
        rerouteTask?.cancel()
        stopKeepAliveTimer()
        locationDriver.stopUpdates()
        let plan = engine.stopNavigation(nowMs: Self.nowMs())
        applyDispatchPlan(plan)
        statusBanner = "Đã dừng dẫn đường & tắt HUD"
    }

    func openGoogleMapsSideBySide() {
        let target = engine.activeTarget()
        let urlStr: String
        if let lat = target?.latitude, let lon = target?.longitude {
            urlStr = "comgooglemaps://?daddr=\(lat),\(lon)&directionsmode=driving"
        } else if let q = target?.address.addingPercentEncoding(withAllowedCharacters: .urlQueryAllowed), !q.isEmpty {
            urlStr = "comgooglemaps://?daddr=\(q)&directionsmode=driving"
        } else {
            urlStr = "comgooglemaps://"
        }
        if let appUrl = URL(string: urlStr), UIApplication.shared.canOpenURL(appUrl) {
            UIApplication.shared.open(appUrl)
        } else if let webUrl = URL(string: "https://maps.google.com") {
            UIApplication.shared.open(webUrl)
        }
    }

    // MARK: - Execute Rust Dispatch Plan on iOS MCAL

    private func applyDispatchPlan(_ plan: HudDispatchPlan) {
        ecuMode = plan.ecuMode
        navigation = plan.navigation
        pdu = plan.pdu
        diagnostics = engine.recentDiagnostics()

        if plan.shouldClearHud {
            nowPlayingDriver.stopSession()
            notificationDriver.clearAllHudNotifications()
            isMusicHudActive = false
            return
        }

        if plan.shouldUpdateNowPlaying {
            let ok = nowPlayingDriver.updateHudFrame(
                pdu: plan.pdu,
                config: config,
                isPaused: plan.navigation.isPaused
            )
            isMusicHudActive = ok && nowPlayingDriver.isSessionActive
        } else if !config.musicHudEnabled {
            nowPlayingDriver.stopSession()
            isMusicHudActive = false
        }

        if plan.shouldPostNotification {
            notificationDriver.postTurnNotification(
                title: plan.pdu.notificationTitle,
                body: plan.pdu.notificationBody,
                silentKeepAlive: plan.isSilentKeepalive
            )
        }

        if plan.shouldTriggerBleAlert {
            _ = bleDriver.sendImmediateAlert(level: plan.bleAlertLevel)
        }

        if plan.shouldSpeakTts, let spoken = plan.pdu.spokenPrompt {
            nowPlayingDriver.speakVietnamese(spoken)
        }

        if plan.shouldSendVelaJson {
            velaBridge.updatePayload(plan.pdu.velaJsonPayload)
        }
    }

    private func startKeepAliveTimer() {
        stopKeepAliveTimer()
        keepAliveTimer = Timer.scheduledTimer(withTimeInterval: 2.0, repeats: true) { [weak self] _ in
            Task { @MainActor in
                guard let self, self.navigation.isActive else { return }
                let plan = self.engine.onKeepaliveTick(nowMs: Self.nowMs())
                if plan.isSilentKeepalive {
                    self.applyDispatchPlan(plan)
                }
            }
        }
    }

    private func stopKeepAliveTimer() {
        keepAliveTimer?.invalidate()
        keepAliveTimer = nil
    }

    // MARK: - Config, Credentials & Vela Lab

    func updateConfig(_ mutate: (inout HudConfigSignal) -> Void) {
        var next = config
        mutate(&next)
        config = next
        Self.saveConfig(next)
        let plan = engine.updateConfig(config: next, nowMs: Self.nowMs())
        applyDispatchPlan(plan)

        if next.velaBridgeServerEnabled != velaBridge.isRunning {
            if next.velaBridgeServerEnabled {
                _ = velaBridge.start()
            } else {
                velaBridge.stop()
            }
            isVelaBridgeRunning = velaBridge.isRunning
        }
    }

    func saveGoogleRoutesApiKey(_ key: String) {
        let trimmed = key.trimmingCharacters(in: .whitespacesAndNewlines)
        googleRoutesApiKey = trimmed
        KeychainStore.save(trimmed, forKey: Self.apiKeyKeychainKey)
        statusBanner = trimmed.isEmpty ? "Đã xóa Google Routes API Key" : "Đã lưu Google Routes API Key vào Keychain"
    }

    func saveBandAuthKey(_ raw: String) {
        let clean = sanitizeXiaomiAuthKey(raw: raw)
        bandAuthKey = clean
        KeychainStore.save(clean, forKey: Self.authKeyKeychainKey)
        statusBanner = validateXiaomiAuthKey(raw: clean)
            ? "Đã lưu Xiaomi Auth Key (32 hex) vào Keychain"
            : "Auth Key chưa đủ 32 ký tự hex"
    }

    func loadBuiltInDefaultRpk() {
        let bundleId = Bundle.main.bundleIdentifier ?? "com.personal.bandhud.ios"
        let bytes = generateBuiltInRpk(
            companionBundleId: bundleId,
            profile: config.velaBandProfile,
            keepScreenOn: config.velaKeepScreenOn
        )
        let fileName = "BandHUD_Vela_\(profileShortKey(config.velaBandProfile)).rpk"
        if let info = try? inspectRpkPackage(fileName: fileName, rawBytes: bytes, isBuiltInDefault: true) {
            selectedRpkInfo = info
            loadedRpkBytes = bytes
            rpkStatusMessage = "Gói mặc định sẵn sàng: \(info.fileName) (\(info.sizeBytes) B)"
        }
    }

    func importExternalRpk(from url: URL) {
        let scoped = url.startAccessingSecurityScopedResource()
        defer { if scoped { url.stopAccessingSecurityScopedResource() } }
        do {
            let data = try Data(contentsOf: url)
            let info = try inspectRpkPackage(fileName: url.lastPathComponent, rawBytes: data, isBuiltInDefault: false)
            selectedRpkInfo = info
            loadedRpkBytes = data
            rpkStatusMessage = "Đã nạp \(info.fileName) (\(info.packageName) v\(info.versionName))"
            log("RPK_LOAD", layer: "VelaLab", message: rpkStatusMessage)
        } catch {
            rpkStatusMessage = "Lỗi đọc .rpk: \(error.localizedDescription)"
        }
    }

    func importAuthKeyLogFile(from url: URL) {
        let scoped = url.startAccessingSecurityScopedResource()
        defer { if scoped { url.stopAccessingSecurityScopedResource() } }
        do {
            let data = try Data(contentsOf: url)
            let result = scanAuthKeyFile(fileName: url.lastPathComponent, data: data)
            authScanMessage = result.statusMessage
            if let top = result.candidates.first {
                saveBandAuthKey(top.keyHex)
                log("AUTH_SCAN_OK", layer: "VelaLab", message: "Tìm thấy Auth Key (\(top.matchedField)) trong \(top.sourceFileName)")
            }
        } catch {
            authScanMessage = "Không đọc được tệp log: \(error.localizedDescription)"
        }
    }

    func startExperimentalBleRpkInstall() {
        guard let pkg = selectedRpkInfo, let bytes = loadedRpkBytes else {
            rpkStatusMessage = "Chưa có gói .rpk"
            return
        }
        guard validateXiaomiAuthKey(raw: bandAuthKey) else {
            rpkStatusMessage = "Cần nhập đúng 32 ký tự hex Auth Key trước"
            return
        }
        bleDriver.startRpkInstall(pkgInfo: pkg, rpkBytes: bytes, authKeyHex: bandAuthKey)
    }

    func exportVelaProjectZipFile() -> URL? {
        let bundleId = Bundle.main.bundleIdentifier ?? "com.personal.bandhud.ios"
        let zipData = generateVelaQuickappZip(
            companionBundleId: bundleId,
            profile: config.velaBandProfile,
            keepScreenOn: config.velaKeepScreenOn
        )
        let outUrl = FileManager.default.temporaryDirectory.appendingPathComponent("BandHUD-Vela-QuickApp.zip")
        do {
            try zipData.write(to: outUrl, options: .atomic)
            log("VELA_ZIP", layer: "VelaLab", message: "Đã xuất dự án Vela QuickApp (\(zipData.count) B)")
            return outUrl
        } catch {
            return nil
        }
    }

    func clearDiagnostics() {
        engine.clearDiagnostics()
        diagnostics = []
    }

    func buildDebugLogReport() -> String {
        let fmt = DateFormatter()
        fmt.dateFormat = "HH:mm:ss.SSS"
        var lines = [
            "=== BandHUD iOS (Rust Core) Debug Log ===",
            "Device: \(UIDevice.current.model) iOS \(UIDevice.current.systemVersion)",
            "Perms: GPS=\(hasLocationPermission) Notif=\(hasNotificationPermission) BT=\(isBluetoothOn)",
            "BLE: \(bleConnectionStatus.rawValue) (\(bleDeviceName ?? "none")) · \(bleStatusDetail)",
            "AMS MusicHUD: active=\(isMusicHudActive) tx=\(nowPlayingDriver.txCount)",
            "--- Events (\(diagnostics.count)) ---"
        ]
        for ev in diagnostics {
            let ts = ev.timestampMs > 0 ? fmt.string(from: Date(timeIntervalSince1970: Double(ev.timestampMs) / 1000.0)) : "--:--:--"
            lines.append("\(ts) [\(ev.layer)/\(ev.dtcCode)] \(ev.message)")
        }
        return lines.joined(separator: "\n")
    }

    func log(_ code: String, layer: String, severity: DiagnosticSeverity = .info, message: String) {
        engine.logDiagnostic(
            dtcCode: code,
            layer: layer,
            severity: severity,
            message: message,
            timestampMs: Self.nowMs()
        )
        diagnostics = engine.recentDiagnostics()
    }

    // MARK: - Helpers & Persistence

    static func nowMs() -> Int64 {
        Int64(Date().timeIntervalSince1970 * 1000.0)
    }

    private func travelModeLabel(_ mode: TravelMode) -> String {
        switch mode {
        case .twoWheeler: return "Xe máy"
        case .drive: return "Ô tô"
        case .walk: return "Đi bộ"
        }
    }

    private func profileShortKey(_ profile: VelaBandProfile) -> String {
        switch profile {
        case .band10: return "band10"
        case .band9: return "band9"
        case .band8Pro: return "band8pro"
        }
    }

    private static func defaultConfig() -> HudConfigSignal {
        HudConfigSignal(
            layoutPreset: .standard,
            vibrationPattern: .standard,
            alertThresholdMeters: 150,
            speedUnit: .kmh,
            travelMode: .twoWheeler,
            mirrorViaNotification: true,
            musicHudEnabled: true,
            musicHudTitleStyle: .clean,
            yieldWhenMusicPlaying: false,
            voiceTtsEnabled: false,
            silentAudioKeepalive: true,
            highContrastOled: true,
            darkThemeEnabled: true,
            autoWakeOnTurn: true,
            keepAliveIntervalSec: 20,
            velaQuickAppEnabled: false,
            velaBandProfile: .band10,
            velaBridgeServerEnabled: false,
            velaKeepScreenOn: true
        )
    }

    private static func loadSavedConfig() -> HudConfigSignal {
        let d = UserDefaults.standard
        guard d.bool(forKey: "\(configDefaultsKey)_saved") else { return defaultConfig() }
        let preset: HudLayoutPreset = {
            switch d.string(forKey: "\(configDefaultsKey)_preset") {
            case "minimal": return .minimal
            case "telemetry": return .telemetry
            default: return .standard
            }
        }()
        let mode: TravelMode = {
            switch d.string(forKey: "\(configDefaultsKey)_mode") {
            case "drive": return .drive
            case "walk": return .walk
            default: return .twoWheeler
            }
        }()
        let titleStyle: MusicHudTitleStyle = {
            switch d.string(forKey: "\(configDefaultsKey)_titleStyle") {
            case "bracket": return .bracket
            case "arrow": return .arrow
            default: return .clean
            }
        }()
        let speedUnit: SpeedUnit = d.string(forKey: "\(configDefaultsKey)_unit") == "mph" ? .mph : .kmh
        return HudConfigSignal(
            layoutPreset: preset,
            vibrationPattern: .standard,
            alertThresholdMeters: Int32(max(50, d.integer(forKey: "\(configDefaultsKey)_threshold"))),
            speedUnit: speedUnit,
            travelMode: mode,
            mirrorViaNotification: d.bool(forKey: "\(configDefaultsKey)_notif"),
            musicHudEnabled: d.bool(forKey: "\(configDefaultsKey)_music"),
            musicHudTitleStyle: titleStyle,
            yieldWhenMusicPlaying: d.bool(forKey: "\(configDefaultsKey)_yield"),
            voiceTtsEnabled: d.bool(forKey: "\(configDefaultsKey)_tts"),
            silentAudioKeepalive: d.bool(forKey: "\(configDefaultsKey)_silent"),
            highContrastOled: d.bool(forKey: "\(configDefaultsKey)_oled"),
            darkThemeEnabled: d.bool(forKey: "\(configDefaultsKey)_dark"),
            autoWakeOnTurn: d.bool(forKey: "\(configDefaultsKey)_wake"),
            keepAliveIntervalSec: Int32(d.integer(forKey: "\(configDefaultsKey)_keepalive")),
            velaQuickAppEnabled: d.bool(forKey: "\(configDefaultsKey)_vela"),
            velaBandProfile: .band10,
            velaBridgeServerEnabled: d.bool(forKey: "\(configDefaultsKey)_bridge"),
            velaKeepScreenOn: true
        )
    }

    private static func saveConfig(_ c: HudConfigSignal) {
        let d = UserDefaults.standard
        d.set(true, forKey: "\(configDefaultsKey)_saved")
        d.set(c.layoutPreset == .minimal ? "minimal" : (c.layoutPreset == .telemetry ? "telemetry" : "standard"), forKey: "\(configDefaultsKey)_preset")
        d.set(c.travelMode == .drive ? "drive" : (c.travelMode == .walk ? "walk" : "twoWheeler"), forKey: "\(configDefaultsKey)_mode")
        d.set(c.musicHudTitleStyle == .bracket ? "bracket" : (c.musicHudTitleStyle == .arrow ? "arrow" : "clean"), forKey: "\(configDefaultsKey)_titleStyle")
        d.set(c.speedUnit == .mph ? "mph" : "kmh", forKey: "\(configDefaultsKey)_unit")
        d.set(Int(c.alertThresholdMeters), forKey: "\(configDefaultsKey)_threshold")
        d.set(c.mirrorViaNotification, forKey: "\(configDefaultsKey)_notif")
        d.set(c.musicHudEnabled, forKey: "\(configDefaultsKey)_music")
        d.set(c.yieldWhenMusicPlaying, forKey: "\(configDefaultsKey)_yield")
        d.set(c.voiceTtsEnabled, forKey: "\(configDefaultsKey)_tts")
        d.set(c.silentAudioKeepalive, forKey: "\(configDefaultsKey)_silent")
        d.set(c.highContrastOled, forKey: "\(configDefaultsKey)_oled")
        d.set(c.darkThemeEnabled, forKey: "\(configDefaultsKey)_dark")
        d.set(c.autoWakeOnTurn, forKey: "\(configDefaultsKey)_wake")
        d.set(Int(c.keepAliveIntervalSec), forKey: "\(configDefaultsKey)_keepalive")
        d.set(c.velaQuickAppEnabled, forKey: "\(configDefaultsKey)_vela")
        d.set(c.velaBridgeServerEnabled, forKey: "\(configDefaultsKey)_bridge")
    }
}
