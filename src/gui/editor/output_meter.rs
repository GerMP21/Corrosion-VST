//! The output level meter: two bars beside the header's OUTPUT fader
//! (`output-meter-and-fader-taper`). They show the peak level leaving the
//! plugin and turn red while the output limiter cuts.

use super::*;
use crate::dsp::{OutputLevels, OutputMeter};

/// The bottom of the bars, in dBFS; the top is 0.
const METER_FLOOR_DB: f32 = -60.0;
/// How fast the bars and their red fall back, as the diode dot does.
const METER_RELEASE_DB_PER_SECOND: f32 = 20.0;
/// Up to this much over the ceiling, the bars stay yellow.
const LIMITER_REST_DB: f32 = 0.1;
/// This far over the ceiling the bars are fully red.
const LIMITER_FULL_DB: f32 = 6.0;
/// How far from yellow to red the bars go as soon as the limiter cuts, so
/// that a small cut already reads as one.
const LIMITER_FIRST_TINT: f32 = 0.4;

/// Width of one bar, and its gap to the fader's track, as shares of the
/// editor width.
const METER_BAR_WIDTH: f32 = 0.0046296296;
const METER_BAR_GAP: f32 = 0.0037037036;

/// The meter as the editor shows it.
pub(super) struct OutputMeterView {
    meter: Arc<OutputMeter>,
    /// What the bars show (left, right), in dBFS from `METER_FLOOR_DB` to 0.
    shown_db: [f32; 2],
    /// How far over the ceiling the red shows, up to `LIMITER_FULL_DB`.
    over_db: f32,
    /// The editor time of the last `advance`.
    time: Option<f64>,
}

impl OutputMeterView {
    pub(super) fn new(meter: Arc<OutputMeter>) -> Self {
        Self {
            meter,
            shown_db: [METER_FLOOR_DB; 2],
            over_db: 0.0,
            time: None,
        }
    }

    /// Starts empty: drops what was published and shown before the window
    /// opened.
    // The web editor never closes.
    #[cfg_attr(not(any(feature = "gui", test)), allow(dead_code))]
    pub(super) fn reopened(&mut self) {
        self.meter.take();
        *self = Self::new(self.meter.clone());
    }

    /// Takes the levels published since the last frame: the bars and the red
    /// rise at once and fall at `METER_RELEASE_DB_PER_SECOND`. `now` is the
    /// editor time in seconds.
    fn advance(&mut self, now: f64) {
        let OutputLevels {
            left,
            right,
            over_ceiling_db,
        } = self.meter.take();
        let elapsed = self.time.map_or(0.0, |previous| (now - previous).max(0.0)) as f32;
        self.time = Some(now);
        let fall = METER_RELEASE_DB_PER_SECOND * elapsed;
        for (shown, level) in self.shown_db.iter_mut().zip([left, right]) {
            let fresh = 20.0 * level.max(1e-6).log10();
            *shown = fresh.max(*shown - fall).clamp(METER_FLOOR_DB, 0.0);
        }
        self.over_db = over_ceiling_db
            .min(LIMITER_FULL_DB)
            .max(self.over_db - fall)
            .max(0.0);
    }

    /// Whether the bars still have to fall.
    fn is_moving(&self) -> bool {
        self.over_db > LIMITER_REST_DB || self.shown_db.iter().any(|db| *db > METER_FLOOR_DB)
    }

    /// Draws the bars on both sides of the OUTPUT fader's `track`, and asks
    /// for another frame while they have to fall.
    pub(super) fn show(&mut self, ui: &egui::Ui, track: egui::Rect, scale: f32) {
        self.advance(ui.input(|input| input.time));
        if self.is_moving() {
            ui.ctx().request_repaint();
        }
        let width = width_pct(scale, METER_BAR_WIDTH);
        let gap = width_pct(scale, METER_BAR_GAP);
        let colour = bar_colour(self.over_db);
        for (db, left) in [
            (self.shown_db[0], track.min.x - gap - width),
            (self.shown_db[1], track.max.x + gap),
        ] {
            let slot = egui::Rect::from_min_max(
                egui::pos2(left, track.min.y),
                egui::pos2(left + width, track.max.y),
            );
            ui.painter().rect_filled(slot, 0.0, RECESSED_BG);
            ui.painter().rect_stroke(
                slot,
                0.0,
                egui::Stroke::new(1.0_f32, CONCRETE),
                egui::StrokeKind::Outside,
            );
            let share = 1.0 - db / METER_FLOOR_DB;
            if share > 0.0 {
                let top = slot.max.y - share * slot.height();
                ui.painter().rect_filled(
                    egui::Rect::from_min_max(egui::pos2(slot.min.x, top), slot.max),
                    0.0,
                    colour,
                );
            }
        }
    }
}

/// The bars' colour with the signal entering the limiter `over_db` over its
/// ceiling: yellow up to 0.1 dB, then towards `DANGER_RED`, full at 6 dB.
fn bar_colour(over_db: f32) -> egui::Color32 {
    if over_db <= LIMITER_REST_DB {
        return SAFETY_YELLOW;
    }
    let t = ((over_db - LIMITER_REST_DB) / (LIMITER_FULL_DB - LIMITER_REST_DB)).min(1.0);
    SAFETY_YELLOW.lerp_to_gamma(
        DANGER_RED,
        LIMITER_FIRST_TINT + (1.0 - LIMITER_FIRST_TINT) * t,
    )
}
