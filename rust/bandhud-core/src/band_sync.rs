use crate::formatter::HudFormatterSwc;
use crate::rte::{
    AlertUrgency, EcuMode, HudConfigSignal, HudDispatchPlan, NavigationSignal,
};

/// AUTOSAR ASW + BSW ComStack — BandSyncSwc & Transmission Deduplicator.
/// Computes the exact dispatch plan (NowPlaying AMS, ANCS Notification, BLE Immediate Alert,
/// Voice TTS, Vela JSON, and off-route reroute trigger) for the iOS MCAL layer to execute.
pub struct BandSyncSwc {
    formatter: HudFormatterSwc,
    last_turn_key: String,
    last_urgency: AlertUrgency,
    last_tx_key: String,
    last_tx_ms: i64,
    last_band_push_ms: i64,
    last_reroute_req_ms: i64,
}

impl Default for BandSyncSwc {
    fn default() -> Self {
        Self::new()
    }
}

impl BandSyncSwc {
    pub fn new() -> Self {
        Self {
            formatter: HudFormatterSwc::new(),
            last_turn_key: String::new(),
            last_urgency: AlertUrgency::Normal,
            last_tx_key: String::new(),
            last_tx_ms: 0,
            last_band_push_ms: 0,
            last_reroute_req_ms: 0,
        }
    }

    pub fn evaluate(
        &mut self,
        nav: &NavigationSignal,
        config: &HudConfigSignal,
        now_ms: i64,
        force_send: bool,
    ) -> HudDispatchPlan {
        let pdu = self.formatter.format_frame(nav, config);

        if !nav.is_active {
            self.reset();
            return HudDispatchPlan {
                ecu_mode: EcuMode::Standby,
                navigation: nav.clone(),
                pdu,
                should_update_now_playing: false,
                should_post_notification: false,
                is_silent_keepalive: false,
                should_trigger_ble_alert: false,
                ble_alert_level: 0,
                should_speak_tts: false,
                should_send_vela_json: config.vela_quick_app_enabled,
                should_request_reroute: false,
                should_clear_hud: true,
                diagnostic_note: Some("Dừng truyền HUD -> STANDBY".to_string()),
            };
        }

        let turn_key = format!(
            "{:?}|{}",
            nav.current_step.maneuver,
            nav.current_step.street_name.trim().to_lowercase()
        );
        let step_changed = turn_key != self.last_turn_key;
        let urgency_escalated = matches!(
            pdu.urgency,
            AlertUrgency::Approaching | AlertUrgency::Immediate | AlertUrgency::Arrived
        ) && pdu.urgency != self.last_urgency;

        if step_changed {
            self.last_turn_key = turn_key;
        }
        self.last_urgency = pdu.urgency;

        let should_alert = force_send || (step_changed && config.auto_wake_on_turn) || urgency_escalated;

        // Periodic keep-alive push (for ANCS notification refresh on Mi Band)
        let keep_alive_due = !should_alert
            && config.mirror_via_notification
            && config.keep_alive_interval_sec > 0
            && (now_ms - self.last_band_push_ms)
                >= (config.keep_alive_interval_sec.clamp(10, 120) as i64) * 1000;

        // ComStack 350ms deduplication guard
        let tx_key = format!(
            "{:?}|{}|{}|{}|{}|{}|{:?}",
            pdu.maneuver,
            pdu.distance_label,
            pdu.street_line,
            pdu.eta_label,
            pdu.speed_label,
            config.music_hud_enabled,
            config.layout_preset
        );
        let deduplicated = !force_send
            && !should_alert
            && !keep_alive_due
            && tx_key == self.last_tx_key
            && (now_ms - self.last_tx_ms) < 350;

        if !deduplicated {
            self.last_tx_key = tx_key;
            self.last_tx_ms = now_ms;
        }
        if should_alert || keep_alive_due {
            self.last_band_push_ms = now_ms;
        }

        let should_request_reroute = nav.off_route
            && !nav.is_simulated
            && (now_ms - self.last_reroute_req_ms) >= 15_000;
        if should_request_reroute {
            self.last_reroute_req_ms = now_ms;
        }

        let ecu_mode = if nav.off_route {
            EcuMode::Degraded
        } else {
            EcuMode::Navigation
        };

        let diagnostic_note = if should_request_reroute {
            Some("Phát hiện lệch tuyến (>65m) — yêu cầu tính lại tuyến Google Routes".to_string())
        } else if should_alert {
            Some(format!(
                "PDU #{}: {} {} ({})",
                pdu.pdu_id, pdu.maneuver_symbol, pdu.distance_label, pdu.street_line
            ))
        } else if keep_alive_due {
            Some(format!("Keep-alive ANCS: {} {}", pdu.maneuver_symbol, pdu.distance_label))
        } else {
            None
        };

        HudDispatchPlan {
            ecu_mode,
            navigation: nav.clone(),
            pdu,
            should_update_now_playing: config.music_hud_enabled && !deduplicated,
            should_post_notification: config.mirror_via_notification && (should_alert || keep_alive_due),
            is_silent_keepalive: keep_alive_due && !should_alert,
            should_trigger_ble_alert: should_alert,
            ble_alert_level: if should_alert {
                config.vibration_pattern.ble_alert_level()
            } else {
                0
            },
            should_speak_tts: config.voice_tts_enabled && should_alert,
            should_send_vela_json: config.vela_quick_app_enabled && !deduplicated,
            should_request_reroute,
            should_clear_hud: false,
            diagnostic_note,
        }
    }

    pub fn reset(&mut self) {
        self.last_turn_key.clear();
        self.last_urgency = AlertUrgency::Normal;
        self.last_tx_key.clear();
        self.last_tx_ms = 0;
        self.last_band_push_ms = 0;
    }
}
