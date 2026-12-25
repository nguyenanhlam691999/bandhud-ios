import Foundation
import Network

/// AUTOSAR BSW MCAL (iOS) — Local HTTP/JSON Interconnect Bridge (`:8765`) built on Apple Network.framework.
/// Allows Xiaomi Vela AIoT-IDE simulators or companion relays to poll live HUD JSON over LAN/localhost.
final class VelaBridgeServer {
    static let port: UInt16 = 8765

    private var listener: NWListener?
    private let queue = DispatchQueue(label: "com.personal.bandhud.velabridge")
    private let lock = NSLock()

    private var latestPayloadJson: String = #"{"v":1,"active":false,"op":1,"sym":"↑","dir":"Sẵn sàng","dist":"0 m","street":"BandHUD iOS","eta":"--:--","rem":"0.0 km","spd":"0 km/h","urg":0}"#
    private var txCount: Int = 0

    private(set) var isRunning: Bool = false
    var onLog: ((String, String) -> Void)?

    func updatePayload(_ json: String) {
        lock.lock()
        latestPayloadJson = json
        txCount += 1
        lock.unlock()
    }

    func start() -> Bool {
        if isRunning { return true }
        guard let nwPort = NWEndpoint.Port(rawValue: Self.port) else { return false }
        do {
            let params = NWParameters.tcp
            params.allowLocalEndpointReuse = true
            let srv = try NWListener(using: params, on: nwPort)
            srv.newConnectionHandler = { [weak self] conn in
                self?.handleClient(conn)
            }
            srv.stateUpdateHandler = { [weak self] state in
                switch state {
                case .ready:
                    self?.isRunning = true
                    self?.onLog?("VELA_BRIDGE_ON", "Vela HTTP Bridge đang lắng nghe ở cổng \(Self.port)")
                case .failed(let err):
                    self?.isRunning = false
                    self?.onLog?("VELA_BRIDGE_ERR", "Lỗi mở cổng \(Self.port): \(err.localizedDescription)")
                case .cancelled:
                    self?.isRunning = false
                default:
                    break
                }
            }
            srv.start(queue: queue)
            listener = srv
            isRunning = true
            return true
        } catch {
            onLog?("VELA_BRIDGE_ERR", "Không khởi chạy được Vela Bridge: \(error.localizedDescription)")
            return false
        }
    }

    func stop() {
        listener?.cancel()
        listener = nil
        isRunning = false
        onLog?("VELA_BRIDGE_OFF", "Đã tắt Vela HTTP Bridge")
    }

    private func handleClient(_ connection: NWConnection) {
        connection.start(queue: queue)
        connection.receive(minimumIncompleteLength: 1, maximumLength: 4096) { [weak self] data, _, _, _ in
            guard let self else {
                connection.cancel()
                return
            }
            let reqStr = data.flatMap { String(data: $0, encoding: .utf8) } ?? ""
            self.lock.lock()
            let json = self.latestPayloadJson
            let count = self.txCount
            self.lock.unlock()

            let body: String
            if reqStr.contains("GET /health") {
                body = #"{"status":"ok","platform":"iOS","path":"/bandhud/nav","txPackets":\#(count)}"#
            } else {
                body = json
            }
            let bodyData = Data(body.utf8)
            let header = "HTTP/1.1 200 OK\r\nContent-Type: application/json; charset=utf-8\r\nAccess-Control-Allow-Origin: *\r\nCache-Control: no-store\r\nContent-Length: \(bodyData.count)\r\nConnection: close\r\n\r\n"
            var response = Data(header.utf8)
            response.append(bodyData)

            connection.send(content: response, completion: .contentProcessed { _ in
                connection.cancel()
            })
        }
    }
}
