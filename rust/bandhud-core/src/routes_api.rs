use crate::rte::{ComputedRoute, LatLng, ManeuverType, RouteStep, RouteTarget, RoutesHttpRequest, TravelMode};
use serde::Deserialize;
use serde_json::json;

pub const GOOGLE_ROUTES_V2_ENDPOINT: &str = "https://routes.googleapis.com/directions/v2:computeRoutes";
pub const GOOGLE_ROUTES_FIELD_MASK: &str = "routes.description,routes.distanceMeters,routes.duration,routes.polyline.encodedPolyline,routes.legs.distanceMeters,routes.legs.duration,routes.legs.steps.distanceMeters,routes.legs.steps.staticDuration,routes.legs.steps.polyline.encodedPolyline,routes.legs.steps.startLocation,routes.legs.steps.endLocation,routes.legs.steps.navigationInstruction";

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum BandHudError {
    #[error("Yêu cầu Google Routes API không hợp lệ: {message}")]
    InvalidRequest { message: String },
    #[error("Lỗi phản hồi Google Routes API: {message}")]
    RoutesParseError { message: String },
    #[error("Gói .rpk không hợp lệ: {message}")]
    InvalidRpk { message: String },
    #[error("Auth Key không hợp lệ (cần đúng 32 ký tự hex)")]
    InvalidAuthKey,
    #[error("Lỗi giao thức Xiaomi Wear v3: {message}")]
    ProtocolError { message: String },
}

/// Builds a Google Routes API v2 (`directions/v2:computeRoutes`) request payload.
/// Swift's native `URLSession` executes the HTTPS POST with `X-Goog-Api-Key` and `X-Goog-FieldMask`.
pub fn build_google_routes_request(
    origin: LatLng,
    target: &RouteTarget,
    travel_mode: TravelMode,
    language_code: &str,
) -> Result<RoutesHttpRequest, BandHudError> {
    let destination = if let (Some(lat), Some(lon)) = (target.latitude, target.longitude) {
        json!({
            "location": {
                "latLng": {
                    "latitude": lat,
                    "longitude": lon
                }
            }
        })
    } else {
        let query = if !target.address.trim().is_empty() {
            target.address.trim()
        } else {
            target.title.trim()
        };
        if query.is_empty() {
            return Err(BandHudError::InvalidRequest {
                message: "Chưa có địa chỉ hoặc tọa độ điểm đến".to_string(),
            });
        }
        json!({ "address": query })
    };

    let mut payload = json!({
        "origin": {
            "location": {
                "latLng": {
                    "latitude": origin.latitude,
                    "longitude": origin.longitude
                }
            }
        },
        "destination": destination,
        "travelMode": travel_mode.google_api_value(),
        "languageCode": if language_code.trim().is_empty() { "vi" } else { language_code },
        "units": "METRIC",
        "computeAlternativeRoutes": false
    });

    if matches!(travel_mode, TravelMode::Drive | TravelMode::TwoWheeler) {
        payload["routingPreference"] = json!("TRAFFIC_AWARE");
    }

    Ok(RoutesHttpRequest {
        url: GOOGLE_ROUTES_V2_ENDPOINT.to_string(),
        field_mask: GOOGLE_ROUTES_FIELD_MASK.to_string(),
        body_json: payload.to_string(),
    })
}

/// Parses a Google Routes API v2 JSON response into a structured `ComputedRoute`
/// with decoded step polylines and mapped Vietnamese `ManeuverType`s.
pub fn parse_google_routes_response(
    response_json: &str,
    travel_mode: TravelMode,
) -> Result<ComputedRoute, BandHudError> {
    let parsed: RoutesApiResponse =
        serde_json::from_str(response_json).map_err(|e| BandHudError::RoutesParseError {
            message: format!("JSON không hợp lệ: {}", e),
        })?;

    if let Some(err) = parsed.error {
        return Err(BandHudError::RoutesParseError {
            message: err
                .message
                .unwrap_or_else(|| format!("HTTP/API error {}", err.code.unwrap_or(0))),
        });
    }

    let route = parsed
        .routes
        .into_iter()
        .next()
        .ok_or_else(|| BandHudError::RoutesParseError {
            message: "Google Routes API không tìm thấy tuyến đường phù hợp".to_string(),
        })?;

    let total_distance = route.distance_meters.unwrap_or(0);
    let total_duration = parse_duration_seconds(route.duration.as_deref());
    let overview_polyline = route
        .polyline
        .and_then(|p| p.encoded_polyline)
        .map(|s| decode_polyline(&s))
        .unwrap_or_default();

    let mut steps = Vec::new();
    let mut step_idx: u32 = 0;

    for leg in route.legs {
        for raw_step in leg.steps {
            let nav = raw_step.navigation_instruction.unwrap_or_default();
            let raw_instruction = nav.instructions.unwrap_or_default().trim().to_string();
            let maneuver = map_google_maneuver(nav.maneuver.as_deref(), &raw_instruction);

            let start = raw_step
                .start_location
                .and_then(|l| l.lat_lng)
                .map(|p| LatLng {
                    latitude: p.latitude,
                    longitude: p.longitude,
                })
                .unwrap_or(LatLng {
                    latitude: 0.0,
                    longitude: 0.0,
                });

            let end = raw_step
                .end_location
                .and_then(|l| l.lat_lng)
                .map(|p| LatLng {
                    latitude: p.latitude,
                    longitude: p.longitude,
                })
                .unwrap_or(start);

            let mut poly = raw_step
                .polyline
                .and_then(|p| p.encoded_polyline)
                .map(|s| decode_polyline(&s))
                .unwrap_or_default();
            if poly.is_empty() {
                poly.push(start);
                poly.push(end);
            }

            let street_name = extract_street_from_instruction(&raw_instruction, maneuver);
            let instruction = if raw_instruction.is_empty() {
                format!("{} · {}", maneuver.label_vi(), street_name)
            } else {
                raw_instruction
            };

            steps.push(RouteStep {
                index: step_idx,
                maneuver,
                street_name,
                distance_meters: raw_step.distance_meters.unwrap_or(0),
                duration_seconds: parse_duration_seconds(raw_step.static_duration.as_deref()),
                instruction,
                start_location: start,
                end_location: end,
                polyline: poly,
            });
            step_idx += 1;
        }
    }

    if steps.is_empty() {
        return Err(BandHudError::RoutesParseError {
            message: "Tuyến đường không chứa bước chỉ đường (steps) nào".to_string(),
        });
    }

    // Append an explicit ARRIVE terminal step if the last step is not already Arrive
    if let Some(last) = steps.last().cloned() {
        if last.maneuver != ManeuverType::Arrive {
            steps.push(RouteStep {
                index: step_idx,
                maneuver: ManeuverType::Arrive,
                street_name: "Điểm đến".to_string(),
                distance_meters: 0,
                duration_seconds: 0,
                instruction: "Đã tới đích".to_string(),
                start_location: last.end_location,
                end_location: last.end_location,
                polyline: vec![last.end_location],
            });
        }
    }

    Ok(ComputedRoute {
        summary: route.description.unwrap_or_else(|| "Tuyến Google Routes".to_string()),
        total_distance_meters: total_distance,
        total_duration_seconds: total_duration,
        travel_mode,
        steps,
        overview_polyline,
    })
}

/// Decodes a standard Google Encoded Polyline (precision 1e-5) into `Vec<LatLng>`.
pub fn decode_polyline(encoded: &str) -> Vec<LatLng> {
    let bytes = encoded.as_bytes();
    let mut index = 0;
    let mut lat: i64 = 0;
    let mut lng: i64 = 0;
    let mut points = Vec::new();

    while index < bytes.len() {
        let Some((dlat, next_idx)) = decode_polyline_chunk(bytes, index) else {
            break;
        };
        index = next_idx;
        let Some((dlng, next_idx)) = decode_polyline_chunk(bytes, index) else {
            break;
        };
        index = next_idx;

        lat += dlat;
        lng += dlng;
        points.push(LatLng {
            latitude: (lat as f64) / 1e5,
            longitude: (lng as f64) / 1e5,
        });
    }
    points
}

fn decode_polyline_chunk(bytes: &[u8], mut index: usize) -> Option<(i64, usize)> {
    let mut result: i64 = 0;
    let mut shift: u32 = 0;
    while index < bytes.len() {
        let b = (bytes[index] as i64) - 63;
        index += 1;
        if b < 0 {
            return None;
        }
        result |= (b & 0x1f) << shift;
        shift += 5;
        if b < 0x20 {
            let delta = if (result & 1) != 0 { !(result >> 1) } else { result >> 1 };
            return Some((delta, index));
        }
        if shift > 60 {
            return None;
        }
    }
    None
}

fn parse_duration_seconds(raw: Option<&str>) -> i32 {
    let Some(s) = raw else { return 0 };
    let trimmed = s.trim().trim_end_matches('s');
    trimmed.parse::<f64>().map(|v| v.round() as i32).unwrap_or(0)
}

pub fn map_google_maneuver(raw_maneuver: Option<&str>, instruction: &str) -> ManeuverType {
    match raw_maneuver.unwrap_or("").to_uppercase().as_str() {
        "TURN_LEFT" | "RAMP_LEFT" => ManeuverType::TurnLeft,
        "TURN_SLIGHT_LEFT" | "FORK_LEFT" | "KEEP_LEFT" => ManeuverType::SlightLeft,
        "TURN_SHARP_LEFT" => ManeuverType::SharpLeft,
        "TURN_RIGHT" | "RAMP_RIGHT" => ManeuverType::TurnRight,
        "TURN_SLIGHT_RIGHT" | "FORK_RIGHT" | "KEEP_RIGHT" => ManeuverType::SlightRight,
        "TURN_SHARP_RIGHT" => ManeuverType::SharpRight,
        "UTURN_LEFT" | "UTURN_RIGHT" => ManeuverType::UTurn,
        "ROUNDABOUT_LEFT" | "ROUNDABOUT_RIGHT" => ManeuverType::Roundabout,
        "ARRIVE" | "DESTINATION" => ManeuverType::Arrive,
        "STRAIGHT" | "DEPART" | "MERGE" | "NAME_CHANGE" => ManeuverType::Straight,
        _ => {
            let lower = instruction.to_lowercase();
            if lower.contains("đích") || lower.contains("arrived") || lower.contains("destination") {
                ManeuverType::Arrive
            } else if lower.contains("quay đầu") || lower.contains("u-turn") {
                ManeuverType::UTurn
            } else if lower.contains("vòng xuyến") || lower.contains("bùng binh") || lower.contains("roundabout") {
                ManeuverType::Roundabout
            } else if lower.contains("rẽ gắt trái") || lower.contains("sharp left") {
                ManeuverType::SharpLeft
            } else if lower.contains("rẽ gắt phải") || lower.contains("sharp right") {
                ManeuverType::SharpRight
            } else if lower.contains("chếch trái") || lower.contains("slight left") || lower.contains("đi về phía bên trái") {
                ManeuverType::SlightLeft
            } else if lower.contains("chếch phải") || lower.contains("slight right") || lower.contains("đi về phía bên phải") {
                ManeuverType::SlightRight
            } else if lower.contains("rẽ trái") || lower.contains("turn left") || lower.contains("quẹo trái") {
                ManeuverType::TurnLeft
            } else if lower.contains("rẽ phải") || lower.contains("turn right") || lower.contains("quẹo phải") {
                ManeuverType::TurnRight
            } else {
                ManeuverType::Straight
            }
        }
    }
}

fn extract_street_from_instruction(instruction: &str, maneuver: ManeuverType) -> String {
    let cleaned = instruction.replace('\n', " ").trim().to_string();
    if cleaned.is_empty() {
        return maneuver.label_vi().to_string();
    }
    // Common Vietnamese Google Routes patterns:
    // "Rẽ phải vào Đường Nguyễn Trãi", "Tiếp tục đi trên Phố Thái Hà", "Đi về hướng Bắc lên Đường Láng"
    let markers = [
        " vào ",
        " trên ",
        " lên ",
        " theo ",
        " sang ",
        " onto ",
        " on ",
        " toward ",
    ];
    for marker in markers {
        if let Some(pos) = cleaned.to_lowercase().find(marker) {
            let after = cleaned[pos + marker.len()..].trim();
            let trimmed = after
                .split(&['.', '(', ';'][..])
                .next()
                .unwrap_or(after)
                .trim();
            if !trimmed.is_empty() {
                return trimmed.chars().take(56).collect();
            }
        }
    }
    cleaned.chars().take(56).collect()
}

#[derive(Debug, Deserialize)]
struct RoutesApiResponse {
    #[serde(default)]
    routes: Vec<ApiRoute>,
    error: Option<ApiError>,
}

#[derive(Debug, Deserialize)]
struct ApiError {
    code: Option<i32>,
    message: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ApiRoute {
    description: Option<String>,
    distance_meters: Option<i32>,
    duration: Option<String>,
    polyline: Option<ApiPolyline>,
    #[serde(default)]
    legs: Vec<ApiLeg>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ApiLeg {
    #[serde(default)]
    steps: Vec<ApiStep>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ApiStep {
    distance_meters: Option<i32>,
    static_duration: Option<String>,
    polyline: Option<ApiPolyline>,
    start_location: Option<ApiLocation>,
    end_location: Option<ApiLocation>,
    navigation_instruction: Option<ApiNavInstruction>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ApiPolyline {
    encoded_polyline: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ApiLocation {
    lat_lng: Option<ApiLatLng>,
}

#[derive(Debug, Deserialize)]
struct ApiLatLng {
    latitude: f64,
    longitude: f64,
}

#[derive(Debug, Default, Deserialize)]
struct ApiNavInstruction {
    maneuver: Option<String>,
    instructions: Option<String>,
}
