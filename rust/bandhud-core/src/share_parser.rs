use crate::rte::RouteTarget;
use regex::Regex;
use std::sync::OnceLock;

fn lat_lon_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(-?\d{1,2}\.\d{4,})\s*,\s*(-?\d{1,3}\.\d{4,})").unwrap())
}

fn at_coord_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"@(-?\d{1,2}\.\d{4,}),(-?\d{1,3}\.\d{4,})").unwrap())
}

fn bang_coord_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"!3d(-?\d{1,2}\.\d{4,})!4d(-?\d{1,3}\.\d{4,})").unwrap())
}

fn url_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"https?://\S+").unwrap())
}

fn place_name_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"/maps/place/([^/@?]+)").unwrap())
}

/// AUTOSAR ASW — Parses Google Maps share text, `maps.app.goo.gl` URLs, expanded Maps URLs,
/// `geo:` URIs, raw coordinates, or manual Vietnamese addresses into a structured `RouteTarget`.
pub fn parse_share_payload(raw_text: &str) -> RouteTarget {
    let cleaned = raw_text.trim();
    let url_match = url_regex()
        .find(cleaned)
        .map(|m| m.as_str().trim_end_matches(&[')', ',', '.'][..]).to_string())
        .unwrap_or_default();

    let mut lat: Option<f64> = None;
    let mut lon: Option<f64> = None;
    let mut title = String::new();

    // 1. Prefer exact !3d...!4d... destination coordinates inside expanded Google Maps URLs
    if let Some(caps) = bang_coord_regex().captures(cleaned) {
        lat = caps.get(1).and_then(|m| m.as_str().parse::<f64>().ok());
        lon = caps.get(2).and_then(|m| m.as_str().parse::<f64>().ok());
    }
    // 2. Next check @lat,lon in URL
    if lat.is_none() {
        if let Some(caps) = at_coord_regex().captures(cleaned) {
            lat = caps.get(1).and_then(|m| m.as_str().parse::<f64>().ok());
            lon = caps.get(2).and_then(|m| m.as_str().parse::<f64>().ok());
        }
    }
    // 3. Fallback to any generic lat,lon pair in text / geo: URI
    if lat.is_none() {
        if let Some(caps) = lat_lon_regex().captures(cleaned) {
            let parsed_lat = caps.get(1).and_then(|m| m.as_str().parse::<f64>().ok());
            let parsed_lon = caps.get(2).and_then(|m| m.as_str().parse::<f64>().ok());
            if let (Some(a), Some(b)) = (parsed_lat, parsed_lon) {
                if (-90.0..=90.0).contains(&a) && (-180.0..=180.0).contains(&b) {
                    lat = Some(a);
                    lon = Some(b);
                }
            }
        }
    }

    // Extract place name from /maps/place/<encoded-name>/
    if let Some(caps) = place_name_regex().captures(cleaned) {
        if let Some(m) = caps.get(1) {
            let decoded = percent_decode(m.as_str().replace('+', " ").as_str());
            if !decoded.trim().is_empty() {
                title = decoded.trim().chars().take(64).collect();
            }
        }
    }

    // Handle geo: URI label e.g. geo:21.0285,105.8542?q=21.0285,105.8542(Hoan+Kiem)
    if title.is_empty() && cleaned.to_lowercase().starts_with("geo:") {
        if let (Some(start), Some(end)) = (cleaned.find('('), cleaned.rfind(')')) {
            if start < end {
                let inner = &cleaned[start + 1..end];
                title = percent_decode(inner.replace('+', " ").as_str())
                    .trim()
                    .chars()
                    .take(64)
                    .collect();
            }
        }
    }

    // Extract first non-URL line as title
    if title.is_empty() {
        let without_url = if !url_match.is_empty() {
            cleaned.replace(&url_match, "")
        } else {
            cleaned.to_string()
        };
        if let Some(first_line) = without_url
            .lines()
            .map(str::trim)
            .find(|l| !l.is_empty() && !l.to_lowercase().starts_with("dropped pin"))
        {
            title = first_line
                .trim_start_matches("https://")
                .trim_start_matches("http://")
                .chars()
                .take(56)
                .collect();
        }
    }

    if title.is_empty() {
        title = match (lat, lon) {
            (Some(a), Some(b)) => format!("Tọa độ {:.4}, {:.4}", a, b),
            _ => "Điểm đến Google Maps".to_string(),
        };
    }

    let non_url_lines: Vec<&str> = cleaned
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with("http://") && !l.starts_with("https://"))
        .collect();

    let address = if non_url_lines.len() > 1 {
        non_url_lines[1..].join(", ")
    } else if let (Some(a), Some(b)) = (lat, lon) {
        format!("{:.5}, {:.5}", a, b)
    } else {
        title.clone()
    };

    let is_short_maps_url = url_match.contains("maps.app.goo.gl") || url_match.contains("goo.gl/maps");
    let needs_url_expansion = lat.is_none() && is_short_maps_url;

    let id = format!(
        "dst_{:08x}",
        crc32fast::hash(format!("{}|{}|{:?}|{:?}", title, address, lat, lon).as_bytes())
    );

    RouteTarget {
        id,
        title,
        address,
        latitude: lat,
        longitude: lon,
        source_url: if !url_match.is_empty() {
            url_match
        } else if cleaned.to_lowercase().starts_with("geo:") {
            cleaned.to_string()
        } else {
            String::new()
        },
        needs_url_expansion,
    }
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                out.push((hi << 4) | lo);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}
