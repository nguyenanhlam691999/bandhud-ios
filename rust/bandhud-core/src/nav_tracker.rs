use crate::rte::{ComputedRoute, GpsSample, LatLng, ManeuverType, NavigationSignal, RouteStep, RouteTarget};

const EARTH_RADIUS_M: f64 = 6_371_000.0;
const STEP_ADVANCE_RADIUS_M: f64 = 24.0;
const OFF_ROUTE_THRESHOLD_M: f64 = 65.0;
const OFF_ROUTE_CONFIRM_SAMPLES: u32 = 3;

/// AUTOSAR ASW — Live GPS Navigation Tracker for Google Routes API v2 polylines.
/// Matches incoming CoreLocation GPS fixes against route steps, calculates distance to
/// the upcoming maneuver, advances steps automatically, and triggers rerouting if off-route.
pub struct RouteTracker {
    route: Option<ComputedRoute>,
    target: Option<RouteTarget>,
    current_step_idx: usize,
    off_route_streak: u32,
    is_simulated: bool,
    sim_step_index: usize,
    last_signal: NavigationSignal,
}

impl Default for RouteTracker {
    fn default() -> Self {
        Self::new()
    }
}

impl RouteTracker {
    pub fn new() -> Self {
        Self {
            route: None,
            target: None,
            current_step_idx: 0,
            off_route_streak: 0,
            is_simulated: false,
            sim_step_index: 0,
            last_signal: NavigationSignal::default(),
        }
    }

    pub fn current_signal(&self) -> NavigationSignal {
        self.last_signal.clone()
    }

    pub fn active_target(&self) -> Option<RouteTarget> {
        self.target.clone()
    }

    pub fn start_route(
        &mut self,
        target: RouteTarget,
        route: ComputedRoute,
        now_ms: i64,
        tz_offset_sec: i32,
    ) -> NavigationSignal {
        let total_steps = route.steps.len() as u32;
        let total_dist = route.total_distance_meters;
        let total_dur = route.total_duration_seconds;

        // Google Routes returns step 0 as departure straight + step 1 as the first upcoming turn.
        // Display step 0 initially with distance to the end of step 0 (the upcoming maneuver).
        let current_step = route.steps[0].clone();
        let next_step = route.steps.get(1).cloned();

        self.route = Some(route);
        self.target = Some(target.clone());
        self.current_step_idx = 0;
        self.off_route_streak = 0;
        self.is_simulated = false;

        let eta_text = format_eta(now_ms, total_dur, tz_offset_sec);

        self.last_signal = NavigationSignal {
            is_active: true,
            is_simulated: false,
            is_paused: false,
            target: Some(target),
            current_step,
            next_step,
            remaining_distance_meters: total_dist,
            total_distance_meters: total_dist,
            remaining_duration_seconds: total_dur,
            eta_text,
            speed_kmh: 0,
            heading_degrees: 0,
            step_index: 0,
            total_steps,
            gps_locked: false,
            off_route: false,
            timestamp_ms: now_ms,
        };
        self.last_signal.clone()
    }

    pub fn update_gps(&mut self, sample: &GpsSample, tz_offset_sec: i32) -> NavigationSignal {
        let Some(route) = self.route.as_ref() else {
            return self.last_signal.clone();
        };
        if !self.last_signal.is_active || self.is_simulated {
            return self.last_signal.clone();
        }

        let pos = LatLng {
            latitude: sample.latitude,
            longitude: sample.longitude,
        };

        // Check current step and up to 2 upcoming steps to handle rapid turns or missed GPS ticks
        let search_end = (self.current_step_idx + 3).min(route.steps.len());
        let mut best_step = self.current_step_idx;
        let mut best_lateral = f64::MAX;
        let mut best_remaining_in_step = 0.0_f64;

        for idx in self.current_step_idx..search_end {
            let step = &route.steps[idx];
            let (lateral, rem_in_step) = distance_along_polyline(pos, &step.polyline);
            // Bias slightly toward current step to avoid bouncing between crossing streets
            let score = if idx == self.current_step_idx {
                lateral
            } else {
                lateral + 10.0
            };
            if score < best_lateral {
                best_lateral = score;
                best_step = idx;
                best_remaining_in_step = rem_in_step;
            }
        }

        // Advance step if user reached end of current step
        let dist_to_step_end = haversine_meters(pos, route.steps[best_step].end_location);
        if best_step + 1 < route.steps.len()
            && (dist_to_step_end <= STEP_ADVANCE_RADIUS_M || best_remaining_in_step <= 14.0)
        {
            best_step += 1;
            let (_, rem_next) = distance_along_polyline(pos, &route.steps[best_step].polyline);
            best_remaining_in_step = rem_next;
        }
        self.current_step_idx = best_step;

        // Off-route detection
        let actual_lateral = distance_along_polyline(pos, &route.steps[self.current_step_idx].polyline).0;
        let accuracy_allowance = (sample.accuracy_meters as f64).clamp(0.0, 30.0);
        if actual_lateral > OFF_ROUTE_THRESHOLD_M + accuracy_allowance {
            self.off_route_streak = self.off_route_streak.saturating_add(1);
        } else {
            self.off_route_streak = 0;
        }
        let off_route = self.off_route_streak >= OFF_ROUTE_CONFIRM_SAMPLES;

        // Remaining distance and duration across remaining steps
        let step_dist_m = best_remaining_in_step.round().max(0.0) as i32;
        let tail_dist_m: i32 = route.steps[(self.current_step_idx + 1)..]
            .iter()
            .map(|s| s.distance_meters)
            .sum();
        let remaining_total_m = step_dist_m + tail_dist_m;

        let cur_step_orig = &route.steps[self.current_step_idx];
        let step_dur_ratio = if cur_step_orig.distance_meters > 0 {
            (step_dist_m as f64 / cur_step_orig.distance_meters as f64).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let step_rem_sec = (cur_step_orig.duration_seconds as f64 * step_dur_ratio).round() as i32;
        let tail_dur_sec: i32 = route.steps[(self.current_step_idx + 1)..]
            .iter()
            .map(|s| s.duration_seconds)
            .sum();
        let remaining_dur_sec = (step_rem_sec + tail_dur_sec).max(0);

        // Display the upcoming turn maneuver (next step's maneuver) at the remaining distance
        // of the current road segment — matching Google Maps / CarPlay turn-by-turn UX!
        let upcoming = route.steps.get(self.current_step_idx + 1);
        let displayed_step = if let Some(next_turn) = upcoming {
            RouteStep {
                index: next_turn.index,
                maneuver: next_turn.maneuver,
                street_name: next_turn.street_name.clone(),
                distance_meters: step_dist_m,
                duration_seconds: step_rem_sec,
                instruction: next_turn.instruction.clone(),
                start_location: next_turn.start_location,
                end_location: next_turn.end_location,
                polyline: next_turn.polyline.clone(),
            }
        } else {
            RouteStep {
                distance_meters: step_dist_m,
                duration_seconds: step_rem_sec,
                ..cur_step_orig.clone()
            }
        };

        let after_next = route.steps.get(self.current_step_idx + 2).cloned();
        let eta_text = format_eta(sample.timestamp_ms, remaining_dur_sec, tz_offset_sec);

        self.last_signal = NavigationSignal {
            is_active: true,
            is_simulated: false,
            is_paused: false,
            target: self.target.clone(),
            current_step: displayed_step,
            next_step: after_next,
            remaining_distance_meters: remaining_total_m,
            total_distance_meters: route.total_distance_meters.max(remaining_total_m),
            remaining_duration_seconds: remaining_dur_sec,
            eta_text,
            speed_kmh: sample.speed_kmh.max(0),
            heading_degrees: sample.heading_degrees.rem_euclid(360),
            step_index: self.current_step_idx as u32,
            total_steps: route.steps.len() as u32,
            gps_locked: true,
            off_route,
            timestamp_ms: sample.timestamp_ms,
        };
        self.last_signal.clone()
    }

    /// 1-Tap Music HUD Test Mode (replicates BandHUD Android's 5-step Vietnamese test route).
    pub fn start_test_mode(&mut self, now_ms: i64, tz_offset_sec: i32) -> NavigationSignal {
        self.route = None;
        self.is_simulated = true;
        self.sim_step_index = 0;
        self.publish_sim_step(0, now_ms, tz_offset_sec)
    }

    pub fn next_test_step(&mut self, now_ms: i64, tz_offset_sec: i32) -> NavigationSignal {
        let steps = demo_test_steps();
        self.is_simulated = true;
        self.sim_step_index = (self.sim_step_index + 1) % steps.len();
        self.publish_sim_step(self.sim_step_index, now_ms, tz_offset_sec)
    }

    pub fn stop(&mut self, now_ms: i64) -> NavigationSignal {
        self.route = None;
        self.target = None;
        self.current_step_idx = 0;
        self.off_route_streak = 0;
        self.is_simulated = false;
        self.last_signal = NavigationSignal {
            timestamp_ms: now_ms,
            ..NavigationSignal::default()
        };
        self.last_signal.clone()
    }

    fn publish_sim_step(&mut self, idx: usize, now_ms: i64, tz_offset_sec: i32) -> NavigationSignal {
        let steps = demo_test_steps();
        let step = steps[idx].clone();
        let next = steps.get(idx + 1).cloned();
        let total_dist = (steps.len() as i32) * 450;
        let rem_dist = ((steps.len() - idx) as i32) * 450;
        let rem_sec = rem_dist / 10;

        let target = RouteTarget {
            id: "music_hud_test".to_string(),
            title: "Kiểm thử HUD Nhạc".to_string(),
            address: step.street_name.clone(),
            latitude: None,
            longitude: None,
            source_url: String::new(),
            needs_url_expansion: false,
        };
        self.target = Some(target.clone());

        self.last_signal = NavigationSignal {
            is_active: true,
            is_simulated: true,
            is_paused: false,
            target: Some(target),
            current_step: step.clone(),
            next_step: next,
            remaining_distance_meters: rem_dist,
            total_distance_meters: total_dist,
            remaining_duration_seconds: rem_sec,
            eta_text: format_eta(now_ms, rem_sec, tz_offset_sec),
            speed_kmh: if step.maneuver == ManeuverType::Arrive { 0 } else { 36 },
            heading_degrees: 45,
            step_index: idx as u32,
            total_steps: steps.len() as u32,
            gps_locked: false,
            off_route: false,
            timestamp_ms: now_ms,
        };
        self.last_signal.clone()
    }
}

fn demo_test_steps() -> Vec<RouteStep> {
    let zero = LatLng { latitude: 21.0031, longitude: 105.8201 };
    vec![
        RouteStep {
            index: 0,
            maneuver: ManeuverType::TurnRight,
            street_name: "Đường Nguyễn Trãi".to_string(),
            distance_meters: 150,
            duration_seconds: 25,
            instruction: "Rẽ phải vào Đường Nguyễn Trãi".to_string(),
            start_location: zero,
            end_location: zero,
            polyline: vec![zero],
        },
        RouteStep {
            index: 1,
            maneuver: ManeuverType::TurnLeft,
            street_name: "Phố Thái Hà".to_string(),
            distance_meters: 80,
            duration_seconds: 15,
            instruction: "Rẽ trái vào Phố Thái Hà".to_string(),
            start_location: zero,
            end_location: zero,
            polyline: vec![zero],
        },
        RouteStep {
            index: 2,
            maneuver: ManeuverType::Roundabout,
            street_name: "Ngã tư Sở".to_string(),
            distance_meters: 200,
            duration_seconds: 30,
            instruction: "Vào vòng xuyến Ngã tư Sở".to_string(),
            start_location: zero,
            end_location: zero,
            polyline: vec![zero],
        },
        RouteStep {
            index: 3,
            maneuver: ManeuverType::Straight,
            street_name: "Đường Láng".to_string(),
            distance_meters: 450,
            duration_seconds: 45,
            instruction: "Tiếp tục đi thẳng Đường Láng".to_string(),
            start_location: zero,
            end_location: zero,
            polyline: vec![zero],
        },
        RouteStep {
            index: 4,
            maneuver: ManeuverType::Arrive,
            street_name: "Điểm đến mẫu".to_string(),
            distance_meters: 30,
            duration_seconds: 5,
            instruction: "Đã tới đích bên phải".to_string(),
            start_location: zero,
            end_location: zero,
            polyline: vec![zero],
        },
    ]
}

pub fn haversine_meters(a: LatLng, b: LatLng) -> f64 {
    let lat1 = a.latitude.to_radians();
    let lat2 = b.latitude.to_radians();
    let dlat = (b.latitude - a.latitude).to_radians();
    let dlon = (b.longitude - a.longitude).to_radians();
    let sin_lat = (dlat / 2.0).sin();
    let sin_lon = (dlon / 2.0).sin();
    let h = sin_lat * sin_lat + lat1.cos() * lat2.cos() * sin_lon * sin_lon;
    2.0 * EARTH_RADIUS_M * h.sqrt().clamp(0.0, 1.0).asin()
}

/// Returns `(min_lateral_distance_m, remaining_distance_along_polyline_to_end_m)`.
pub fn distance_along_polyline(pos: LatLng, poly: &[LatLng]) -> (f64, f64) {
    if poly.is_empty() {
        return (0.0, 0.0);
    }
    if poly.len() == 1 {
        let d = haversine_meters(pos, poly[0]);
        return (d, d);
    }

    let mut seg_lengths = Vec::with_capacity(poly.len() - 1);
    for pair in poly.windows(2) {
        seg_lengths.push(haversine_meters(pair[0], pair[1]));
    }

    let mut best_lateral = f64::MAX;
    let mut best_remaining = 0.0;

    for (i, pair) in poly.windows(2).enumerate() {
        let (lateral, t) = project_point_to_segment(pos, pair[0], pair[1]);
        if lateral < best_lateral {
            best_lateral = lateral;
            let rem_on_seg = seg_lengths[i] * (1.0 - t);
            let tail: f64 = seg_lengths[(i + 1)..].iter().sum();
            best_remaining = rem_on_seg + tail;
        }
    }
    (best_lateral, best_remaining)
}

/// Local equirectangular projection of `p` onto segment `a -> b`.
/// Returns `(lateral_distance_meters, clamped_t_in_0_1)`.
fn project_point_to_segment(p: LatLng, a: LatLng, b: LatLng) -> (f64, f64) {
    let cos_lat = p.latitude.to_radians().cos().max(0.01);
    let m_per_deg_lat = 111_132.0;
    let m_per_deg_lon = 111_320.0 * cos_lat;

    let ax = (a.longitude - p.longitude) * m_per_deg_lon;
    let ay = (a.latitude - p.latitude) * m_per_deg_lat;
    let bx = (b.longitude - p.longitude) * m_per_deg_lon;
    let by = (b.latitude - p.latitude) * m_per_deg_lat;

    let abx = bx - ax;
    let aby = by - ay;
    let ab_len_sq = abx * abx + aby * aby;
    if ab_len_sq < 1e-6 {
        return ((ax * ax + ay * ay).sqrt(), 0.0);
    }
    // Vector from A to P is (-ax, -ay)
    let t = ((-ax * abx) + (-ay * aby)) / ab_len_sq;
    let t_clamped = t.clamp(0.0, 1.0);
    let cx = ax + abx * t_clamped;
    let cy = ay + aby * t_clamped;
    ((cx * cx + cy * cy).sqrt(), t_clamped)
}

pub fn format_eta(now_ms: i64, remaining_seconds: i32, tz_offset_sec: i32) -> String {
    if now_ms <= 0 || remaining_seconds < 0 {
        return "--:--".to_string();
    }
    let eta_unix_sec = (now_ms / 1000) + (remaining_seconds as i64) + (tz_offset_sec as i64);
    let sec_in_day = eta_unix_sec.rem_euclid(86_400);
    let hours = sec_in_day / 3600;
    let minutes = (sec_in_day % 3600) / 60;
    format!("{:02}:{:02}", hours, minutes)
}
