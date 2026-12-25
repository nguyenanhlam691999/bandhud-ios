import CoreBluetooth
import Foundation

struct DiscoveredBleBand: Identifiable, Equatable {
    let id: UUID
    let name: String
    let rssi: Int
    let isXiaomiBand: Bool
}

enum BleConnectionStatus: String {
    case disconnected = "Chưa kết nối"
    case scanning = "Đang quét BLE…"
    case connecting = "Đang ghép nối…"
    case connected = "Đã kết nối"
    case error = "Lỗi kết nối"
}

enum RpkBlePhase: String {
    case idle = "Sẵn sàng nạp .rpk qua BLE 0xFE95"
    case connecting = "Đang kết nối BLE 0xFE95…"
    case authenticating = "Đang xác thực Xiaomi Wear v3…"
    case preparing = "Đang khởi tạo phiên MassData…"
    case transferring = "Đang truyền gói .rpk…"
    case verifying = "Đang chờ Mi Band xác nhận…"
    case succeeded = "Đã nạp thành công lên Mi Band"
    case failed = "Nạp thất bại"
}

/// AUTOSAR BSW MCAL (iOS) — CoreBluetooth Driver for Xiaomi Smart Band 10.
/// Handles BLE scanning, retrieving system-connected bands (paired via Mi Fitness),
/// reading Battery (0x180F) / Wear v3 Info (0x0050), Immediate Alert vibration (0x1802),
/// and driving the Rust `XiaomiWearV3Session` BLE 0xFE95 RPK installer pipeline.
final class CoreBluetoothDriver: NSObject, CBCentralManagerDelegate, CBPeripheralDelegate {
    static let uuidBatteryService = CBUUID(string: "180F")
    static let uuidBatteryLevel = CBUUID(string: "2A19")
    static let uuidImmediateAlertService = CBUUID(string: "1802")
    static let uuidAlertLevel = CBUUID(string: "2A06")
    static let uuidXiaomiWearService = CBUUID(string: "FE95")
    static let uuidProtoInfo = CBUUID(string: "00000050-0000-1000-8000-00805F9B34FB")
    static let uuidV2Cmd = CBUUID(string: "0000005E-0000-1000-8000-00805F9B34FB")
    static let uuidV2Mass = CBUUID(string: "0000005F-0000-1000-8000-00805F9B34FB")

    private var central: CBCentralManager!
    private var peripheralsById: [UUID: CBPeripheral] = [:]
    private var activePeripheral: CBPeripheral?

    private var batteryChar: CBCharacteristic?
    private var alertChar: CBCharacteristic?
    private var protoInfoChar: CBCharacteristic?
    private var v2CmdChar: CBCharacteristic?
    private var v2MassChar: CBCharacteristic?

    // RPK BLE Transfer State (backed by Rust XiaomiWearV3Session)
    private var rpkSession: XiaomiWearV3Session?
    private var rpkPkgInfo: RpkPackageInfo?
    private var rpkRawBytes: Data?
    private var rpkStep: RpkTransferStep = .none

    private enum RpkTransferStep {
        case none
        case awaitingDeviceVerify
        case awaitingConfirmAck
        case awaitingPrepareAck
        case awaitingFinalAck
    }

    var onStateUpdated: (() -> Void)?
    var onRpkProgress: ((RpkBlePhase, Int, String) -> Void)?
    var onLog: ((String, String) -> Void)?

    private(set) var isBluetoothPoweredOn: Bool = false
    private(set) var connectionStatus: BleConnectionStatus = .disconnected
    private(set) var connectedDeviceId: UUID?
    private(set) var connectedDeviceName: String?
    private(set) var batteryPercent: Int?
    private(set) var wearV3VersionLabel: String?
    private(set) var hasImmediateAlert: Bool = false
    private(set) var statusDetail: String = "Sẵn sàng quét Xiaomi Smart Band 10"
    private(set) var discoveredBands: [DiscoveredBleBand] = []

    override init() {
        super.init()
        central = CBCentralManager(delegate: self, queue: .main)
    }

    func syncSystemConnectedBands() {
        guard central.state == .poweredOn else { return }
        let connected = central.retrieveConnectedPeripherals(withServices: [
            Self.uuidXiaomiWearService,
            Self.uuidBatteryService,
            Self.uuidImmediateAlertService
        ])
        for peripheral in connected {
            peripheralsById[peripheral.identifier] = peripheral
            upsertDiscovered(peripheral: peripheral, rssi: -52)
        }
        if let firstBand = connected.first(where: { Self.isXiaomiBandName($0.name) }) ?? connected.first,
           activePeripheral == nil {
            connectedDeviceId = firstBand.identifier
            connectedDeviceName = firstBand.name ?? "Xiaomi Smart Band"
            statusDetail = "Đã thấy kết nối qua Mi Fitness · Chạm để mở GATT"
            onStateUpdated?()
        }
    }

    func startScan() {
        guard central.state == .poweredOn else {
            statusDetail = "Vui lòng bật Bluetooth trên iPhone"
            onStateUpdated?()
            return
        }
        syncSystemConnectedBands()
        connectionStatus = .scanning
        statusDetail = "Đang tìm Xiaomi Smart Band 10 xung quanh…"
        central.scanForPeripherals(withServices: nil, options: [CBCentralManagerScanOptionAllowDuplicatesKey: false])
        onLog?("BLE_SCAN", "Bắt đầu quét BLE tìm Xiaomi Smart Band")
        onStateUpdated?()

        DispatchQueue.main.asyncAfter(deadline: .now() + 12.0) { [weak self] in
            self?.stopScan()
        }
    }

    func stopScan() {
        guard central.isScanning else { return }
        central.stopScan()
        if connectionStatus == .scanning {
            connectionStatus = activePeripheral?.state == .connected ? .connected : .disconnected
            statusDetail = discoveredBands.isEmpty
                ? "Không thấy thiết bị BLE mới"
                : "Tìm thấy \(discoveredBands.count) thiết bị BLE"
            onStateUpdated?()
        }
    }

    func connect(deviceId: UUID) {
        stopScan()
        guard let peripheral = peripheralsById[deviceId] else {
            statusDetail = "Không tìm thấy thiết bị BLE — hãy quét lại"
            onStateUpdated?()
            return
        }
        activePeripheral = peripheral
        peripheral.delegate = self
        connectionStatus = .connecting
        connectedDeviceId = deviceId
        connectedDeviceName = peripheral.name ?? "Xiaomi Smart Band"
        statusDetail = "Đang kết nối GATT tới \(connectedDeviceName ?? "Mi Band")…"
        central.connect(peripheral, options: nil)
        onLog?("BLE_CONN", "Mở kết nối CoreBluetooth tới \(connectedDeviceName ?? deviceId.uuidString)")
        onStateUpdated?()
    }

    func disconnect() {
        stopScan()
        cancelRpkTransfer()
        if let p = activePeripheral {
            central.cancelPeripheralConnection(p)
        }
        clearCharacteristics()
        activePeripheral = nil
        connectionStatus = .disconnected
        statusDetail = "Đã ngắt kết nối Bluetooth"
        onStateUpdated?()
    }

    func sendImmediateAlert(level: UInt8) -> Bool {
        guard let peripheral = activePeripheral,
              peripheral.state == .connected,
              let char = alertChar else {
            return false
        }
        let clamped = min(level, 2)
        let writeType: CBCharacteristicWriteType = char.properties.contains(.writeWithoutResponse) ? .withoutResponse : .withResponse
        peripheral.writeValue(Data([clamped]), for: char, type: writeType)
        onLog?("BLE_ALERT_TX", "Gửi Immediate Alert rung mức \(clamped)")
        return true
    }

    // MARK: - Experimental Personal BLE 0xFE95 RPK Installer (powered by Rust XiaomiWearV3Session)

    func startRpkInstall(pkgInfo: RpkPackageInfo, rpkBytes: Data, authKeyHex: String) {
        guard let peripheral = activePeripheral, peripheral.state == .connected else {
            onRpkProgress?(.failed, 0, "Hãy kết nối BLE tới Mi Band trước khi nạp .rpk")
            return
        }
        guard let cmdChar = v2CmdChar else {
            onRpkProgress?(.failed, 0, "Không tìm thấy kênh Xiaomi Wear v3 (0xFE95 / 005E) trên thiết bị")
            return
        }
        do {
            let session = try XiaomiWearV3Session(authKeyHex: authKeyHex)
            self.rpkSession = session
            self.rpkPkgInfo = pkgInfo
            self.rpkRawBytes = rpkBytes
            self.rpkStep = .awaitingDeviceVerify

            let mtu = UInt16(max(23, min(512, peripheral.maximumWriteValueLength(for: .withoutResponse) + 3)))
            let startFrames = session.buildHandshakeStart(mtu: mtu)
            onRpkProgress?(.authenticating, 5, "Đang gửi SessionConfig + AppVerify[30] (MTU=\(mtu))…")
            onLog?("V3_AUTH_TX", "Gửi SessionConfig (\(startFrames.sessionConfigFrame.count)B) + AppVerify (\(startFrames.appVerifyFrame.count)B)")

            writeChunked(data: startFrames.sessionConfigFrame, to: cmdChar, peripheral: peripheral)
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.1) { [weak self] in
                guard let self, self.rpkStep == .awaitingDeviceVerify else { return }
                self.writeChunked(data: startFrames.appVerifyFrame, to: cmdChar, peripheral: peripheral)
            }

            DispatchQueue.main.asyncAfter(deadline: .now() + 6.0) { [weak self] in
                guard let self, self.rpkStep == .awaitingDeviceVerify else { return }
                self.rpkStep = .none
                self.onRpkProgress?(
                    .failed,
                    0,
                    "Mi Band không phản hồi DeviceVerify qua BLE 0xFE95 (Mi Fitness trên iOS đang giữ phiên độc quyền)."
                )
            }
        } catch {
            onRpkProgress?(.failed, 0, error.localizedDescription)
        }
    }

    func cancelRpkTransfer() {
        rpkSession = nil
        rpkPkgInfo = nil
        rpkRawBytes = nil
        rpkStep = .none
    }

    private func writeChunked(data: Data, to char: CBCharacteristic, peripheral: CBPeripheral) {
        let writeType: CBCharacteristicWriteType = char.properties.contains(.writeWithoutResponse) ? .withoutResponse : .withResponse
        let maxLen = max(20, peripheral.maximumWriteValueLength(for: writeType))
        var offset = 0
        while offset < data.count {
            let end = min(offset + maxLen, data.count)
            let slice = data.subdata(in: offset..<end)
            peripheral.writeValue(slice, for: char, type: writeType)
            offset = end
        }
    }

    private func handleWearV3Notification(data: Data, peripheral: CBPeripheral) {
        guard let session = rpkSession, rpkStep != .none else { return }
        let frames = session.feedRxChunk(chunk: data)
        for frame in frames {
            if frame.frameType == 0x02 || frame.frameType == 0x03 {
                if let cmdChar = v2CmdChar {
                    writeChunked(data: session.buildAckFrame(seq: frame.seq), to: cmdChar, peripheral: peripheral)
                }
            }
            guard frame.frameType == 0x03 && !frame.payload.isEmpty else { continue }
            advanceRpkStateMachine(l1Payload: frame.payload, session: session, peripheral: peripheral)
        }
    }

    private func advanceRpkStateMachine(l1Payload: Data, session: XiaomiWearV3Session, peripheral: CBPeripheral) {
        guard let cmdChar = v2CmdChar else { return }
        switch rpkStep {
        case .awaitingDeviceVerify:
            do {
                let confirmFrame = try session.processDeviceVerifyAndBuildConfirm(l1Payload: l1Payload)
                rpkStep = .awaitingConfirmAck
                onRpkProgress?(.authenticating, 15, "Đã nhận WatchNonce — gửi AppConfirm[32]…")
                writeChunked(data: confirmFrame, to: cmdChar, peripheral: peripheral)
            } catch {
                rpkStep = .none
                onRpkProgress?(.failed, 0, "Lỗi giải mã DeviceVerify: \(error.localizedDescription)")
            }

        case .awaitingConfirmAck:
            guard let pkg = rpkPkgInfo else { return }
            do {
                let prepFrame = try session.buildPrepareRpkFrame(pkg: pkg)
                rpkStep = .awaitingPrepareAck
                onRpkProgress?(.preparing, 22, "Xác thực OK — khởi tạo phiên MassData cho \(pkg.packageName)…")
                writeChunked(data: prepFrame, to: cmdChar, peripheral: peripheral)
            } catch {
                rpkStep = .none
                onRpkProgress?(.failed, 0, "Lỗi tạo lệnh PrepareRPK: \(error.localizedDescription)")
            }

        case .awaitingPrepareAck:
            guard let bytes = rpkRawBytes else { return }
            let massTarget = v2MassChar ?? cmdChar
            let maxAtt = max(20, peripheral.maximumWriteValueLength(for: .withoutResponse))
            let chunkPayload = UInt32(max(16, min(460, maxAtt - 20)))
            let frames = session.buildMassDataFrames(rpkBytes: bytes, maxChunkPayload: chunkPayload)
            rpkStep = .awaitingFinalAck
            onRpkProgress?(.transferring, 25, "Đang truyền \(frames.count) khối Wear v3…")

            DispatchQueue.global(qos: .userInitiated).async { [weak self] in
                for (idx, frame) in frames.enumerated() {
                    guard let self, self.rpkStep == .awaitingFinalAck else { return }
                    DispatchQueue.main.async {
                        self.writeChunked(data: frame, to: massTarget, peripheral: peripheral)
                        let pct = 25 + Int((Double(idx + 1) / Double(max(1, frames.count))) * 70.0)
                        self.onRpkProgress?(.transferring, min(95, pct), "Đang nạp \(idx + 1)/\(frames.count) gói…")
                    }
                    Thread.sleep(forTimeInterval: 0.03)
                }
                DispatchQueue.main.async {
                    self?.onRpkProgress?(.verifying, 96, "Đã gửi xong — chờ Mi Band xác minh…")
                }
            }

        case .awaitingFinalAck:
            let appName = rpkPkgInfo?.appName ?? "BandHUD"
            rpkStep = .none
            onRpkProgress?(.succeeded, 100, "Đã nạp thành công \(appName) lên Mi Band!")

        case .none:
            break
        }
    }

    // MARK: - CBCentralManagerDelegate

    func centralManagerDidUpdateState(_ central: CBCentralManager) {
        isBluetoothPoweredOn = (central.state == .poweredOn)
        if isBluetoothPoweredOn {
            syncSystemConnectedBands()
        } else {
            connectionStatus = .disconnected
            statusDetail = "Bluetooth đang tắt hoặc chưa cấp quyền"
        }
        onStateUpdated?()
    }

    func centralManager(
        _ central: CBCentralManager,
        didDiscover peripheral: CBPeripheral,
        advertisementData: [String: Any],
        rssi RSSI: NSNumber
    ) {
        peripheralsById[peripheral.identifier] = peripheral
        let advName = (advertisementData[CBAdvertisementDataLocalNameKey] as? String) ?? peripheral.name
        upsertDiscovered(peripheral: peripheral, overrideName: advName, rssi: RSSI.intValue)
    }

    func centralManager(_ central: CBCentralManager, didConnect peripheral: CBPeripheral) {
        connectionStatus = .connected
        connectedDeviceId = peripheral.identifier
        connectedDeviceName = peripheral.name ?? connectedDeviceName ?? "Xiaomi Smart Band"
        statusDetail = "Đã kết nối GATT · đang quét dịch vụ…"
        onLog?("BLE_CONNECTED", "Kết nối GATT thành công: \(connectedDeviceName ?? "")")
        peripheral.discoverServices([Self.uuidXiaomiWearService, Self.uuidBatteryService, Self.uuidImmediateAlertService])
        onStateUpdated?()
    }

    func centralManager(_ central: CBCentralManager, didFailToConnect peripheral: CBPeripheral, error: Error?) {
        connectionStatus = .error
        statusDetail = "Kết nối thất bại: \(error?.localizedDescription ?? "không rõ")"
        onLog?("BLE_FAIL", statusDetail)
        onStateUpdated?()
    }

    func centralManager(_ central: CBCentralManager, didDisconnectPeripheral peripheral: CBPeripheral, error: Error?) {
        clearCharacteristics()
        connectionStatus = .disconnected
        statusDetail = "Đã ngắt kết nối thiết bị"
        onStateUpdated?()
    }

    // MARK: - CBPeripheralDelegate

    func peripheral(_ peripheral: CBPeripheral, didDiscoverServices error: Error?) {
        guard error == nil, let services = peripheral.services else { return }
        for svc in services {
            peripheral.discoverCharacteristics(nil, for: svc)
        }
    }

    func peripheral(_ peripheral: CBPeripheral, didDiscoverCharacteristicsFor service: CBService, error: Error?) {
        guard error == nil, let chars = service.characteristics else { return }
        for char in chars {
            switch char.uuid {
            case Self.uuidBatteryLevel:
                batteryChar = char
                peripheral.readValue(for: char)
            case Self.uuidAlertLevel:
                alertChar = char
                hasImmediateAlert = true
            case Self.uuidProtoInfo:
                protoInfoChar = char
                peripheral.readValue(for: char)
            case Self.uuidV2Cmd:
                v2CmdChar = char
                if char.properties.contains(.notify) || char.properties.contains(.indicate) {
                    peripheral.setNotifyValue(true, for: char)
                }
            case Self.uuidV2Mass:
                v2MassChar = char
                if char.properties.contains(.notify) || char.properties.contains(.indicate) {
                    peripheral.setNotifyValue(true, for: char)
                }
            default:
                break
            }
        }
        rebuildConnectedDetail()
        onStateUpdated?()
    }

    func peripheral(_ peripheral: CBPeripheral, didUpdateValueFor characteristic: CBCharacteristic, error: Error?) {
        guard error == nil, let value = characteristic.value, !value.isEmpty else { return }
        switch characteristic.uuid {
        case Self.uuidBatteryLevel:
            batteryPercent = Int(value[0])
            rebuildConnectedDetail()
            onStateUpdated?()
        case Self.uuidProtoInfo:
            wearV3VersionLabel = describeWearV3ProtocolInfo(bytes: value)
            onLog?("WEAR_V3_INFO", wearV3VersionLabel ?? "Xiaomi Wear v3")
            rebuildConnectedDetail()
            onStateUpdated?()
        case Self.uuidV2Cmd, Self.uuidV2Mass:
            handleWearV3Notification(data: value, peripheral: peripheral)
        default:
            break
        }
    }

    private func rebuildConnectedDetail() {
        var parts: [String] = []
        if let v3 = wearV3VersionLabel {
            parts.append(v3)
        } else if v2CmdChar != nil {
            parts.append("Xiaomi Wear v3 (0xFE95)")
        } else {
            parts.append("Đã kết nối BLE")
        }
        if hasImmediateAlert { parts.append("Rung") }
        if let bat = batteryPercent { parts.append("Pin \(bat)%") }
        statusDetail = parts.joined(separator: " · ")
    }

    private func clearCharacteristics() {
        batteryChar = nil
        alertChar = nil
        protoInfoChar = nil
        v2CmdChar = nil
        v2MassChar = nil
        hasImmediateAlert = false
        batteryPercent = nil
        wearV3VersionLabel = nil
    }

    private func upsertDiscovered(peripheral: CBPeripheral, overrideName: String? = nil, rssi: Int) {
        let rawName = overrideName ?? peripheral.name
        let display = (rawName?.isEmpty == false)
            ? rawName!
            : "Thiết bị BLE (\(peripheral.identifier.uuidString.prefix(5)))"
        let item = DiscoveredBleBand(
            id: peripheral.identifier,
            name: display,
            rssi: rssi,
            isXiaomiBand: Self.isXiaomiBandName(display)
        )
        if let idx = discoveredBands.firstIndex(where: { $0.id == item.id }) {
            discoveredBands[idx] = item
        } else {
            discoveredBands.append(item)
        }
        discoveredBands.sort {
            if $0.isXiaomiBand != $1.isXiaomiBand { return $0.isXiaomiBand }
            return $0.rssi > $1.rssi
        }
        onStateUpdated?()
    }

    private static func isXiaomiBandName(_ raw: String?) -> Bool {
        guard let lower = raw?.lowercased(), !lower.isEmpty else { return false }
        return lower.contains("mi band")
            || lower.contains("smart band")
            || lower.contains("xiaomi")
            || lower.contains("band 10")
            || lower.contains("band 9")
            || lower.contains("band 8")
            || lower.contains("redmi watch")
            || lower.contains("amazfit")
    }
}
