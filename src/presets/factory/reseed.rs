//! What the seeder does with a preset that already has a stored draw and
//! level (`make-preset-seeder-reproducible`).
//!
//! Each platform's libm rounds `sin`, `exp` and `tanh` its own way, so a
//! fresh measurement never equals the stored level exactly, and a chaotic
//! preset can miss it by more. The stored draw and level stay unless the
//! preset really moved, so a reseed on an unchanged engine changes nothing.
//! The decisions here take measurements and render nothing.

use super::MAX_LEVEL_INSTABILITY_DB;

/// How far (dB) a stored level may sit from what the leveller would set now.
/// Too small to hear, and well over what rounding causes.
pub const LEVEL_BAND_DB: f32 = 0.1;

/// The measurements of a preset at its stored draw.
#[derive(Clone, Debug)]
pub struct Measured {
    /// The stored level less the level the leveller would set now, in dB.
    pub off_db: f32,
    /// How much the level moves under tiny parameter changes, in dB
    /// ([`super::level_instability_db`]).
    pub instability_db: f32,
    /// The quality floor at the stored level.
    pub stored: Result<(), String>,
    /// The quality floor at the level the leveller would set now.
    pub relevelled: Result<(), String>,
}

/// What to do with a preset, and why.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    Keep,
    Relevel(String),
    Redraw(String),
}

/// The distance (dB) from the leveller's choice within which a stored level
/// is kept: [`LEVEL_BAND_DB`] plus the preset's own instability, up to
/// [`MAX_LEVEL_INSTABILITY_DB`].
pub fn level_band_db(instability_db: f32) -> f32 {
    (LEVEL_BAND_DB + instability_db).min(MAX_LEVEL_INSTABILITY_DB)
}

/// Decide for a preset with a stored draw. A stored draw is never replaced
/// for being on a knife edge: it already ships, and platforms disagree on
/// which presets are ([`knife_edge_warning`] names it instead).
pub fn plan(measured: &Measured, redraw_requested: bool) -> Action {
    if redraw_requested {
        return Action::Redraw("asked for".into());
    }
    let moved = if let Err(why) = &measured.stored {
        why.clone()
    } else if measured.off_db.abs() <= level_band_db(measured.instability_db) {
        return Action::Keep;
    } else {
        format!("its level moved {:+.2} dB", measured.off_db)
    };
    match &measured.relevelled {
        Ok(()) => Action::Relevel(moved),
        Err(why) => Action::Redraw(why.clone()),
    }
}

/// A warning for a preset whose level a platform's rounding can tip.
pub fn knife_edge_warning(instability_db: f32) -> Option<String> {
    (instability_db > MAX_LEVEL_INSTABILITY_DB).then(|| {
        format!(
            "its level moves {instability_db:.1} dB under tiny parameter changes \
             (over {MAX_LEVEL_INSTABILITY_DB} dB)"
        )
    })
}

/// The seed tries to go through when a preset is re-drawn, in order: those
/// after the stored one, then those before it.
pub fn redraw_order(stored: Option<u32>, tries: u32) -> Vec<u32> {
    match stored {
        Some(stored) => (stored + 1..tries).chain(0..stored.min(tries)).collect(),
        None => (0..tries).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn measured(off_db: f32, instability_db: f32) -> Measured {
        Measured {
            off_db,
            instability_db,
            stored: Ok(()),
            relevelled: Ok(()),
        }
    }

    #[test]
    fn a_level_within_the_band_is_kept() {
        for off in [0.0, 0.004, -0.09, 0.1] {
            assert_eq!(plan(&measured(off, 0.0), false), Action::Keep, "{off}");
        }
    }

    #[test]
    fn a_level_past_the_band_is_relevelled() {
        for off in [0.13, -1.0] {
            let action = plan(&measured(off, 0.02), false);
            assert!(matches!(action, Action::Relevel(_)), "{off}: {action:?}");
        }
    }

    #[test]
    fn a_chaotic_preset_has_a_wider_band_up_to_the_limit() {
        assert_eq!(plan(&measured(0.64, 0.7), false), Action::Keep);
        // Measured on gnu against the committed bank: both only just past the
        // larger of the band and the instability, and both still.
        assert_eq!(plan(&measured(0.639, 0.620), false), Action::Keep);
        assert_eq!(plan(&measured(-0.114, 0.049), false), Action::Keep);
        assert_eq!(plan(&measured(1.9, 9.0), false), Action::Keep);
        let past = plan(&measured(2.1, 9.0), false);
        assert!(matches!(past, Action::Relevel(_)), "{past:?}");
    }

    #[test]
    fn a_knife_edge_only_warns() {
        let edge = measured(0.05, 3.1);
        assert_eq!(plan(&edge, false), Action::Keep);
        assert!(knife_edge_warning(edge.instability_db).is_some());
        assert!(knife_edge_warning(1.9).is_none());
    }

    #[test]
    fn a_stored_level_off_the_floor_is_relevelled() {
        let mut off_floor = measured(0.05, 0.0);
        off_floor.stored = Err("too hot".into());
        assert_eq!(plan(&off_floor, false), Action::Relevel("too hot".into()));
    }

    #[test]
    fn a_draw_no_level_can_save_is_redrawn() {
        let mut lost = measured(3.0, 0.0);
        lost.stored = Err("too quiet".into());
        lost.relevelled = Err("still too quiet".into());
        assert_eq!(plan(&lost, false), Action::Redraw("still too quiet".into()));
    }

    #[test]
    fn a_draw_asked_for_by_name_is_redrawn() {
        let action = plan(&measured(0.0, 0.0), true);
        assert!(matches!(action, Action::Redraw(_)), "{action:?}");
    }

    #[test]
    fn a_redraw_tries_the_others_starting_after_the_stored_one() {
        assert_eq!(redraw_order(Some(1), 4), [2, 3, 0]);
        assert_eq!(redraw_order(Some(3), 4), [0, 1, 2]);
        assert_eq!(redraw_order(None, 3), [0, 1, 2]);
    }
}
