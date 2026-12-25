pub mod auth_scanner;
pub mod band_sync;
pub mod formatter;
pub mod nav_tracker;
pub mod routes_api;
pub mod rte;
pub mod share_parser;
pub mod vela_generator;
pub mod xiaomi_wear_v3;

use crate::auth_scanner::AuthKeyScanResult;
use crate::band_sync::BandSyncSwc;
use crate::nav_tracker::RouteTracker;
use crate::routes_api::BandHudError;
use crate::rte::{
    ComputedRoute, DiagnosticEvent, DiagnosticSeverity, EcuMode, GpsSample, HudConfigSignal,
    HudDispatchPlan, LatLng, RouteTarget, RoutesHttpRequest, TravelMode, VelaBandProfile,
};
use crate::xiaomi_wear_v3::RpkPackageInfo;
use std::collections::VecDeque;
use std::sync::Mutex;

uniffi::setup_scaffolding!();

struct EngineState {
    ecu_mode: EcuMode,
    config: HudConfigSignal,
    tracker: RouteTracker,
    sync: BandSyncSwc,
    diagnostics: VecDeque<DiagnosticEvent>,
}

/// Primary UniFFI Facade wiring the Rust AUTOSAR Core (ASW + RTE + BSW Services) to iOS SwiftUI.
#[derive(uniffi::Object)]
pub struct BandHudEngine {
    state: Mutex<EngineState>,
}

#[uniffi::export]
impl BandHudEngine {
    #[uniffi::constructor]
    pub fn new(initial_config: HudConfigSignal) -> Self {
        let mut diagnostics = VecDeque::with_capacity(120);
        diagnostics.push_front(DiagnosticEvent {
            dtc_code: "SYS_BOOT_OK".to_string(),
            layer: "EcuM".to_string(),
            severity: DiagnosticSeverity::Info,
            message: "BandHUD iOS Rust AUTOSAR Core khởi động thành công (Google Routes v2 + Mi Band 10)".to_string(),
            timestamp_ms: 0,
        });
        Self {
            state: Mutex::new(EngineState {
                ecu_mode: EcuMode::Standby,
                config: initial_config,
                tracker: RouteTracker::new(),
                sync: BandSyncSwc::new(),
                diagnostics,
            }),
        }
    }

    pub fn current_config(&self) -> HudConfigSignal {
        self.state.lock().unwrap().config.clone()
    }

    pub fn update_config(&self, config: HudConfigSignal, now_ms: i64) -> HudDispatchPlan {
        let mut st = self.state.lock().unwrap();
        st.config = config.clone();
        push_diag(
            &mut st.diagnostics,
            "NVM_CFG_SAVE",
            "NvM",
            DiagnosticSeverity::Info,
            format!(
                "Lưu cấu hình HUD ({}, {}m, {})",
                config.layout_preset.label_vi(),
                config.alert_threshold_meters,
                config.travel_mode.label_vi()
            ),
            now_ms,
        );
        let nav = st.tracker.current_signal();
        let plan = st.sync.evaluate(&nav, &config, now_ms, false);
        st.ecu_mode = plan.ecu_mode;
        plan
    }

    pub fn cycle_layout_preset(&self, now_ms: i64) -> HudDispatchPlan {
        let next_cfg = {
            let mut st = self.state.lock().unwrap();
            let next_preset = st.config.layout_preset.next();
            st.config.layout_preset = next_preset;
            push_diag(
                &mut st.diagnostics,
                "WRIST_LAYOUT",
                "MusicHud",
                DiagnosticSeverity::Info,
                format!("Đổi bố cục HUD từ cổ tay -> {}", next_preset.label_vi()),
                now_ms,
            );
            st.config.clone()
        };
        let mut st = self.state.lock().unwrap();
        let nav = st.tracker.current_signal();
        st.sync.evaluate(&nav, &next_cfg, now_ms, true)
    }

    /// Parses a Google Maps Share link, `geo:` URI, coordinates, or Vietnamese address.
    pub fn parse_destination(&self, raw_input: String) -> RouteTarget {
        share_parser::parse_share_payload(&raw_input)
    }

    /// Builds the Google Routes API v2 HTTP POST payload for Swift's URLSession.
    pub fn build_routes_request(
        &self,
        origin: LatLng,
        target: RouteTarget,
    ) -> Result<RoutesHttpRequest, BandHudError> {
        let mode = self.state.lock().unwrap().config.travel_mode;
        routes_api::build_google_routes_request(origin, &target, mode, "vi")
    }

    /// Parses Google Routes API v2 response JSON and starts live turn-by-turn navigation.
    pub fn start_google_route(
        &self,
        target: RouteTarget,
        routes_response_json: String,
        now_ms: i64,
        tz_offset_sec: i32,
    ) -> Result<HudDispatchPlan, BandHudError> {
        let mut st = self.state.lock().unwrap();
        let mode = st.config.travel_mode;
        let route = routes_api::parse_google_routes_response(&routes_response_json, mode)?;
        let step_count = route.steps.len();
        let total_dist = route.total_distance_meters;
        let nav = st.tracker.start_route(target.clone(), route, now_ms, tz_offset_sec);
        let cfg = st.config.clone();
        let plan = st.sync.evaluate(&nav, &cfg, now_ms, true);
        st.ecu_mode = plan.ecu_mode;
        push_diag(
            &mut st.diagnostics,
            "ROUTES_V2_OK",
            "NavigationParser",
            DiagnosticSeverity::Info,
            format!(
                "Tuyến Google Routes ({}) tới {}: {} bước, {}",
                mode.label_vi(),
                target.title,
                step_count,
                formatter::format_distance(total_dist)
            ),
            now_ms,
        );
        Ok(plan)
    }

    /// Feeds a real CoreLocation GPS fix into the tracker and returns the HUD dispatch plan.
    pub fn on_gps_sample(&self, sample: GpsSample, tz_offset_sec: i32) -> HudDispatchPlan {
        let mut st = self.state.lock().unwrap();
        let nav = st.tracker.update_gps(&sample, tz_offset_sec);
        let cfg = st.config.clone();
        let plan = st.sync.evaluate(&nav, &cfg, sample.timestamp_ms, false);
        st.ecu_mode = plan.ecu_mode;
        if let Some(note) = &plan.diagnostic_note {
            push_diag(
                &mut st.diagnostics,
                if plan.should_request_reroute { "NAV_OFF_ROUTE" } else { "COM_TX_OK" },
                if plan.should_request_reroute { "Telemetry" } else { "ComStack" },
                if plan.should_request_reroute {
                    DiagnosticSeverity::Warning
                } else {
                    DiagnosticSeverity::Info
                },
                note.clone(),
                sample.timestamp_ms,
            );
        }
        plan
    }

    /// Evaluates periodic keep-alive timer tick (call every ~2s while navigating).
    pub fn on_keepalive_tick(&self, now_ms: i64) -> HudDispatchPlan {
        let mut st = self.state.lock().unwrap();
        let nav = st.tracker.current_signal();
        let cfg = st.config.clone();
        let plan = st.sync.evaluate(&nav, &cfg, now_ms, false);
        if plan.is_silent_keepalive {
            push_diag(
                &mut st.diagnostics,
                "COM_KEEPALIVE",
                "BandSync",
                DiagnosticSeverity::Info,
                format!("Keep-alive: {} {}", plan.pdu.maneuver_symbol, plan.pdu.distance_label),
                now_ms,
            );
        }
        plan
    }

    pub fn repush_active_hud(&self, now_ms: i64) -> HudDispatchPlan {
        let mut st = self.state.lock().unwrap();
        let nav = st.tracker.current_signal();
        let cfg = st.config.clone();
        st.sync.evaluate(&nav, &cfg, now_ms, true)
    }

    pub fn start_music_hud_test(&self, now_ms: i64, tz_offset_sec: i32) -> HudDispatchPlan {
        let mut st = self.state.lock().unwrap();
        let nav = st.tracker.start_test_mode(now_ms, tz_offset_sec);
        let cfg = st.config.clone();
        let plan = st.sync.evaluate(&nav, &cfg, now_ms, true);
        st.ecu_mode = plan.ecu_mode;
        push_diag(
            &mut st.diagnostics,
            "MUSIC_HUD_TEST",
            "BandSync",
            DiagnosticSeverity::Info,
            format!("Bắt đầu kiểm thử HUD Nhạc: {}", plan.pdu.music_title),
            now_ms,
        );
        plan
    }

    pub fn next_music_hud_test_step(&self, now_ms: i64, tz_offset_sec: i32) -> HudDispatchPlan {
        let mut st = self.state.lock().unwrap();
        let nav = st.tracker.next_test_step(now_ms, tz_offset_sec);
        let cfg = st.config.clone();
        st.sync.evaluate(&nav, &cfg, now_ms, true)
    }

    pub fn stop_navigation(&self, now_ms: i64) -> HudDispatchPlan {
        let mut st = self.state.lock().unwrap();
        let nav = st.tracker.stop(now_ms);
        let cfg = st.config.clone();
        let plan = st.sync.evaluate(&nav, &cfg, now_ms, false);
        st.ecu_mode = EcuMode::Standby;
        push_diag(
            &mut st.diagnostics,
            "NAV_STOP",
            "EcuM",
            DiagnosticSeverity::Info,
            "Đã dừng dẫn đường & tắt HUD".to_string(),
            now_ms,
        );
        plan
    }

    pub fn active_target(&self) -> Option<RouteTarget> {
        self.state.lock().unwrap().tracker.active_target()
    }

    pub fn log_diagnostic(
        &self,
        dtc_code: String,
        layer: String,
        severity: DiagnosticSeverity,
        message: String,
        timestamp_ms: i64,
    ) {
        let mut st = self.state.lock().unwrap();
        push_diag(&mut st.diagnostics, &dtc_code, &layer, severity, message, timestamp_ms);
    }

    pub fn recent_diagnostics(&self) -> Vec<DiagnosticEvent> {
        self.state.lock().unwrap().diagnostics.iter().cloned().collect()
    }

    pub fn clear_diagnostics(&self) {
        self.state.lock().unwrap().diagnostics.clear();
    }
}

fn push_diag(
    queue: &mut VecDeque<DiagnosticEvent>,
    code: &str,
    layer: &str,
    severity: DiagnosticSeverity,
    message: String,
    timestamp_ms: i64,
) {
    queue.push_front(DiagnosticEvent {
        dtc_code: code.to_string(),
        layer: layer.to_string(),
        severity,
        message,
        timestamp_ms,
    });
    while queue.len() > 150 {
        queue.pop_back();
    }
}

// ---- Standalone UniFFI helper functions ----

#[uniffi::export]
pub fn validate_xiaomi_auth_key(raw: String) -> bool {
    xiaomi_wear_v3::is_valid_auth_key(&raw)
}

#[uniffi::export]
pub fn sanitize_xiaomi_auth_key(raw: String) -> String {
    xiaomi_wear_v3::sanitize_auth_key(&raw)
}

#[uniffi::export]
pub fn describe_wear_v3_protocol_info(bytes: Vec<u8>) -> String {
    xiaomi_wear_v3::describe_protocol_info(&bytes)
}

#[uniffi::export]
pub fn inspect_rpk_package(
    file_name: String,
    raw_bytes: Vec<u8>,
    is_built_in_default: bool,
) -> Result<RpkPackageInfo, BandHudError> {
    xiaomi_wear_v3::inspect_rpk_bytes(&file_name, &raw_bytes, is_built_in_default)
}

#[uniffi::export]
pub fn scan_auth_key_file(file_name: String, data: Vec<u8>) -> AuthKeyScanResult {
    auth_scanner::scan_auth_key_bytes(&file_name, &data)
}

#[uniffi::export]
pub fn generate_vela_quickapp_zip(
    companion_bundle_id: String,
    profile: VelaBandProfile,
    keep_screen_on: bool,
) -> Vec<u8> {
    vela_generator::build_vela_quickapp_zip(&companion_bundle_id, profile, keep_screen_on)
}

#[uniffi::export]
pub fn generate_built_in_rpk(
    companion_bundle_id: String,
    profile: VelaBandProfile,
    keep_screen_on: bool,
) -> Vec<u8> {
    vela_generator::build_built_in_rpk(&companion_bundle_id, profile, keep_screen_on)
}

#[uniffi::export]
pub fn parse_google_routes_json(
    response_json: String,
    travel_mode: TravelMode,
) -> Result<ComputedRoute, BandHudError> {
    routes_api::parse_google_routes_response(&response_json, travel_mode)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rte::{AlertUrgency, ManeuverType};

    #[test]
    fn test_share_parser_short_url_and_expanded_coords() {
        let short = share_parser::parse_share_payload(
            "Hồ Hoàn Kiếm\nhttps://maps.app.goo.gl/abc123XYZ",
        );
        assert_eq!(short.title, "Hồ Hoàn Kiếm");
        assert!(short.needs_url_expansion);
        assert!(short.latitude.is_none());

        let expanded = share_parser::parse_share_payload(
            "https://www.google.com/maps/place/H%E1%BB%93+Ho%C3%A0n+Ki%E1%BA%BFm/@21.0285,105.8542,17z/data=!3m1!4b1!4m5!3m4!1s0x0:0x0!8m2!3d21.02875!4d105.85235",
        );
        assert_eq!(expanded.title, "Hồ Hoàn Kiếm");
        assert!(!expanded.needs_url_expansion);
        assert!((expanded.latitude.unwrap() - 21.02875).abs() < 1e-5);
        assert!((expanded.longitude.unwrap() - 105.85235).abs() < 1e-5);
    }

    #[test]
    fn test_google_routes_v2_request_and_response_and_gps_tracking() {
        let origin = LatLng {
            latitude: 21.0000,
            longitude: 105.8200,
        };
        let target = RouteTarget {
            id: "t1".into(),
            title: "Ngã Tư Sở".into(),
            address: "Ngã Tư Sở, Hà Nội".into(),
            latitude: Some(21.0040),
            longitude: Some(105.8200),
            source_url: String::new(),
            needs_url_expansion: false,
        };

        let req = routes_api::build_google_routes_request(origin, &target, TravelMode::TwoWheeler, "vi").unwrap();
        assert!(req.body_json.contains("\"TWO_WHEELER\""));
        assert!(req.body_json.contains("\"TRAFFIC_AWARE\""));

        let sample_response = r#"{
            "routes": [{
                "description": "Đường Nguyễn Trãi",
                "distanceMeters": 500,
                "duration": "60s",
                "legs": [{
                    "steps": [
                        {
                            "distanceMeters": 200,
                            "staticDuration": "25s",
                            "startLocation": { "latLng": { "latitude": 21.0000, "longitude": 105.8200 } },
                            "endLocation": { "latLng": { "latitude": 21.0018, "longitude": 105.8200 } },
                            "navigationInstruction": {
                                "maneuver": "DEPART",
                                "instructions": "Đi về hướng Bắc lên Đường Nguyễn Trãi"
                            }
                        },
                        {
                            "distanceMeters": 300,
                            "staticDuration": "35s",
                            "startLocation": { "latLng": { "latitude": 21.0018, "longitude": 105.8200 } },
                            "endLocation": { "latLng": { "latitude": 21.0018, "longitude": 105.8230 } },
                            "navigationInstruction": {
                                "maneuver": "TURN_RIGHT",
                                "instructions": "Rẽ phải vào Phố Thái Hà"
                            }
                        }
                    ]
                }]
            }]
        }"#;

        let engine = BandHudEngine::new(HudConfigSignal::default());
        let start_plan = engine
            .start_google_route(target, sample_response.to_string(), 1_700_000_000_000, 7 * 3600)
            .unwrap();
        assert!(start_plan.navigation.is_active);
        assert!(start_plan.should_update_now_playing);
        assert!(start_plan.should_post_notification);

        // GPS approaching turn right into Phố Thái Hà (~55m before end of step 0 -> IMMEDIATE urgency)
        let fix = GpsSample {
            latitude: 21.0013,
            longitude: 105.8200,
            speed_kmh: 35,
            heading_degrees: 5,
            accuracy_meters: 8.0,
            timestamp_ms: 1_700_000_010_000,
        };
        let gps_plan = engine.on_gps_sample(fix, 7 * 3600);
        assert_eq!(gps_plan.pdu.maneuver, ManeuverType::TurnRight);
        assert_eq!(gps_plan.pdu.street_line, "Phố Thái Hà");
        assert_eq!(gps_plan.pdu.urgency, AlertUrgency::Immediate);
        assert!(gps_plan.should_trigger_ble_alert);
        assert!(gps_plan.pdu.music_title.contains("Rẽ phải"));
    }

    #[test]
    fn test_xiaomi_wear_v3_crc_l1_reassembly_and_rpk_inspect() {
        let payload = b"hello-wear-v3";
        let frame = xiaomi_wear_v3::encode_l1_frame(xiaomi_wear_v3::L1_TYPE_DATA, 7, payload);
        let decoded = xiaomi_wear_v3::decode_l1_frame(&frame).unwrap();
        assert_eq!(decoded.seq, 7);
        assert!(decoded.crc_valid);
        assert_eq!(decoded.payload, payload);

        let session = xiaomi_wear_v3::XiaomiWearV3Session::new(
            "0123456789abcdef0123456789abcdef".to_string(),
        )
        .unwrap();
        let start = session.build_handshake_start(247);
        assert_eq!(&start.session_config_frame[0..2], &[0xA5, 0xA5]);
        assert_eq!(&start.app_verify_frame[0..2], &[0xA5, 0xA5]);

        // Fragment L1 frame across 2 chunks
        let part1 = frame[0..6].to_vec();
        let part2 = frame[6..].to_vec();
        assert!(session.feed_rx_chunk(part1).is_empty());
        let reassembled = session.feed_rx_chunk(part2);
        assert_eq!(reassembled.len(), 1);
        assert!(reassembled[0].crc_valid);

        // Built-in RPK inspection
        let rpk = generate_built_in_rpk("com.personal.bandhud".into(), VelaBandProfile::Band10, true);
        let info = inspect_rpk_package("BandHUD.rpk".into(), rpk.clone(), true).unwrap();
        assert!(info.has_manifest);
        assert_eq!(info.package_name, "com.personal.bandhud");
        let chunks = session.build_mass_data_frames(rpk, 200);
        assert!(!chunks.is_empty());
    }

    #[test]
    fn test_auth_key_scanner() {
        let log_sample = b"2026-12-25 device AA:BB:CC:DD:EE:FF encrypt_key=1a2b3c4d5e6f708192a3b4c5d6e7f809 ok\n";
        let res = scan_auth_key_file("transfer.device.log".into(), log_sample.to_vec());
        assert!(!res.is_error);
        assert_eq!(res.candidates.len(), 1);
        assert_eq!(res.candidates[0].key_hex, "1a2b3c4d5e6f708192a3b4c5d6e7f809");
        assert_eq!(res.candidates[0].related_mac.as_deref(), Some("AA:BB:CC:DD:EE:FF"));
    }
}
