use crate::rte::{
    AlertUrgency, HudConfigSignal, HudFramePdu, HudLayoutPreset, ManeuverType, MusicHudTitleStyle,
    NavigationSignal,
};
use serde_json::json;
use std::sync::atomic::{AtomicU32, Ordering};

/// AUTOSAR ASW — HUD Formatter SWC.
/// Converts `NavigationSignal` + `HudConfigSignal` into a Mi Band 10-optimized `HudFramePdu`
/// for iOS NowPlaying (AMS), LocalNotification (ANCS), BLE hex preview, and Vela QuickApp JSON.
pub struct HudFormatterSwc {
    pdu_seq: AtomicU32,
}

impl Default for HudFormatterSwc {
    fn default() -> Self {
        Self::new()
    }
}

impl HudFormatterSwc {
    pub fn new() -> Self {
        Self {
            pdu_seq: AtomicU32::new(0),
        }
    }

    pub fn format_frame(&self, nav: &NavigationSignal, config: &HudConfigSignal) -> HudFramePdu {
        let distance_m = nav.current_step.distance_meters.max(0);
        let distance_label = format_distance(distance_m);
        let converted_speed = ((nav.speed_kmh as f64) * config.speed_unit.factor_from_kmh()).round() as i32;
        let speed_label = format!("{} {}", converted_speed, config.speed_unit.label());
        let remaining_label = if nav.remaining_distance_meters >= 1000 {
            format!("{:.1} km", (nav.remaining_distance_meters as f64) / 1000.0)
        } else {
            format!("{} m", nav.remaining_distance_meters.max(0))
        };

        let urgency = if nav.current_step.maneuver == ManeuverType::Arrive && distance_m <= 50 {
            AlertUrgency::Arrived
        } else if !nav.is_active {
            AlertUrgency::Normal
        } else if distance_m <= 60 {
            AlertUrgency::Immediate
        } else if distance_m <= config.alert_threshold_meters {
            AlertUrgency::Approaching
        } else {
            AlertUrgency::Normal
        };

        let heading_label = format!(
            "{} {}°",
            degrees_to_compass_vi(nav.heading_degrees),
            nav.heading_degrees.rem_euclid(360)
        );

        let progress_percent = if nav.is_active && nav.total_distance_meters > 0 {
            let done = (nav.total_distance_meters - nav.remaining_distance_meters)
                .clamp(0, nav.total_distance_meters);
            (((done as f64) * 100.0) / (nav.total_distance_meters as f64)).round() as i32
        } else {
            -1
        };

        let maneuver = nav.current_step.maneuver;
        let symbol = maneuver.symbol();
        let label_vi = maneuver.label_vi();

        let notification_title = if nav.is_active {
            match config.layout_preset {
                HudLayoutPreset::Minimal => format!("{} {}", symbol, distance_label),
                HudLayoutPreset::Standard | HudLayoutPreset::Telemetry => {
                    format!("{} {} · {}", symbol, distance_label, label_vi)
                }
            }
        } else {
            "BandHUD sẵn sàng".to_string()
        };

        let notification_body = if nav.is_active {
            match config.layout_preset {
                HudLayoutPreset::Minimal => label_vi.to_string(),
                HudLayoutPreset::Standard => {
                    let mut s = format!("{}\nETA {}", nav.current_step.street_name, nav.eta_text);
                    if nav.remaining_distance_meters > 0 {
                        s.push_str(&format!(" · Còn {}", remaining_label));
                    }
                    s
                }
                HudLayoutPreset::Telemetry => {
                    let mut s = format!(
                        "{}\n{} · {} · ETA {}",
                        nav.current_step.street_name, speed_label, heading_label, nav.eta_text
                    );
                    if (0..=100).contains(&progress_percent) {
                        s.push_str(&format!(
                            "\n{} {}% · {}",
                            build_progress_bar(progress_percent, 8),
                            progress_percent,
                            remaining_label
                        ));
                    } else if nav.remaining_distance_meters > 0 {
                        s.push_str(&format!("\nCòn {}", remaining_label));
                    }
                    s
                }
            }
        } else {
            "Nhập điểm đến hoặc chia sẻ từ Google Maps".to_string()
        };

        // iOS NowPlaying (Apple Media Service -> Mi Band Music Screen)
        let music_title = if nav.is_active {
            match config.music_hud_title_style {
                MusicHudTitleStyle::Clean => format!("{} · {}", distance_label, label_vi),
                MusicHudTitleStyle::Bracket => format!("[{}] {}", label_vi, distance_label),
                MusicHudTitleStyle::Arrow => format!("{} {} · {}", symbol, distance_label, label_vi),
            }
        } else {
            "BandHUD sẵn sàng".to_string()
        };

        let music_artist = if nav.is_active {
            match config.layout_preset {
                HudLayoutPreset::Minimal => {
                    if nav.eta_text != "--:--" {
                        format!("ETA {}", nav.eta_text)
                    } else {
                        nav.current_step.street_name.clone()
                    }
                }
                HudLayoutPreset::Standard => {
                    if nav.eta_text != "--:--" {
                        format!("{} · ETA {}", nav.current_step.street_name, nav.eta_text)
                    } else {
                        nav.current_step.street_name.clone()
                    }
                }
                HudLayoutPreset::Telemetry => {
                    if nav.eta_text != "--:--" {
                        format!(
                            "{} · {} · {}",
                            nav.current_step.street_name, speed_label, nav.eta_text
                        )
                    } else {
                        format!("{} · {}", nav.current_step.street_name, speed_label)
                    }
                }
            }
        } else {
            "Chia sẻ Google Maps hoặc nhấn Thử HUD".to_string()
        };

        let music_album = if nav.is_active && nav.remaining_distance_meters > 0 {
            format!("Còn {}", remaining_label)
        } else {
            "BandHUD iOS".to_string()
        };

        let spoken_prompt = if nav.is_active {
            if maneuver == ManeuverType::Arrive {
                Some("Bạn sắp tới điểm đến.".to_string())
            } else {
                Some(format!(
                    "Còn {}, {} vào {}.",
                    distance_label, label_vi, nav.current_step.street_name
                ))
            }
        } else {
            None
        };

        let hex_frame_preview = encode_hud_hex_frame(
            maneuver.ble_opcode(),
            distance_m,
            urgency.level(),
            nav.speed_kmh,
        );

        let vela_json_payload = encode_vela_json_frame(
            nav.is_active,
            maneuver.ble_opcode(),
            symbol,
            label_vi,
            &distance_label,
            distance_m,
            &nav.current_step.street_name,
            &nav.eta_text,
            &remaining_label,
            &speed_label,
            &heading_label,
            urgency.level(),
            progress_percent,
            config.vela_keep_screen_on,
        );

        HudFramePdu {
            pdu_id: self.pdu_seq.fetch_add(1, Ordering::Relaxed) + 1,
            maneuver,
            maneuver_symbol: symbol.to_string(),
            maneuver_label_vi: label_vi.to_string(),
            distance_label,
            distance_meters: distance_m,
            street_line: nav.current_step.street_name.clone(),
            next_maneuver_symbol: nav.next_step.as_ref().map(|s| s.maneuver.symbol().to_string()),
            speed_label,
            eta_label: nav.eta_text.clone(),
            remaining_label,
            heading_label,
            urgency,
            notification_title,
            notification_body,
            music_title,
            music_artist,
            music_album,
            spoken_prompt,
            hex_frame_preview,
            vela_json_payload,
            progress_percent,
            is_simulated: nav.is_simulated,
            generated_at_ms: nav.timestamp_ms,
        }
    }
}

pub fn encode_hud_hex_frame(opcode: u8, distance_meters: i32, urgency: u8, speed_kmh: i32) -> String {
    let clamped = distance_meters.clamp(0, 65_535) as u16;
    let bytes = [
        0xAA_u8,
        0x10_u8,
        opcode,
        ((clamped >> 8) & 0xFF) as u8,
        (clamped & 0xFF) as u8,
        urgency,
        speed_kmh.clamp(0, 255) as u8,
    ];
    bytes
        .iter()
        .map(|b| format!("{:02X}", b))
        .collect::<Vec<_>>()
        .join(" ")
}

#[allow(clippy::too_many_arguments)]
pub fn encode_vela_json_frame(
    is_active: bool,
    opcode: u8,
    symbol: &str,
    direction_label: &str,
    distance_label: &str,
    distance_meters: i32,
    street_line: &str,
    eta_label: &str,
    remaining_label: &str,
    speed_label: &str,
    heading_label: &str,
    urgency_level: u8,
    progress_percent: i32,
    keep_screen_on: bool,
) -> String {
    let street: String = street_line.chars().take(48).collect();
    let mut obj = json!({
        "v": 1,
        "active": is_active,
        "op": opcode,
        "sym": symbol,
        "dir": direction_label,
        "dist": distance_label,
        "distM": distance_meters,
        "street": street,
        "eta": eta_label,
        "rem": remaining_label,
        "spd": speed_label,
        "hdg": heading_label,
        "urg": urgency_level,
        "keepOn": keep_screen_on
    });
    if (0..=100).contains(&progress_percent) {
        obj["prog"] = json!(progress_percent);
    }
    obj.to_string()
}

pub fn format_distance(meters: i32) -> String {
    if meters >= 1000 {
        format!("{:.1} km", (meters as f64) / 1000.0)
    } else {
        format!("{} m", meters.max(0))
    }
}

fn build_progress_bar(percent: i32, width: usize) -> String {
    let pct = percent.clamp(0, 100) as f64;
    let filled = ((pct / 100.0) * (width as f64)).round() as usize;
    let filled = filled.min(width);
    format!("{}{}", "▓".repeat(filled), "░".repeat(width - filled))
}

pub fn degrees_to_compass_vi(deg: i32) -> &'static str {
    match deg.rem_euclid(360) {
        338..=359 | 0..=22 => "B",
        23..=67 => "ĐB",
        68..=112 => "Đ",
        113..=157 => "ĐN",
        158..=202 => "N",
        203..=247 => "TN",
        248..=292 => "T",
        _ => "TB",
    }
}
