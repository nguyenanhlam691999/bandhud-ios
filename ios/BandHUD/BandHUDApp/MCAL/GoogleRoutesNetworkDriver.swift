import Foundation

/// AUTOSAR BSW MCAL (iOS) — Native URLSession HTTP client for Google Routes API v2
/// and Google Maps short-link (`maps.app.goo.gl`) expansion.
enum GoogleRoutesNetworkDriver {
    enum NetworkError: LocalizedError {
        case missingApiKey
        case httpFailure(status: Int, body: String)
        case invalidUrl

        var errorDescription: String? {
            switch self {
            case .missingApiKey:
                return "Chưa nhập Google Routes API Key trong mục Cấu hình"
            case .httpFailure(let status, let body):
                return "Google Routes API lỗi HTTP \(status): \(body.prefix(160))"
            case .invalidUrl:
                return "URL yêu cầu không hợp lệ"
            }
        }
    }

    static func computeRoutes(
        urlString: String,
        fieldMask: String,
        bodyJson: String,
        apiKey: String
    ) async throws -> String {
        let cleanKey = apiKey.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !cleanKey.isEmpty else { throw NetworkError.missingApiKey }
        guard let url = URL(string: urlString) else { throw NetworkError.invalidUrl }

        var req = URLRequest(url: url)
        req.httpMethod = "POST"
        req.timeoutInterval = 15
        req.setValue("application/json; charset=utf-8", forHTTPHeaderField: "Content-Type")
        req.setValue(cleanKey, forHTTPHeaderField: "X-Goog-Api-Key")
        req.setValue(fieldMask, forHTTPHeaderField: "X-Goog-FieldMask")
        req.httpBody = Data(bodyJson.utf8)

        let (data, response) = try await URLSession.shared.data(for: req)
        let text = String(data: data, encoding: .utf8) ?? ""
        if let http = response as? HTTPURLResponse, !(200...299).contains(http.statusCode) {
            throw NetworkError.httpFailure(status: http.statusCode, body: text)
        }
        return text
    }

    /// Follows HTTP redirects for `maps.app.goo.gl/...` shared links from Google Maps iOS
    /// so Rust's `parse_destination` can extract exact `!3d...!4d...` or `@lat,lon` coordinates.
    static func expandShortMapsUrl(_ shortUrl: String) async -> String? {
        guard let url = URL(string: shortUrl) else { return nil }
        var req = URLRequest(url: url)
        req.httpMethod = "GET"
        req.timeoutInterval = 8
        req.setValue("Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X)", forHTTPHeaderField: "User-Agent")
        do {
            let (_, response) = try await URLSession.shared.data(for: req)
            return response.url?.absoluteString
        } catch {
            return nil
        }
    }
}
