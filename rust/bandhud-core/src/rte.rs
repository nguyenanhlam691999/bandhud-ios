use serde::{Deserialize, Serialize};

/// AUTOSAR RTE — Strongly-typed port contracts & signal payloads exported to Swift via UniFFI.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, uniffi::Enum)]
pub enum EcuMode {
    Init,
    Standby,
    Navigation,
    Degraded,
}

impl EcuMode {
    pub fn label_vi(&self) -> &'static str {
        match self {
            EcuMode::Init => "Khởi tạo ECU",
            EcuMode::Standby => "Chờ tuyến đường",
            EcuMode::Navigation => "Dẫn đường GPS",
            EcuMode::Degraded => "Chế độ suy giảm",
        }
    }

    pub fn code(&self) -> &'static str {
        match self {
            EcuMode::Init => "0x01",
            EcuMode::Standby => "0x02",
            EcuMode::Navigation => "0x03",
            EcuMode::Degraded => "0x05",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, uniffi::Enum)]
pub enum TravelMode {
    TwoWheeler,
    Drive,
    Walk,
}

impl TravelMode {
    pub fn google_api_value(&self) -> &'static str {
        match self {
            TravelMode::TwoWheeler => "TWO_WHEELER",
            TravelMode::Drive => "DRIVE",
            TravelMode::Walk => "WALK",
        }
    }

    pub fn label_vi(&self) -> &'static str {
        match self {
            TravelMode::TwoWheeler => "Xe máy",
            TravelMode::Drive => "Ô tô",
            TravelMode::Walk => "Đi bộ",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, uniffi::Enum)]
pub enum ManeuverType {
    Straight,
    SlightLeft,
    TurnLeft,
    SharpLeft,
    SlightRight,
    TurnRight,
    SharpRight,
    UTurn,
    Roundabout,
    Arrive,
}

impl ManeuverType {
    pub fn symbol(&self) -> &'static str {
        match self {
            ManeuverType::Straight => "↑",
            ManeuverType::SlightLeft => "↖",
            ManeuverType::TurnLeft => "↰",
            ManeuverType::SharpLeft => "↙",
            ManeuverType::SlightRight => "↗",
            ManeuverType::TurnRight => "↱",
            ManeuverType::SharpRight => "↘",
            ManeuverType::UTurn => "↶",
            ManeuverType::Roundabout => "⟳",
            ManeuverType::Arrive => "◎",
        }
    }

    pub fn label_vi(&self) -> &'static str {
        match self {
            ManeuverType::Straight => "Đi thẳng",
            ManeuverType::SlightLeft => "Chếch trái",
            ManeuverType::TurnLeft => "Rẽ trái",
            ManeuverType::SharpLeft => "Rẽ gắt trái",
            ManeuverType::SlightRight => "Chếch phải",
            ManeuverType::TurnRight => "Rẽ phải",
            ManeuverType::SharpRight => "Rẽ gắt phải",
            ManeuverType::UTurn => "Quay đầu",
            ManeuverType::Roundabout => "Vào vòng xuyến",
            ManeuverType::Arrive => "Đã tới đích",
        }
    }

    pub fn ble_opcode(&self) -> u8 {
        match self {
            ManeuverType::Straight => 0x01,
            ManeuverType::SlightLeft => 0x02,
            ManeuverType::TurnLeft => 0x03,
            ManeuverType::SharpLeft => 0x04,
            ManeuverType::SlightRight => 0x05,
            ManeuverType::TurnRight => 0x06,
            ManeuverType::SharpRight => 0x07,
            ManeuverType::UTurn => 0x08,
            ManeuverType::Roundabout => 0x09,
            ManeuverType::Arrive => 0x0A,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, uniffi::Enum)]
pub enum AlertUrgency {
    Normal,
    Approaching,
    Immediate,
    Arrived,
}

impl AlertUrgency {
    pub fn level(&self) -> u8 {
        match self {
            AlertUrgency::Normal => 0,
            AlertUrgency::Approaching => 1,
            AlertUrgency::Immediate => 2,
            AlertUrgency::Arrived => 3,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, uniffi::Enum)]
pub enum HudLayoutPreset {
    Minimal,
    Standard,
    Telemetry,
}

impl HudLayoutPreset {
    pub fn next(&self) -> Self {
        match self {
            HudLayoutPreset::Minimal => HudLayoutPreset::Standard,
            HudLayoutPreset::Standard => HudLayoutPreset::Telemetry,
            HudLayoutPreset::Telemetry => HudLayoutPreset::Minimal,
        }
    }

    pub fn label_vi(&self) -> &'static str {
        match self {
            HudLayoutPreset::Minimal => "Tối giản",
            HudLayoutPreset::Standard => "Tiêu chuẩn",
            HudLayoutPreset::Telemetry => "Chi tiết",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, uniffi::Enum)]
pub enum VibrationPattern {
    Gentle,
    Standard,
    Strong,
    DoubleEarly,
}

impl VibrationPattern {
    pub fn ble_alert_level(&self) -> u8 {
        match self {
            VibrationPattern::Gentle => 1,
            VibrationPattern::Standard | VibrationPattern::Strong | VibrationPattern::DoubleEarly => 2,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, uniffi::Enum)]
pub enum SpeedUnit {
    Kmh,
    Mph,
}

impl SpeedUnit {
    pub fn label(&self) -> &'static str {
        match self {
            SpeedUnit::Kmh => "km/h",
            SpeedUnit::Mph => "mph",
        }
    }

    pub fn factor_from_kmh(&self) -> f64 {
        match self {
            SpeedUnit::Kmh => 1.0,
            SpeedUnit::Mph => 0.621_371,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, uniffi::Enum)]
pub enum MusicHudTitleStyle {
    Clean,
    Bracket,
    Arrow,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, uniffi::Enum)]
pub enum VelaBandProfile {
    Band10,
    Band9,
    Band8Pro,
}

impl VelaBandProfile {
    pub fn display_name(&self) -> &'static str {
        match self {
            VelaBandProfile::Band10 => "Xiaomi Smart Band 10",
            VelaBandProfile::Band9 => "Xiaomi Smart Band 9",
            VelaBandProfile::Band8Pro => "Band 8 Pro / 9 Pro",
        }
    }

    pub fn short_name(&self) -> &'static str {
        match self {
            VelaBandProfile::Band10 => "Band 10",
            VelaBandProfile::Band9 => "Band 9",
            VelaBandProfile::Band8Pro => "Band Pro",
        }
    }

    pub fn dimensions(&self) -> (u32, u32) {
        match self {
            VelaBandProfile::Band10 => (212, 520),
            VelaBandProfile::Band9 => (192, 490),
            VelaBandProfile::Band8Pro => (336, 480),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, uniffi::Enum)]
pub enum DiagnosticSeverity {
    Info,
    Warning,
    Fault,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, uniffi::Record)]
pub struct LatLng {
    pub latitude: f64,
    pub longitude: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, uniffi::Record)]
pub struct GpsSample {
    pub latitude: f64,
    pub longitude: f64,
    pub speed_kmh: i32,
    pub heading_degrees: i32,
    pub accuracy_meters: f32,
    pub timestamp_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, uniffi::Record)]
pub struct RouteTarget {
    pub id: String,
    pub title: String,
    pub address: String,
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
    pub source_url: String,
    pub needs_url_expansion: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, uniffi::Record)]
pub struct RouteStep {
    pub index: u32,
    pub maneuver: ManeuverType,
    pub street_name: String,
    pub distance_meters: i32,
    pub duration_seconds: i32,
    pub instruction: String,
    pub start_location: LatLng,
    pub end_location: LatLng,
    pub polyline: Vec<LatLng>,
}

#[derive(Debug, Clone, Serialize, Deserialize, uniffi::Record)]
pub struct ComputedRoute {
    pub summary: String,
    pub total_distance_meters: i32,
    pub total_duration_seconds: i32,
    pub travel_mode: TravelMode,
    pub steps: Vec<RouteStep>,
    pub overview_polyline: Vec<LatLng>,
}

#[derive(Debug, Clone, Serialize, Deserialize, uniffi::Record)]
pub struct NavigationSignal {
    pub is_active: bool,
    pub is_simulated: bool,
    pub is_paused: bool,
    pub target: Option<RouteTarget>,
    pub current_step: RouteStep,
    pub next_step: Option<RouteStep>,
    pub remaining_distance_meters: i32,
    pub total_distance_meters: i32,
    pub remaining_duration_seconds: i32,
    pub eta_text: String,
    pub speed_kmh: i32,
    pub heading_degrees: i32,
    pub step_index: u32,
    pub total_steps: u32,
    pub gps_locked: bool,
    pub off_route: bool,
    pub timestamp_ms: i64,
}

impl Default for NavigationSignal {
    fn default() -> Self {
        Self {
            is_active: false,
            is_simulated: false,
            is_paused: false,
            target: None,
            current_step: RouteStep {
                index: 0,
                maneuver: ManeuverType::Straight,
                street_name: "Chưa có tuyến đường".to_string(),
                distance_meters: 0,
                duration_seconds: 0,
                instruction: "Nhập điểm đến hoặc chia sẻ từ Google Maps".to_string(),
                start_location: LatLng { latitude: 0.0, longitude: 0.0 },
                end_location: LatLng { latitude: 0.0, longitude: 0.0 },
                polyline: Vec::new(),
            },
            next_step: None,
            remaining_distance_meters: 0,
            total_distance_meters: 0,
            remaining_duration_seconds: 0,
            eta_text: "--:--".to_string(),
            speed_kmh: 0,
            heading_degrees: 0,
            step_index: 0,
            total_steps: 0,
            gps_locked: false,
            off_route: false,
            timestamp_ms: 0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, uniffi::Record)]
pub struct HudConfigSignal {
    pub layout_preset: HudLayoutPreset,
    pub vibration_pattern: VibrationPattern,
    pub alert_threshold_meters: i32,
    pub speed_unit: SpeedUnit,
    pub travel_mode: TravelMode,
    pub mirror_via_notification: bool,
    pub music_hud_enabled: bool,
    pub music_hud_title_style: MusicHudTitleStyle,
    pub yield_when_music_playing: bool,
    pub voice_tts_enabled: bool,
    pub silent_audio_keepalive: bool,
    pub high_contrast_oled: bool,
    pub dark_theme_enabled: bool,
    pub auto_wake_on_turn: bool,
    pub keep_alive_interval_sec: i32,
    pub vela_quick_app_enabled: bool,
    pub vela_band_profile: VelaBandProfile,
    pub vela_bridge_server_enabled: bool,
    pub vela_keep_screen_on: bool,
}

impl Default for HudConfigSignal {
    fn default() -> Self {
        Self {
            layout_preset: HudLayoutPreset::Standard,
            vibration_pattern: VibrationPattern::Standard,
            alert_threshold_meters: 150,
            speed_unit: SpeedUnit::Kmh,
            travel_mode: TravelMode::TwoWheeler,
            mirror_via_notification: true,
            music_hud_enabled: true,
            music_hud_title_style: MusicHudTitleStyle::Clean,
            yield_when_music_playing: false,
            voice_tts_enabled: false,
            silent_audio_keepalive: true,
            high_contrast_oled: true,
            dark_theme_enabled: true,
            auto_wake_on_turn: true,
            keep_alive_interval_sec: 20,
            vela_quick_app_enabled: false,
            vela_band_profile: VelaBandProfile::Band10,
            vela_bridge_server_enabled: false,
            vela_keep_screen_on: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, uniffi::Record)]
pub struct HudFramePdu {
    pub pdu_id: u32,
    pub maneuver: ManeuverType,
    pub maneuver_symbol: String,
    pub maneuver_label_vi: String,
    pub distance_label: String,
    pub distance_meters: i32,
    pub street_line: String,
    pub next_maneuver_symbol: Option<String>,
    pub speed_label: String,
    pub eta_label: String,
    pub remaining_label: String,
    pub heading_label: String,
    pub urgency: AlertUrgency,
    pub notification_title: String,
    pub notification_body: String,
    pub music_title: String,
    pub music_artist: String,
    pub music_album: String,
    pub spoken_prompt: Option<String>,
    pub hex_frame_preview: String,
    pub vela_json_payload: String,
    pub progress_percent: i32,
    pub is_simulated: bool,
    pub generated_at_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, uniffi::Record)]
pub struct HudDispatchPlan {
    pub ecu_mode: EcuMode,
    pub navigation: NavigationSignal,
    pub pdu: HudFramePdu,
    pub should_update_now_playing: bool,
    pub should_post_notification: bool,
    pub is_silent_keepalive: bool,
    pub should_trigger_ble_alert: bool,
    pub ble_alert_level: u8,
    pub should_speak_tts: bool,
    pub should_send_vela_json: bool,
    pub should_request_reroute: bool,
    pub should_clear_hud: bool,
    pub diagnostic_note: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, uniffi::Record)]
pub struct DiagnosticEvent {
    pub dtc_code: String,
    pub layer: String,
    pub severity: DiagnosticSeverity,
    pub message: String,
    pub timestamp_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, uniffi::Record)]
pub struct RoutesHttpRequest {
    pub url: String,
    pub field_mask: String,
    pub body_json: String,
}
