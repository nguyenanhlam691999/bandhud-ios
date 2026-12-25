import Foundation
import UserNotifications

/// AUTOSAR BSW MCAL (iOS) — Local Notification Driver (ANCS -> Xiaomi Smart Band 10).
/// Posts fresh `.timeSensitive` local notifications so iOS ANCS mirrors turn alerts directly
/// to Xiaomi Smart Band 10 via Mi Fitness.
final class NotificationDriver: NSObject, UNUserNotificationCenterDelegate {
    private let center = UNUserNotificationCenter.current()
    private var alertSeq: Int = 0
    private var lastAlertId: String?

    var isAuthorized: Bool = false
    var onLog: ((String, String) -> Void)?

    override init() {
        super.init()
        center.delegate = self
        refreshAuthorizationStatus()
    }

    func refreshAuthorizationStatus(completion: ((Bool) -> Void)? = nil) {
        center.getNotificationSettings { [weak self] settings in
            let ok = settings.authorizationStatus == .authorized ||
                settings.authorizationStatus == .provisional
            DispatchQueue.main.async {
                self?.isAuthorized = ok
                completion?(ok)
            }
        }
    }

    func requestPermission(completion: ((Bool) -> Void)? = nil) {
        center.requestAuthorization(options: [.alert, .sound, .badge]) { [weak self] granted, err in
            if let err = err {
                self?.onLog?("NOTIF_ERR", "Lỗi xin quyền thông báo: \(err.localizedDescription)")
            }
            DispatchQueue.main.async {
                self?.isAuthorized = granted
                completion?(granted)
            }
        }
    }

    func postTurnNotification(title: String, body: String, silentKeepAlive: Bool) {
        guard isAuthorized else { return }
        alertSeq = (alertSeq + 1) % 60
        let newId = "bandhud_turn_\(alertSeq)"

        // Remove previous delivered alert so Notification Center & Mi Band stay uncluttered
        if let prev = lastAlertId, prev != newId {
            center.removeDeliveredNotifications(withIdentifiers: [prev])
            center.removePendingNotificationRequests(withIdentifiers: [prev])
        }
        lastAlertId = newId

        let content = UNMutableNotificationContent()
        content.title = title
        content.body = body
        content.sound = silentKeepAlive ? nil : .default
        if #available(iOS 15.0, *) {
            content.interruptionLevel = silentKeepAlive ? .passive : .timeSensitive
        }

        let request = UNNotificationRequest(identifier: newId, content: content, trigger: nil)
        center.add(request) { [weak self] err in
            if let err = err {
                self?.onLog?("ANCS_ERR", "Không gửi được thông báo ANCS: \(err.localizedDescription)")
            }
        }
    }

    func clearAllHudNotifications() {
        center.removeAllDeliveredNotifications()
        center.removeAllPendingNotificationRequests()
        lastAlertId = nil
    }

    // Show banners even while BandHUD is in the foreground so ANCS still mirrors immediately
    func userNotificationCenter(
        _ center: UNUserNotificationCenter,
        willPresent notification: UNNotification,
        withCompletionHandler completionHandler: @escaping (UNNotificationPresentationOptions) -> Void
    ) {
        completionHandler([.banner, .list])
    }
}
