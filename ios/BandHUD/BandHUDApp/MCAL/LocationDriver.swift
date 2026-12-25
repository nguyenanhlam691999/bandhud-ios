import CoreLocation
import Foundation

/// AUTOSAR BSW MCAL (iOS) — Background-capable CoreLocation GPS Driver.
final class LocationDriver: NSObject, CLLocationManagerDelegate {
    private let manager = CLLocationManager()

    var onGpsSample: ((CLLocation) -> Void)?
    var onAuthorizationChanged: ((CLAuthorizationStatus) -> Void)?
    var onLog: ((String, String) -> Void)?

    private(set) var latestLocation: CLLocation?
    private(set) var isUpdating: Bool = false

    var authorizationStatus: CLAuthorizationStatus {
        manager.authorizationStatus
    }

    var hasLocationPermission: Bool {
        let status = manager.authorizationStatus
        return status == .authorizedAlways || status == .authorizedWhenInUse
    }

    override init() {
        super.init()
        manager.delegate = self
        manager.desiredAccuracy = kCLLocationAccuracyBestForNavigation
        manager.activityType = .automotiveNavigation
        manager.distanceFilter = 2.0
        manager.pausesLocationUpdatesAutomatically = false
    }

    func requestPermissions() {
        switch manager.authorizationStatus {
        case .notDetermined:
            manager.requestWhenInUseAuthorization()
        case .authorizedWhenInUse:
            manager.requestAlwaysAuthorization()
        default:
            break
        }
    }

    func startNavigationUpdates() {
        guard hasLocationPermission else {
            requestPermissions()
            onLog?("GPS_PERM", "Đang yêu cầu quyền Vị trí (Always) để bám tuyến nền")
            return
        }
        manager.allowsBackgroundLocationUpdates = true
        manager.showsBackgroundLocationIndicator = true
        manager.startUpdatingLocation()
        manager.startUpdatingHeading()
        isUpdating = true
        onLog?("GPS_START", "Đã bật CoreLocation GPS nền (BestForNavigation)")
    }

    func stopUpdates() {
        manager.stopUpdatingLocation()
        manager.stopUpdatingHeading()
        manager.allowsBackgroundLocationUpdates = false
        isUpdating = false
    }

    func requestSingleFix() {
        guard hasLocationPermission else {
            requestPermissions()
            return
        }
        manager.requestLocation()
    }

    // MARK: - CLLocationManagerDelegate

    func locationManagerDidChangeAuthorization(_ manager: CLLocationManager) {
        onAuthorizationChanged?(manager.authorizationStatus)
    }

    func locationManager(_ manager: CLLocationManager, didUpdateLocations locations: [CLLocation]) {
        guard let latest = locations.last, latest.horizontalAccuracy >= 0 else { return }
        latestLocation = latest
        onGpsSample?(latest)
    }

    func locationManager(_ manager: CLLocationManager, didFailWithError error: Error) {
        onLog?("GPS_ERR", "CoreLocation lỗi: \(error.localizedDescription)")
    }
}
