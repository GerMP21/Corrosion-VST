//! The enums behind the integer parameters (`ExciterType`, `Object`, `PlayMode`,
//! `QualityMode`), and the constructors of the parameters that read out as names,
//! factors or units, or have a taper of their own.

use super::*;

/// Exciter type enumeration for serialization and UI display.
///
/// Maps integer parameter values (1-16) to named exciter models.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub enum ExciterType {
    /// Bow - sliding friction with a roughness ripple
    Bow,
    /// Hand strike - flesh-on-object impact
    HandStrike,
    /// Felt mallet - soft impact with polynomial compression
    FeltMallet,
    /// Hard mallet - rigid impact with Hertzian contact
    HardMallet,
    /// Drumstick - wood tip with micro-bouncing
    Drumstick,
    /// Wire brush - stochastic impulse cluster
    WireBrush,
    /// Metal pipe - bi-directional metal-on-metal
    MetalPipe,
    /// Metal chain - cascading multi-mass impacts
    MetalChain,
    /// Stiff point - nail/awl chatter scrape
    StiffPoint,
    /// Heavy grinding - concrete/sandpaper friction
    HeavyGrinding,
    /// Corrugated drag - stick on ribbed surface
    CorrugatedDrag,
    /// Tension rise - creak/groan mechanics
    TensionRise,
    /// Pneumatic jet - steam/air valve
    PneumaticJet,
    /// Electromagnetic hum - transformer/motor
    ElectromagneticHum,
    /// Tension snap - wire break/gear catch
    TensionSnap,
    /// Particle rain - debris/sand/gravel stream
    ParticleRain,
}

/// Exciter family categorization for envelope selection.
///
/// Each family uses a different envelope type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExciterFamily {
    /// Impact family - uses one-shot AR envelope
    Hit,
    /// Friction family - uses MSEG with looping
    Friction,
    /// Non-traditional family - uses ADSR envelope
    Specialty,
}

impl ExciterType {
    /// Converts integer parameter value to ExciterType enum.
    ///
    /// # Arguments
    /// * `v` - Integer value, 1–16 for the sixteen exciters
    ///
    /// # Returns
    /// The matching variant. Any other value (0, 17, negative numbers, as in
    /// a hand-edited preset) gives `HandStrike`, the default exciter, so one
    /// bad field doesn't reject a whole preset; `out_of_range_exciter_loads_as_hand_strike`
    /// (`tests/preset_roundtrip.rs`) pins this.
    pub fn from_int(v: i32) -> Self {
        match v {
            1 => ExciterType::Bow,
            2 => ExciterType::HandStrike,
            3 => ExciterType::FeltMallet,
            4 => ExciterType::HardMallet,
            5 => ExciterType::Drumstick,
            6 => ExciterType::WireBrush,
            7 => ExciterType::MetalPipe,
            8 => ExciterType::MetalChain,
            9 => ExciterType::StiffPoint,
            10 => ExciterType::HeavyGrinding,
            11 => ExciterType::CorrugatedDrag,
            12 => ExciterType::TensionRise,
            13 => ExciterType::PneumaticJet,
            14 => ExciterType::ElectromagneticHum,
            15 => ExciterType::TensionSnap,
            16 => ExciterType::ParticleRain,
            _ => ExciterType::HandStrike,
        }
    }

    /// Returns human-readable name for UI display.
    ///
    /// # Returns
    /// Static string slice with display name
    pub fn name(self) -> &'static str {
        match self {
            ExciterType::Bow => "Bow",
            ExciterType::HandStrike => "Hand Strike",
            ExciterType::FeltMallet => "Felt Mallet",
            ExciterType::HardMallet => "Hard Mallet",
            ExciterType::Drumstick => "Drumstick",
            ExciterType::WireBrush => "Wire Brush",
            ExciterType::MetalPipe => "Metal Pipe",
            ExciterType::MetalChain => "Metal Chain",
            ExciterType::StiffPoint => "Stiff Point Scrape",
            ExciterType::HeavyGrinding => "Heavy Grinding",
            ExciterType::CorrugatedDrag => "Corrugated Drag",
            ExciterType::TensionRise => "Tension Rise",
            ExciterType::PneumaticJet => "Pneumatic Jet",
            ExciterType::ElectromagneticHum => "Electromagnetic Hum",
            ExciterType::TensionSnap => "Tension Snap",
            ExciterType::ParticleRain => "Particle Rain",
        }
    }

    /// Returns the family category for envelope selection.
    ///
    /// # Returns
    /// ExciterFamily enum determining which envelope type to use
    pub fn family(self) -> ExciterFamily {
        match self {
            ExciterType::HandStrike
            | ExciterType::FeltMallet
            | ExciterType::HardMallet
            | ExciterType::Drumstick
            | ExciterType::WireBrush
            | ExciterType::MetalPipe
            | ExciterType::MetalChain => ExciterFamily::Hit,
            ExciterType::Bow
            | ExciterType::StiffPoint
            | ExciterType::HeavyGrinding
            | ExciterType::CorrugatedDrag
            | ExciterType::TensionRise => ExciterFamily::Friction,
            ExciterType::PneumaticJet
            | ExciterType::ElectromagneticHum
            | ExciterType::TensionSnap
            | ExciterType::ParticleRain => ExciterFamily::Specialty,
        }
    }

    /// Converts ExciterType to integer for parameter storage.
    ///
    /// # Returns
    /// Integer value, 1–16, for serialization
    pub fn to_int(self) -> i32 {
        match self {
            ExciterType::Bow => 1,
            ExciterType::HandStrike => 2,
            ExciterType::FeltMallet => 3,
            ExciterType::HardMallet => 4,
            ExciterType::Drumstick => 5,
            ExciterType::WireBrush => 6,
            ExciterType::MetalPipe => 7,
            ExciterType::MetalChain => 8,
            ExciterType::StiffPoint => 9,
            ExciterType::HeavyGrinding => 10,
            ExciterType::CorrugatedDrag => 11,
            ExciterType::TensionRise => 12,
            ExciterType::PneumaticJet => 13,
            ExciterType::ElectromagneticHum => 14,
            ExciterType::TensionSnap => 15,
            ExciterType::ParticleRain => 16,
        }
    }
}

/// Parse `text` as either a plain parameter value or, when it ends with
/// `suffix` (or starts with `prefix`), as the displayed factor converted back
/// by `from_factor`.
fn parse_factor_text(
    text: &str,
    prefix: &[&str],
    suffix: &str,
    from_factor: fn(f32) -> f32,
) -> Option<f32> {
    let text = text.trim();
    let lower = text.to_ascii_lowercase();
    if !suffix.is_empty() && lower.ends_with(&suffix.to_ascii_lowercase()) {
        let number = text[..text.len() - suffix.len()].trim();
        return number.parse::<f32>().ok().map(from_factor);
    }
    for p in prefix {
        if let Some(number) = text.strip_prefix(p) {
            return number.trim().parse::<f32>().ok().map(from_factor);
        }
    }
    text.parse::<f32>().ok()
}

/// The global Pressure: a trim on every exciter's force, from −12 dB at 0
/// through 0 dB at its default 0.5 to +12 dB at 1, live on held notes. Its
/// value is shown in dB; typing "6 dB" or a plain 0–1 value both work
/// (`h06-wire-global-exciter-controls`).
pub fn exciter_pressure_param(default: f32) -> FloatParam {
    FloatParam::new(
        "Pressure",
        default,
        FloatRange::Linear { min: 0.0, max: 1.0 },
    )
    .with_value_to_string(Arc::new(|value| {
        let db = 20.0 * crate::voice::pressure_factor(value).log10();
        // Round first, so a value just under 0 dB shows "+0.0", not "-0.0".
        let db = (db * 10.0).round() / 10.0 + 0.0;
        format!("{db:+.1} dB")
    }))
    .with_string_to_value(Arc::new(|string| {
        parse_factor_text(string, &[], "dB", |db| {
            (0.5 + (db / 20.0) * std::f32::consts::LOG2_10 / 4.0).clamp(0.0, 1.0)
        })
    }))
}

/// The global Speed: a multiplier on every motion speed (and divisor on
/// every spread), ×0.5 at 0, ×1 at its default 0.5 and ×2 at 1, applied at
/// note-on. Its value is shown as the multiplier; typing "×1.5", "x1.5" or a
/// plain 0–1 value all work.
pub fn exciter_speed_param(default: f32) -> FloatParam {
    FloatParam::new("Speed", default, FloatRange::Linear { min: 0.0, max: 1.0 })
        .with_value_to_string(Arc::new(|value| {
            format!("×{:.2}", crate::voice::speed_factor(value))
        }))
        .with_string_to_value(Arc::new(|string| {
            parse_factor_text(string, &["×", "x", "X"], "", |factor| {
                (0.5 + factor.max(f32::MIN_POSITIVE).log2() / 2.0).clamp(0.0, 1.0)
            })
        }))
}

/// The global Roughness: a multiplier on every grit and randomness amount,
/// ×0 at 0, ×1 at its default 0.3 and ×3.33 at 1, applied at note-on. Its
/// value is shown as the multiplier; typing "×2", "x2" or a plain 0–1 value
/// all work.
pub fn exciter_roughness_param(default: f32) -> FloatParam {
    FloatParam::new(
        "Roughness",
        default,
        FloatRange::Linear { min: 0.0, max: 1.0 },
    )
    .with_value_to_string(Arc::new(|value| {
        format!("×{:.2}", crate::voice::roughness_factor(value))
    }))
    .with_string_to_value(Arc::new(|string| {
        parse_factor_text(string, &["×", "x", "X"], "", |factor| {
            (factor * 0.3).clamp(0.0, 1.0)
        })
    }))
}

/// The position wander's rate: 0.1–5 Hz, default 0.1, skewed so the slow
/// rates get more knob travel (`h09-route-envelope-to-strike-position`).
pub fn position_wander_rate_param(default: f32) -> FloatParam {
    FloatParam::new(
        "Wander Rate",
        default,
        FloatRange::Skewed {
            min: 0.1,
            max: 5.0,
            factor: FloatRange::skew_factor(-1.5),
        },
    )
    .with_unit(" Hz")
    .with_value_to_string(formatters::v2s_f32_rounded(2))
}

/// The tempo-sync parameter: Off by default, so Delay Time works out of the
/// box. Its value is shown as "Off" or the division the echo plays, from
/// `sync_division`, and typing a division name selects the middle of its
/// band (`h03-default-tempo-sync-off`).
pub fn sync_rate_param(default: f32) -> FloatParam {
    FloatParam::new(
        "Sync Rate",
        default,
        FloatRange::Linear { min: 0.0, max: 1.0 },
    )
    .with_value_to_string(Arc::new(|value| match sync_division(value) {
        None => "Off".to_string(),
        Some(index) => SYNC_DIVISIONS[index].1.to_string(),
    }))
    .with_string_to_value(Arc::new(|string| {
        let text = string.trim();
        if text.eq_ignore_ascii_case("off") {
            return Some(0.0);
        }
        let bands = SYNC_DIVISIONS.len() as f32;
        SYNC_DIVISIONS
            .iter()
            .position(|(_, name)| name.eq_ignore_ascii_case(text))
            .map(|index| SYNC_OFF_BELOW + (index as f32 + 0.5) / bands * (1.0 - SYNC_OFF_BELOW))
    }))
}

/// `sync_rate` values below this are Off: the echo free-runs on Delay Time.
pub const SYNC_OFF_BELOW: f32 = 0.05;

/// Tempo-sync divisions in beats (1/4 note = 1 beat) and their display
/// names, ascending, so a higher `sync_rate` picks a longer delay.
pub const SYNC_DIVISIONS: [(f32, &str); 6] = [
    (0.25, "1/16"),
    (0.5, "1/8"),
    (1.0, "1/4"),
    (2.0, "1/2"),
    (4.0, "1/1"),
    (8.0, "2/1"),
];

/// The `SYNC_DIVISIONS` index `sync_rate` selects, or `None` when sync is
/// Off. Above the Off region the range is split into six equal bands. The
/// echo's tempo mapping and the parameter's display both use this, so the
/// display always names the division the echo plays
/// (`h03-default-tempo-sync-off`).
pub fn sync_division(sync_rate: f32) -> Option<usize> {
    if sync_rate < SYNC_OFF_BELOW {
        return None;
    }
    let normalized = ((sync_rate - SYNC_OFF_BELOW) / (1.0 - SYNC_OFF_BELOW)).clamp(0.0, 1.0);
    let index = (normalized * SYNC_DIVISIONS.len() as f32) as usize;
    Some(index.min(SYNC_DIVISIONS.len() - 1))
}

/// Creates an IntParam for exciter selection with name display and parsing.
///
/// # Arguments
/// * `default` - Default exciter type index (1-16)
///
/// # Returns
/// Configured IntParam with value-to-string and string-to-value conversions
pub fn exciter_param(default: i32) -> IntParam {
    let default = ExciterType::from_int(default).to_int();

    IntParam::new("Exciter", default, IntRange::Linear { min: 1, max: 16 })
        .with_value_to_string(Arc::new(|value| {
            ExciterType::from_int(value).name().to_string()
        }))
        .with_string_to_value(Arc::new(|string| {
            let normalized = string.trim();
            exciter_model_items()
                .iter()
                .find(|(_, name)| name.eq_ignore_ascii_case(normalized))
                .map(|(value, _)| *value)
        }))
}

pub fn exciter_model_items() -> &'static [(i32, &'static str)] {
    &[
        (2, "Hand Strike"),
        (3, "Felt Mallet"),
        (4, "Hard Mallet"),
        (5, "Drumstick"),
        (6, "Wire Brush"),
        (7, "Metal Pipe"),
        (8, "Metal Chain"),
        (1, "Bow"),
        (9, "Stiff Point Scrape"),
        (10, "Heavy Grinding"),
        (11, "Corrugated Drag"),
        (12, "Tension Rise"),
        (13, "Pneumatic Jet"),
        (14, "Electromagnetic Hum"),
        (15, "Tension Snap"),
        (16, "Particle Rain"),
    ]
}

/// Quality mode enumeration for CPU/quality tradeoff.
///
/// Every mode runs the full post chain; modes change only the clipper's
/// oversampling (1×/4×/8×/16×) and the per-voice modal density
/// (0.5×/1×/1.5×/2× the object's base mode count).
///
/// - **Eco**: No oversampling, half modal density
/// - **Normal**: Balanced quality (default, matches pre-quality-mode behavior)
/// - **High**: 8× oversampling, 1.5× modal density
/// - **Render**: Maximum quality, may be too expensive for live use
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub enum QualityMode {
    Eco,
    Normal,
    High,
    Render,
}

impl QualityMode {
    pub fn from_int(v: i32) -> Self {
        match v {
            0 => QualityMode::Eco,
            1 => QualityMode::Normal,
            2 => QualityMode::High,
            3 => QualityMode::Render,
            _ => QualityMode::Normal,
        }
    }

    pub fn to_int(self) -> i32 {
        match self {
            QualityMode::Eco => 0,
            QualityMode::Normal => 1,
            QualityMode::High => 2,
            QualityMode::Render => 3,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            QualityMode::Eco => "Eco",
            QualityMode::Normal => "Normal",
            QualityMode::High => "High",
            QualityMode::Render => "Render",
        }
    }
}

/// Play mode for the voice layer (PRD §9.2–9.3).
///
/// - **Tonal** — Default. The note picks the pitch; the global `object` param
///   picks the resonator family.
/// - **Kit** — Per-key kit (`per-key-kits`): each key plays its own pad, a
///   whole stored voice setup with its own tune and level; keys without a
///   pad are silent (see `crate::kit`).
/// - **Drone** — Sustained mode (PRD §9.3). Forces the MSEG loop on
///   (decay→sustain) at note-on so friction voices ring indefinitely until
///   note-off. Hit-style exciter families keep their one-shot envelope so
///   they aren't silently neutered; explicit drone of those families is
///   tracked as a future expansion.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub enum PlayMode {
    Tonal,
    Kit,
    Drone,
}

impl PlayMode {
    pub fn from_int(v: i32) -> Self {
        match v {
            0 => PlayMode::Tonal,
            1 => PlayMode::Kit,
            2 => PlayMode::Drone,
            _ => PlayMode::Tonal,
        }
    }

    pub fn to_int(self) -> i32 {
        match self {
            PlayMode::Tonal => 0,
            PlayMode::Kit => 1,
            PlayMode::Drone => 2,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            PlayMode::Tonal => "Tonal",
            PlayMode::Kit => "Kit",
            PlayMode::Drone => "Drone",
        }
    }
}

/// Resonator object type enumeration.
///
/// Each object has distinct modal characteristics based on physical geometry:
/// - **Pipe**: Cylindrical resonator with longitudinal modes
/// - **Plate**: 2D surface with complex modal density
/// - **Tank**: Volumetric resonator with helmholtz modes
/// - **Chain**: 1D linked segments
/// - **IBeam**: Structural beam with bending/torsional modes
/// - **TautCable**: String-like with harmonic overtones
/// - **CoilSpring**: Helical spring with non-harmonic modes
/// - **SheetMetal**: Thin plate with high modal density
/// - **IndustrialCog**: Rotating object with cyclic modes
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub enum Object {
    /// Cylindrical pipe resonator
    Pipe,
    /// Rectangular plate resonator
    Plate,
    /// Enclosed tank/volume
    Tank,
    /// Hanging chain segments
    Chain,
    /// Structural I-beam
    IBeam,
    /// Tensioned cable/string
    TautCable,
    /// Helical coil spring
    CoilSpring,
    /// Thin sheet metal panel
    SheetMetal,
    /// Industrial gear/cog
    IndustrialCog,
}

impl Object {
    /// Converts integer parameter value to Object enum.
    ///
    /// # Arguments
    /// * `v` - Integer value (0-8)
    ///
    /// # Returns
    /// Corresponding Object variant, defaulting to Pipe for invalid values
    pub fn from_int(v: i32) -> Self {
        match v {
            0 => Object::Pipe,
            1 => Object::Plate,
            2 => Object::Tank,
            3 => Object::Chain,
            4 => Object::IBeam,
            5 => Object::TautCable,
            6 => Object::CoilSpring,
            7 => Object::SheetMetal,
            8 => Object::IndustrialCog,
            _ => Object::Pipe,
        }
    }

    /// Returns human-readable name for UI display.
    ///
    /// # Returns
    /// Static string slice with display name
    pub fn name(self) -> &'static str {
        match self {
            Object::Pipe => "Pipe",
            Object::Plate => "Plate",
            Object::Tank => "Tank",
            Object::Chain => "Chain",
            Object::IBeam => "I-Beam",
            Object::TautCable => "Taut Cable",
            Object::CoilSpring => "Coil Spring",
            Object::SheetMetal => "Sheet Metal",
            Object::IndustrialCog => "Industrial Cog",
        }
    }

    /// Converts Object to integer for parameter storage.
    ///
    /// # Returns
    /// Integer value (0-8) for serialization
    pub fn to_int(self) -> i32 {
        match self {
            Object::Pipe => 0,
            Object::Plate => 1,
            Object::Tank => 2,
            Object::Chain => 3,
            Object::IBeam => 4,
            Object::TautCable => 5,
            Object::CoilSpring => 6,
            Object::SheetMetal => 7,
            Object::IndustrialCog => 8,
        }
    }
}

/// Creates an IntParam for object selection with name display and parsing.
///
/// # Arguments
/// * `default` - Default object index (0-8)
///
/// # Returns
/// Configured IntParam with value-to-string and string-to-value conversions
pub fn object_param(default: i32) -> IntParam {
    IntParam::new("Object", default, IntRange::Linear { min: 0, max: 8 })
        .with_value_to_string(Arc::new(|value| Object::from_int(value).name().to_string()))
        .with_string_to_value(Arc::new(|string| {
            let normalized = string.trim();
            [
                Object::Pipe,
                Object::Plate,
                Object::Tank,
                Object::Chain,
                Object::IBeam,
                Object::TautCable,
                Object::CoilSpring,
                Object::SheetMetal,
                Object::IndustrialCog,
            ]
            .into_iter()
            .find(|object| object.name().eq_ignore_ascii_case(normalized))
            .map(Object::to_int)
        }))
}

/// Test-only helper that constructs a plain `FloatParam` with linear range.
///
/// Used by integration tests to swap an existing macro / scalar field on a
/// shared `Arc<CorrosionParams>` (`Arc::get_mut` + field replacement) without
/// needing to mint the entire struct from scratch.
#[cfg(test)]
pub fn float_param_for_test(name: &'static str, value: f32, min: f32, max: f32) -> FloatParam {
    FloatParam::new(name, value, FloatRange::Linear { min, max })
}

/// Default Onset Level: the level the old shared Onset knob gave at its
/// default (0.01 s, clamped to 0–1), so the default patch is unchanged
/// (`m01-m04-m05-clarify-parameters`).
pub const DEFAULT_MSEG_ONSET_LEVEL: f32 = 0.01;

/// Build the friction MSEG's Onset Level `FloatParam` (0–1), shared by the
/// live parameters and `Preset::into_params`.
pub fn mseg_onset_level_param(value: f32) -> FloatParam {
    FloatParam::new(
        "Onset Level",
        value.clamp(0.0, 1.0),
        FloatRange::Linear { min: 0.0, max: 1.0 },
    )
}

/// Build the Output `FloatParam`, shared by the live parameters and
/// `Preset::into_params`. The stored value is the linear gain (0 to +40 dB),
/// so presets and projects keep their level; it's shown and typed in dB, and
/// the gain-skewed taper puts −10 dB at the middle of the travel, 0 dB at
/// about 57 % and −20 to +6 dB across about 19 %
/// (`m01-m04-m05-clarify-parameters`, M5).
pub fn output_param(gain: f32) -> FloatParam {
    let max = util::db_to_gain(40.0);
    FloatParam::new(
        "Output",
        gain.clamp(0.0, max),
        FloatRange::Skewed {
            min: 0.0,
            max,
            factor: FloatRange::gain_skew_factor(-60.0, 40.0),
        },
    )
    .with_unit(" dB")
    .with_value_to_string(formatters::v2s_f32_gain_to_db(2))
    .with_string_to_value(formatters::s2v_f32_gain_to_db())
}

/// Default Diode Asymmetry for new instances: the negative limit 1.5 dB
/// under the positive one (`add-asymmetric-diode-stage`).
pub const DEFAULT_DIODE_ASYMMETRY: f32 = 0.25;

/// Build the Diode Asymmetry `FloatParam` (0–1), shared by the live
/// parameters and `Preset::into_params`.
pub fn diode_asymmetry_param(value: f32) -> FloatParam {
    FloatParam::new(
        "Diode Asymmetry",
        value.clamp(0.0, 1.0),
        FloatRange::Linear { min: 0.0, max: 1.0 },
    )
}

/// Build the limiter-mode `IntParam` with mappings for Hard / Lookahead.
pub fn limiter_mode_param(default: i32) -> IntParam {
    IntParam::new("Limiter Mode", default, IntRange::Linear { min: 0, max: 1 })
        .with_value_to_string(Arc::new(|value| match value {
            0 => "Hard".to_string(),
            1 => "Lookahead".to_string(),
            _ => "Hard".to_string(),
        }))
        .with_string_to_value(Arc::new(|string| match string.trim() {
            s if s.eq_ignore_ascii_case("hard") => Some(0),
            s if s.eq_ignore_ascii_case("lookahead") => Some(1),
            _ => None,
        }))
}

/// Build the play-mode `IntParam` with mappings for Tonal/Kit/Drone.
pub fn play_mode_param(default: i32) -> IntParam {
    IntParam::new("Note Mode", default, IntRange::Linear { min: 0, max: 2 })
        .with_value_to_string(Arc::new(|value| {
            PlayMode::from_int(value).name().to_string()
        }))
        .with_string_to_value(Arc::new(|string| {
            let normalized = string.trim();
            [PlayMode::Tonal, PlayMode::Kit, PlayMode::Drone]
                .into_iter()
                .find(|mode| mode.name().eq_ignore_ascii_case(normalized))
                .map(PlayMode::to_int)
        }))
}

pub fn quality_mode_param(default: i32) -> IntParam {
    IntParam::new("Quality Mode", default, IntRange::Linear { min: 0, max: 3 })
        .with_value_to_string(Arc::new(|value| {
            QualityMode::from_int(value).name().to_string()
        }))
        .with_string_to_value(Arc::new(|string| {
            let normalized = string.trim();
            [
                QualityMode::Eco,
                QualityMode::Normal,
                QualityMode::High,
                QualityMode::Render,
            ]
            .into_iter()
            .find(|mode| mode.name().eq_ignore_ascii_case(normalized))
            .map(QualityMode::to_int)
        }))
}
