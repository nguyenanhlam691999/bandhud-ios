import SwiftUI
import UIKit
import UniformTypeIdentifiers

/// iOS Share Extension — Receives shared Google Maps places/URLs (`maps.app.goo.gl`)
/// and hands them off to the main BandHUD app via `bandhud://share?q=...` (works even with free Apple ID signing).
final class ShareViewController: UIViewController {
    override func viewDidAppear(_ animated: Bool) {
        super.viewDidAppear(animated)
        extractSharedPayload { [weak self] payload in
            DispatchQueue.main.async {
                if let payload, !payload.isEmpty {
                    self?.openMainApp(with: payload)
                }
                self?.extensionContext?.completeRequest(returningItems: nil, completionHandler: nil)
            }
        }
    }

    private func extractSharedPayload(completion: @escaping (String?) -> Void) {
        guard let items = extensionContext?.inputItems as? [NSExtensionItem] else {
            completion(nil)
            return
        }
        var collected: [String] = []
        let group = DispatchGroup()

        for item in items {
            if let text = item.attributedContentText?.string, !text.isEmpty {
                collected.append(text)
            }
            for provider in item.attachments ?? [] {
                if provider.hasItemConformingToTypeIdentifier(UTType.url.identifier) {
                    group.enter()
                    provider.loadItem(forTypeIdentifier: UTType.url.identifier, options: nil) { data, _ in
                        if let url = data as? URL {
                            collected.append(url.absoluteString)
                        }
                        group.leave()
                    }
                } else if provider.hasItemConformingToTypeIdentifier(UTType.plainText.identifier) {
                    group.enter()
                    provider.loadItem(forTypeIdentifier: UTType.plainText.identifier, options: nil) { data, _ in
                        if let text = data as? String {
                            collected.append(text)
                        }
                        group.leave()
                    }
                }
            }
        }

        group.notify(queue: .main) {
            let merged = collected
                .map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }
                .filter { !$0.isEmpty }
                .joined(separator: "\n")
            completion(merged.isEmpty ? nil : merged)
        }
    }

    private func openMainApp(with payload: String) {
        var comps = URLComponents()
        comps.scheme = "bandhud"
        comps.host = "share"
        comps.queryItems = [URLQueryItem(name: "q", value: payload)]
        guard let targetUrl = comps.url else { return }

        var responder: UIResponder? = self
        let openSelector = sel_registerName("openURL:")
        while let current = responder {
            if current.responds(to: openSelector) {
                _ = current.perform(openSelector, with: targetUrl)
                return
            }
            responder = current.next
        }
        extensionContext?.open(targetUrl, completionHandler: nil)
    }
}
