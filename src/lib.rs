//! # Corrosion - Industrial Physical Modeling Synthesizer
//!
//! This is the root module of the Corrosion VST plugin, an industrial physical modeling
//! synthesizer built using the nih_plug framework. The plugin implements a modal synthesis
//! engine with 16 different exciter types, 9 resonator objects, and comprehensive
//! post-processing effects.
//!
//! ## Architecture Overview
//!
//! The plugin follows a modular architecture with clear separation of concerns:
//!
//! ```text
//! ┌─────────────────────────────────────────────────────────────┐
//! │                        lib.rs (This File)                   │
//! │  ┌─────────────┐  ┌─────────────┐  ┌─────────────────────┐  │
//! │  │   params    │  │    voice    │  │         dsp         │  │
//! │  │  (Params)   │  │  (Voices)   │  │ (Exciters/Resonator)│  │
//! │  └─────────────┘  └─────────────┘  └─────────────────────┘  │
//! │         │                │                    │              │
//! │         ▼                ▼                    ▼              │
//! │  ┌────────────────────────────────────────────────────────┐ │
//! │  │              PostProcessingChain                       │ │
//! │  │  (Filter → Drive → Body → Spread → Space → Clipper)  │ │
//! │  └────────────────────────────────────────────────────────┘ │
//! └─────────────────────────────────────────────────────────────┘
//! ```
//!
//! ## Module Relationships
//!
//! - **`dsp`** - Digital Signal Processing core: exciters, resonators, transforms, effects
//! - **`voice`** - Voice management: polyphony, voice stealing, per-note state
//! - **`params`** - Parameter definitions and host communication
//! - **`gui`** - Optional egui-based editor (feature-gated)
//! - **`presets`** - Preset serialization/deserialization
//! - **`offline`** - Offline rendering and batch processing utilities
//! - **`randomizer`** - Parameter randomization utilities
//!
//! ## Audio Signal Flow
//!
//! 1. **MIDI Input** → Note events trigger voice allocation in `VoiceManager`
//! 2. **Excitation** → Selected exciter model generates force
//! 3. **Resonator** → Modal resonator filters excitation into pitched sound
//! 4. **Voice Mixing** → Active voices are summed with polyphony limit
//! 5. **Post-Processing** → Global effects chain processes mixed output
//! 6. **Output** → Final stereo pair with limiting
//!
//! ## Real-Time Constraints
//!
//! This plugin is designed for real-time audio processing:
//! - No heap allocations in the audio callback (`process()`)
//! - Lock-free voice management
//! - Sample-accurate MIDI event handling
//! - Denormal number protection

/// Digital Signal Processing module - contains all audio algorithms
pub mod dsp;

/// GUI module - optional egui-based editor interface
pub mod gui;

/// The user guide's data, exported from the plugin (`add-user-guide`)
pub mod guide;

/// Offline rendering module - batch processing and export utilities
pub mod offline;

/// Notes played from the editor keyboard, shared with the audio thread
pub mod gui_notes;

/// Per-key kit pads (`per-key-kits`).
pub mod kit;

/// Parameter definitions - host-facing parameter interface
mod params;

/// Preset management - serialization and preset bank handling
pub mod presets;

/// Parameter randomization - creative variation generation
pub mod randomizer;

/// Voice management - polyphony, voice allocation, per-note processing
pub mod voice;

/// The browser build's engine (`add-web-app`). Needs NIH-plug's parameter
/// setters, which only the web workspace's patched copy makes public.
#[cfg(feature = "web-host")]
pub mod web;

// External dependencies
use std::num::NonZeroU32;
use std::sync::Arc;

// nih_plug framework for VST/CLAP plugin hosting
use nih_plug::prelude::*;

// Internal imports
use voice::{VoiceControls, VoiceManager};

// Public re-exports for convenience
pub use params::{CorrosionParams, Object, PlayMode, QualityMode};
pub use presets::Preset;

/// Map the `sync_rate` knob and host tempo into a normalized echo
/// `delay_time` value (the 0..1 form the `FactoryEcho` expects).
///
/// Below `0.05` the sync is treated as Off and the caller's free-running
/// delay value is returned unchanged. Above that, `sync_rate` selects a
/// musical division and the resulting delay in seconds is converted back
/// into the echo's normalized space `(0.02 + t * 0.78)` so the existing
/// post-chain code path stays unchanged. If the host has not reported a
/// tempo the function falls back to the free-running value (no sync).
fn sync_rate_to_delay_time(
    sync_rate: f32,
    tempo_bpm: Option<f32>,
    free_running_delay_time: f32,
) -> f32 {
    // Off region: passthrough.
    let Some(division) = params::sync_division(sync_rate) else {
        return free_running_delay_time;
    };
    let Some(tempo) = tempo_bpm.filter(|t| t.is_finite() && *t > 0.0) else {
        return free_running_delay_time;
    };
    let beats = params::SYNC_DIVISIONS[division].0;
    let beat_seconds = 60.0 / tempo;
    let target_seconds = fit_on_the_beat(beats * beat_seconds);
    // Echo maps delay_time 0..1 → (0.02 + t * 0.78) seconds.
    ((target_seconds - 0.02) / 0.78).clamp(0.0, 1.0)
}

/// The echo's longest delay, in seconds (Delay Time 1).
const ECHO_MAX_SECONDS: f32 = 0.8;

/// A synced division longer than the echo can hold is halved until it fits,
/// so the echo stays on the beat (1/1 at 120 BPM plays as 1/4, 0.5 s)
/// rather than stopping at an off-tempo 0.8 s
/// (`h10-scale-space-effects-with-sample-rate`).
fn fit_on_the_beat(seconds: f32) -> f32 {
    let mut seconds = seconds;
    // A tempo is at least a few BPM, so a few dozen halvings always suffice.
    for _ in 0..32 {
        if seconds <= ECHO_MAX_SECONDS {
            break;
        }
        seconds *= 0.5;
    }
    seconds
}

/// Map the active quality mode to the resonator mode-count multiplier captured
/// at note-on. Eco runs a leaner bank to save CPU; Render trades CPU for modal
/// density. Normal is the unscaled baseline.
#[inline]
fn quality_mode_count_scale(mode: QualityMode) -> f32 {
    match mode {
        QualityMode::Eco => 0.5,
        QualityMode::Normal => 1.0,
        QualityMode::High => 1.5,
        QualityMode::Render => 2.0,
    }
}

/// Bias values derived from the four macro params (Mass, Corrosion, Violence,
/// Brightness). Macros default to `0.5` which produces zero bias; deviation
/// from `0.5` layers the corresponding cluster of effects on top of the
/// per-parameter knobs. The structure is computed once per buffer in
/// `process()` so a single twist of a macro shows up at every downstream
/// destination consistently. See PRD §12 for the routing intent.
#[derive(Clone, Copy, Debug)]
struct MacroBias {
    /// Multiplicative scale applied to mass-like exciter controls and
    /// resonator size.
    mass_factor: f32,
    /// Multiplicative scale on the resonator size param. Smaller than
    /// `mass_factor` so a maxed Mass macro doesn't push the modal bank out
    /// of the calibrated frequency range.
    size_factor: f32,
    /// Additive offset applied to `res_damping` (Corrosion → more damping).
    res_damping_offset: f32,
    /// Additive offset applied to `res_brightness` (Corrosion darkens;
    /// Brightness opens).
    res_brightness_offset: f32,
    /// Additive offset applied to the global `rust` control.
    rust_offset: f32,
    /// Additive offset applied to the global `damage` control.
    damage_offset: f32,
    /// Additive offset applied to the master `drive`.
    drive_offset: f32,
    /// Additive offset applied to the post-chain `drive_amount`.
    drive_amount_offset: f32,
    /// Additive offset applied to the post-chain `chaos_depth`.
    chaos_depth_offset: f32,
    /// Multiplicative scale on the filter cutoff: `2^(2·b)` for Brightness
    /// `b` in ±0.5, so ±1 octave at the rails.
    filter_cutoff_factor: f32,
}

impl MacroBias {
    /// Neutral bias — all multipliers `1.0`, all offsets `0.0`. Used by tests
    /// to verify that midpoint macros produce no DSP change.
    #[cfg(test)]
    const NEUTRAL: Self = Self {
        mass_factor: 1.0,
        size_factor: 1.0,
        res_damping_offset: 0.0,
        res_brightness_offset: 0.0,
        rust_offset: 0.0,
        damage_offset: 0.0,
        drive_offset: 0.0,
        drive_amount_offset: 0.0,
        chaos_depth_offset: 0.0,
        filter_cutoff_factor: 1.0,
    };
}

/// Body mix (0–1) for the post chain from the BODY control (0–5).
fn body_mix(body: f32) -> f32 {
    (body / 5.0).clamp(0.0, 1.0)
}

/// Derive the macro bias from the current parameter values.
fn resolve_macro_bias(params: &CorrosionParams) -> MacroBias {
    // Each macro is `0.0..=1.0`; subtract the neutral midpoint so the bias is
    // centered on zero. Below `0.5` reduces, above increases.
    let m = params.macro_mass.value() - 0.5;
    let c = params.macro_corrosion.value() - 0.5;
    let v = params.macro_violence.value() - 0.5;
    let b = params.macro_brightness.value() - 0.5;

    MacroBias {
        // Mass: ±50% on exciter mass cluster, ±25% on resonator size.
        mass_factor: (1.0 + m * 1.0).max(0.1),
        size_factor: (1.0 + m * 0.5).max(0.1),
        // Corrosion adds damping, removes brightness, adds rust.
        res_damping_offset: c * 0.4,
        // Brightness routes positively to brightness; corrosion subtracts.
        res_brightness_offset: -c * 0.4 + b * 0.6,
        rust_offset: c * 2.0,
        // Violence amplifies drive/chaos/damage.
        damage_offset: v * 4.0,
        drive_offset: v * 1.0,
        drive_amount_offset: v * 0.4,
        chaos_depth_offset: v * 0.4,
        // Brightness opens the filter exponentially (±1 octave at the rails).
        filter_cutoff_factor: 2.0_f32.powf(b * 2.0),
    }
}

/// Apply the macro bias in-place to the `VoiceControls` snapshot used at
/// note-on. Voice-side fields (mass cluster, damping/brightness) get the
/// per-voice layer; everything else (drive, filter, rust/damage/size) is
/// handled at the host call site so the macro hits a single point in each
/// pipeline.
fn apply_macro_bias_to_controls(controls: &mut VoiceControls, bias: &MacroBias) {
    controls.hand_mass *= bias.mass_factor;
    controls.mallet_mass *= bias.mass_factor;
    controls.stick_mass *= bias.mass_factor;
    controls.pipe_mass *= bias.mass_factor;
    controls.chain_mass *= bias.mass_factor;
    controls.drag_exciter_mass *= bias.mass_factor;
    controls.particle_mass *= bias.mass_factor;

    controls.res_damping = (controls.res_damping + bias.res_damping_offset).clamp(0.0, 1.0);
    controls.res_brightness =
        (controls.res_brightness + bias.res_brightness_offset).clamp(0.0, 1.0);
}

/// One-pole smoother used to de-zipper per-sample parameter automation.
///
/// `current += (target - current) * coeff` each sample. Cheap, allocation-free,
/// and bit-exact when the target stops moving.
#[derive(Clone, Copy, Debug)]
struct OnePoleSmoother {
    current: f32,
    target: f32,
    coeff: f32,
}

impl OnePoleSmoother {
    const TAU_SECONDS: f32 = 0.02;

    fn new(initial: f32) -> Self {
        Self {
            current: initial,
            target: initial,
            coeff: 0.0,
        }
    }

    fn set_sample_rate(&mut self, sample_rate: f32) {
        let sr = sample_rate.max(1.0);
        self.coeff = 1.0 - (-1.0 / (Self::TAU_SECONDS * sr)).exp();
    }

    #[inline]
    fn set_target(&mut self, target: f32) {
        self.target = target;
    }

    #[inline]
    fn next(&mut self) -> f32 {
        self.current += (self.target - self.current) * self.coeff;
        self.current
    }
}

/// The default output ceiling: the Analog Ceiling parameter's default.
///
/// Set slightly below 1.0 (0.9661, about −0.3 dBFS) to allow for inter-sample
/// peaks and provide safety margin for downstream processing. Offline tools
/// and tests that render without the parameter use it as their ceiling.
pub const LIMITER_THRESHOLD: f32 = 0.9661;

/// How long All Sound Off (CC120) takes to fade the output to silence
/// (`m13-sustain-pedal-and-panic`).
const PANIC_FADE_SECONDS: f32 = 0.005;

/// Cutoff of the voice mix's DC blocker, a second-order Butterworth
/// high-pass. 10 Hz removes the voices' static deflection under a
/// one-signed force, including a felt mallet's ~60 ms thump, and costs
/// 0.05 dB at 30 Hz (`block-voice-mix-dc`).
const VOICE_MIX_DC_CUTOFF_HZ: f32 = 10.0;

/// Applies the Hard output limiter to a single sample: clamps it to
/// `[-ceiling, ceiling]`.
///
/// The plugin passes the Analog Ceiling, the same threshold the Lookahead
/// limiter uses, so both modes stop at one ceiling
/// (`h07-hard-limiter-honors-analog-ceiling`). Tools without the parameter
/// pass `LIMITER_THRESHOLD`.
///
/// # Arguments
/// * `sample` - Input sample value
/// * `ceiling` - Largest output magnitude
///
/// # Returns
/// Limited sample value within `±ceiling`
///
/// # Example
/// ```rust
/// let limited = corrosion::apply_output_limiter(1.5, corrosion::LIMITER_THRESHOLD);
/// assert_eq!(limited, corrosion::LIMITER_THRESHOLD);
/// assert_eq!(corrosion::apply_output_limiter(-0.8, 0.5), -0.5);
/// ```
#[inline]
pub fn apply_output_limiter(sample: f32, ceiling: f32) -> f32 {
    sample.clamp(-ceiling, ceiling)
}

/// Host state saved before Wander Rate existed has no `position_wander_rate`;
/// Position Envelope set the wander's rate then. Give such state that rate
/// and Position Envelope 0, the same rule as the preset migration, so an old
/// project reopens sounding as it did (`h09-route-envelope-to-strike-position`).
/// State that has the field is left alone.
fn migrate_host_wander_rate(
    params: &mut std::collections::BTreeMap<String, nih_plug::wrapper::state::ParamValue>,
) {
    use nih_plug::wrapper::state::ParamValue;
    if params.contains_key("position_wander_rate") {
        return;
    }
    let Some(&ParamValue::F32(envelope)) = params.get("position_envelope") else {
        return;
    };
    params.insert(
        "position_wander_rate".into(),
        ParamValue::F32(presets::legacy_wander_rate(envelope)),
    );
    params.insert("position_envelope".into(), ParamValue::F32(0.0));
}

/// Host state saved before Onset Level existed has no `mseg_onset_level`;
/// Onset set the friction MSEG's onset level too, so restore that level
/// (`m01-m04-m05-clarify-parameters`).
fn migrate_host_onset_level(
    params: &mut std::collections::BTreeMap<String, nih_plug::wrapper::state::ParamValue>,
) {
    use nih_plug::wrapper::state::ParamValue;
    if params.contains_key("mseg_onset_level") {
        return;
    }
    let Some(&ParamValue::F32(onset)) = params.get("mseg_onset") else {
        return;
    };
    params.insert(
        "mseg_onset_level".into(),
        ParamValue::F32(presets::legacy_onset_level(onset)),
    );
}

/// Host state without BODY or Output (nih-plug saves every parameter, so
/// only a hand-edited or truncated state) gets their defaults from before
/// `default-patch-decay`, as preset files do (`migrate_default_patch`). An
/// empty state is a fresh instance and keeps the new defaults.
fn migrate_host_default_patch(
    params: &mut std::collections::BTreeMap<String, nih_plug::wrapper::state::ParamValue>,
) {
    use nih_plug::wrapper::state::ParamValue;
    if params.is_empty() {
        return;
    }
    params
        .entry("body".into())
        .or_insert(ParamValue::F32(crate::presets::OLD_DEFAULT_BODY));
    params
        .entry("output".into())
        .or_insert(ParamValue::F32(crate::presets::OLD_DEFAULT_OUTPUT));
}

/// Host state saved before Release Snap existed has no `release_snap`:
/// friction notes keep the release they had, whatever the parameter's
/// default is (`add-release-snap`). An empty state is a fresh instance and
/// keeps the default.
fn migrate_host_release_snap(
    params: &mut std::collections::BTreeMap<String, nih_plug::wrapper::state::ParamValue>,
) {
    use nih_plug::wrapper::state::ParamValue;
    if params.is_empty() {
        return;
    }
    params
        .entry("release_snap".into())
        .or_insert(ParamValue::F32(crate::presets::LEGACY_RELEASE_SNAP));
}

/// Host state saved before Diode Asymmetry existed has no
/// `diode_asymmetry`; its clipper had a hard, symmetric knee, so restore
/// Diode Softness 0 and Diode Asymmetry 0, the closest setting
/// (`add-asymmetric-diode-stage`). An empty state (nothing saved) is left to
/// the defaults.
fn migrate_host_diode_stage(
    params: &mut std::collections::BTreeMap<String, nih_plug::wrapper::state::ParamValue>,
) {
    use nih_plug::wrapper::state::ParamValue;
    if params.is_empty() || params.contains_key("diode_asymmetry") {
        return;
    }
    params.insert("diode_softness".into(), ParamValue::F32(0.0));
    params.insert("diode_asymmetry".into(), ParamValue::F32(0.0));
}

/// Host state saved before Position Wander's depth became half its value has
/// no `position-wander-full-range` field: double its Position Wander and its
/// kit pads' values, the same rule as the preset migration, so an old project
/// reopens sounding as it did (`fix-internals-wiki-findings`). An empty
/// state (nothing saved) is left to the defaults.
fn migrate_host_position_wander(state: &mut PluginState) {
    use nih_plug::wrapper::state::ParamValue;
    const MARKER: &str = "position-wander-full-range";
    if state.fields.contains_key(MARKER) || (state.params.is_empty() && state.fields.is_empty()) {
        return;
    }
    if let Some(ParamValue::F32(value)) = state.params.get_mut("position_wander") {
        *value = presets::legacy_position_wander(*value);
    }
    if let Some(json) = state.fields.get_mut("kit") {
        if let Ok(mut kit) = serde_json::from_str::<kit::KitState>(json) {
            for pad in &mut kit.pads {
                if let Some(value) = pad.values.get_mut("position_wander") {
                    *value = presets::legacy_position_wander(*value);
                }
            }
            if let Ok(doubled) = serde_json::to_string(&kit) {
                *json = doubled;
            }
        }
    }
    state.fields.insert(MARKER.into(), "true".into());
}

/// Host state saved before the Gesture Modifiers acted on the Hit and
/// Specialty envelopes (`scope-gesture-modifiers`) has no marker: a Hit or
/// Specialty patch, and each such kit pad, gets the modifiers' neutral
/// values, so the project keeps its sound. Friction state is left alone.
fn migrate_host_gesture_modifiers(state: &mut PluginState) {
    use nih_plug::wrapper::state::ParamValue;
    const MARKER: &str = "gesture-modifiers-all-families";
    if state.fields.contains_key(MARKER) || (state.params.is_empty() && state.fields.is_empty()) {
        return;
    }
    let exciter = match state.params.get("exciter") {
        Some(ParamValue::I32(v)) => Some(f64::from(*v)),
        _ => None,
    };
    if presets::gestures_were_inert(exciter) {
        for (id, value) in presets::NEUTRAL_GESTURE_MODIFIERS {
            state.params.insert(id.into(), ParamValue::F32(value));
        }
    }
    if let Some(json) = state.fields.get_mut("kit") {
        if let Ok(mut kit) = serde_json::from_str::<kit::KitState>(json) {
            for pad in &mut kit.pads {
                let exciter = pad.values.get("exciter").map(|&v| f64::from(v));
                if presets::gestures_were_inert(exciter) {
                    for (id, value) in presets::NEUTRAL_GESTURE_MODIFIERS {
                        pad.values.insert(id.into(), value);
                    }
                }
            }
            if let Ok(migrated) = serde_json::to_string(&kit) {
                *json = migrated;
            }
        }
    }
    state.fields.insert(MARKER.into(), "true".into());
}

/// Host state saved before `per-key-kits` has no `kit` field; its Kit mode
/// was the 10-note slot mapping. It loads as Tonal, like an old Kit preset,
/// so the project keeps sounding.
fn migrate_host_old_kit_mode(state: &mut PluginState) {
    use nih_plug::wrapper::state::ParamValue;
    if state.fields.contains_key("kit") {
        return;
    }
    if let Some(ParamValue::I32(mode)) = state.params.get_mut("play_mode") {
        if *mode == PlayMode::Kit.to_int() {
            *mode = PlayMode::Tonal.to_int();
        }
    }
}

/// Maximum drive-amount-to-gain multiplier in `apply_drive`. A drive of `1.0`
/// brings the input up by `1 + DRIVE_GAIN_SCALE` before the waveshaper.
const DRIVE_GAIN_SCALE: f32 = 4.0;
/// Start of the soft-knee region on the positive half (tube-like curve).
const DRIVE_POS_SOFT_THRESHOLD: f32 = 0.3;
/// Start of the hard-limit region on the positive half.
const DRIVE_POS_HARD_THRESHOLD: f32 = 0.8;
/// Upper bound for the compressed positive output (allows >1.0 to preserve
/// transient harmonics that the downstream limiter handles).
const DRIVE_POS_CEILING: f32 = 1.2;
/// Start of the soft-knee region on the negative half (sharper than positive
/// to emphasize asymmetric harmonics).
const DRIVE_NEG_SOFT_THRESHOLD: f32 = 0.25;
/// Start of the hard-limit region on the negative half.
const DRIVE_NEG_HARD_THRESHOLD: f32 = 0.7;
/// Upper bound for the compressed negative output. Tighter than the positive
/// side so the asymmetry is audible.
const DRIVE_NEG_CEILING: f32 = 1.1;
/// Outer clamp applied to the dry/wet mix. The crossfade itself stays
/// within the shaper's ceilings (1.2 / 1.1) for inputs up to ±1, so this
/// only guards larger inputs.
const DRIVE_OUTPUT_CLAMP: f32 = 1.5;

/// Applies asymmetric drive/saturation to a sample.
///
/// This implements a multi-stage waveshaper with:
/// - Linear pass-through for low amplitudes
/// - Smooth knee transition using cubic Hermite interpolation
/// - Asymmetric saturation (different curves for positive/negative)
/// - A dry/shaped crossfade: shaped share `min(drive, 1)`, dry share
///   `1 − min(drive, 1)`, so the weights always sum to 1. Above 1 only the
///   shaper's input gain (`1 + 4·drive`) rises: more saturation, not more
///   level (`h02-normalize-master-drive-mix`).
///
/// The asymmetry creates harmonic complexity typical of industrial textures.
///
/// # Arguments
/// * `sample` - Input sample value
/// * `drive` - Drive amount, 0–5 (0.0 = clean; 1.0 = fully shaped; higher =
///   more saturation)
///
/// # Returns
/// Processed sample with applied drive and saturation
#[inline]
pub fn apply_drive(sample: f32, drive: f32) -> f32 {
    // Early exit if drive is disabled for efficiency
    if drive <= 0.0 {
        return sample;
    }
    let shaped = drive_shape(sample, drive);

    // Crossfade over the first unit of the knob; above 1 the shaper's
    // input gain keeps rising, so more drive is more saturation, not more
    // level (`h02-normalize-master-drive-mix`).
    let wet = drive.min(1.0);
    let dry_wet = shaped * wet + sample * (1.0 - wet);
    dry_wet.clamp(-DRIVE_OUTPUT_CLAMP, DRIVE_OUTPUT_CLAMP)
}

/// The master drive's waveshaper alone: the input scaled by
/// `1 + drive · DRIVE_GAIN_SCALE`, then the asymmetric soft-knee curve.
/// `apply_drive` mixes it with the dry signal.
#[inline]
pub(crate) fn drive_shape(sample: f32, drive: f32) -> f32 {
    // Drive gain scales the input before the saturation curve.
    let drive_gain = 1.0 + drive * DRIVE_GAIN_SCALE;
    let amplified = sample * drive_gain;

    // Extract magnitude and sign for asymmetric processing
    let abs_sample = amplified.abs();
    let sign = amplified.signum();

    // Apply asymmetric waveshaping based on signal polarity
    if sign > 0.0 {
        // Positive half: gentler curve, more "tube-like"
        if abs_sample < DRIVE_POS_SOFT_THRESHOLD {
            // Linear region - preserve transients
            amplified
        } else if abs_sample < DRIVE_POS_HARD_THRESHOLD {
            // Soft knee using smoothstep (3t² - 2t³) for musical saturation
            let t = (abs_sample - DRIVE_POS_SOFT_THRESHOLD)
                / (DRIVE_POS_HARD_THRESHOLD - DRIVE_POS_SOFT_THRESHOLD);
            let eased = DRIVE_POS_SOFT_THRESHOLD
                + (DRIVE_POS_HARD_THRESHOLD - DRIVE_POS_SOFT_THRESHOLD) * (t * t * (3.0 - 2.0 * t));
            sign * eased
        } else {
            // Hard limiting with exponential decay tail
            let t = (abs_sample - DRIVE_POS_HARD_THRESHOLD) / (1.0 + drive_gain);
            let compressed =
                DRIVE_POS_HARD_THRESHOLD + (1.0 - DRIVE_POS_HARD_THRESHOLD) * (1.0 - (-t).exp());
            sign * compressed.min(DRIVE_POS_CEILING)
        }
    } else {
        // Negative half: sharper curve, more aggressive limiting
        if abs_sample < DRIVE_NEG_SOFT_THRESHOLD {
            // Linear region
            amplified
        } else if abs_sample < DRIVE_NEG_HARD_THRESHOLD {
            // Soft knee
            let t = (abs_sample - DRIVE_NEG_SOFT_THRESHOLD)
                / (DRIVE_NEG_HARD_THRESHOLD - DRIVE_NEG_SOFT_THRESHOLD);
            let eased = DRIVE_NEG_SOFT_THRESHOLD
                + (DRIVE_NEG_HARD_THRESHOLD - DRIVE_NEG_SOFT_THRESHOLD) * (t * t * (3.0 - 2.0 * t));
            sign * eased
        } else {
            // Hard limiting with tighter ceiling for negative excursions
            let t = (abs_sample - DRIVE_NEG_HARD_THRESHOLD) / (1.0 + drive_gain);
            let compressed =
                DRIVE_NEG_HARD_THRESHOLD + (1.0 - DRIVE_NEG_HARD_THRESHOLD) * (1.0 - (-t).exp());
            sign * compressed.min(DRIVE_NEG_CEILING)
        }
    }
}

/// Handles incoming MIDI note events and routes them to voice management.
///
/// This function is called from the audio thread when MIDI events are received.
/// It:
/// 1. Maps Object parameter to ModalProfileId for resonator selection
/// 2. Collects all current parameter values into VoiceControls
/// 3. Triggers note_on or note_off in the voice manager
///
/// # Arguments
/// * `plugin` - Mutable reference to the plugin instance
/// * `event` - The MIDI note event to process
///
/// # Real-Time Safety
/// This function is called from the audio callback and must not allocate
/// or perform blocking operations.
/// What a note-on reads from the parameters: the resonator profile, the
/// macro-biased size, rust and damage, the exciter and the voice controls.
/// Live notes take it from the live parameters at note-on; a kit pad takes
/// it from its stored values when it is assigned (`per-key-kits`), so the
/// two paths can't drift.
#[derive(Clone, Copy, Debug)]
pub(crate) struct NoteSetup {
    pub profile: dsp::ModalProfileId,
    pub size: f32,
    pub rust: f32,
    pub damage: f32,
    pub exciter: i32,
    pub controls: VoiceControls,
}

/// The note setup `params` give for `object` in `play_mode`.
pub(crate) fn note_setup(
    params: &CorrosionParams,
    object: Object,
    play_mode: PlayMode,
) -> NoteSetup {
    // Map the Object parameter to a modal profile for the resonator
    // Each object has distinct modal characteristics (pipe vs plate vs tank, etc.)
    let profile = match object {
        Object::Pipe => dsp::ModalProfileId::Pipe,
        Object::Plate => dsp::ModalProfileId::Plate,
        Object::Tank => dsp::ModalProfileId::Tank,
        Object::Chain => dsp::ModalProfileId::Chain,
        Object::IBeam => dsp::ModalProfileId::IBeam,
        Object::TautCable => dsp::ModalProfileId::TautCable,
        Object::CoilSpring => dsp::ModalProfileId::CoilSpring,
        Object::SheetMetal => dsp::ModalProfileId::SheetMetal,
        Object::IndustrialCog => dsp::ModalProfileId::IndustrialCog,
    };

    // Resolve the macro bias once for this note-on. We apply the
    // voice-side fields via apply_macro_bias_to_controls below, and
    // bias size/rust/damage at the note_on_with_controls call site.
    let bias = resolve_macro_bias(params);

    // Collect all current parameter values into VoiceControls struct
    // This bundles parameters that need to be passed to the voice
    let mut controls = VoiceControls {
        env_attack: params.env_attack.value(),
        env_decay: params.env_decay.value(),
        env_sustain: params.env_sustain.value(),
        env_release: params.env_release.value(),
        mseg_onset: params.mseg_onset.value(),
        mseg_onset_level: params.mseg_onset_level.value(),
        mseg_attack: params.mseg_attack.value(),
        mseg_hold: params.mseg_hold.value(),
        mseg_decay: params.mseg_decay.value(),
        mseg_sustain: params.mseg_sustain.value(),
        mseg_release: params.mseg_release.value(),
        release_snap: params.release_snap.value(),
        env_amount: params.env_amount.value(),
        velocity_to_peak: params.velocity_to_peak.value(),
        loop_mode: params.loop_mode.value(),
        loop_start_stage: params.loop_start_stage.value(),
        loop_end_stage: params.loop_end_stage.value(),
        global_time_scale: params.global_time_scale.value(),
        velocity_to_level: params.velocity_to_level.value(),
        velocity_to_time: params.velocity_to_time.value(),
        curve_tension: params.curve_tension.value(),
        exciter_pressure: params.exciter_pressure.value(),
        exciter_speed: params.exciter_speed.value(),
        exciter_roughness: params.exciter_roughness.value(),
        hand_mass: params.hand_mass.value(),
        flesh_stiffness: params.flesh_stiffness.value(),
        flesh_damping: params.flesh_damping.value(),
        mute_decay: params.mute_decay.value(),
        mallet_mass: params.mallet_mass.value(),
        felt_softness: params.felt_softness.value(),
        core_hardness: params.core_hardness.value(),
        compression_curve: params.compression_curve.value(),
        material_stiffness: params.material_stiffness.value(),
        impact_damping: params.impact_damping.value(),
        stick_mass: params.stick_mass.value(),
        tip_stiffness: params.tip_stiffness.value(),
        restitution_bounciness: params.restitution_bounciness.value(),
        micro_bounce_limit: params.micro_bounce_limit.value(),
        wire_density: params.wire_density.value(),
        spread_duration: params.spread_duration.value(),
        brush_wire_stiffness: params.brush_wire_stiffness.value(),
        amplitude_randomization: params.amplitude_randomization.value(),
        pipe_mass: params.pipe_mass.value(),
        metal_stiffness: params.metal_stiffness.value(),
        pipe_pitch: params.pipe_pitch.value(),
        pipe_ring_decay: params.pipe_ring_decay.value(),
        link_count: params.link_count.value(),
        chain_mass: params.chain_mass.value(),
        drop_envelope_spread: params.drop_envelope_spread.value(),
        internal_rattle: params.internal_rattle.value(),
        rattle_color: params.rattle_color.value(),
        bow_pressure: params.bow_pressure.value(),
        bow_speed: params.bow_speed.value(),
        rosin_grip: params.rosin_grip.value(),
        slip_curve: params.slip_curve.value(),
        scrape_speed: params.scrape_speed.value(),
        point_pressure: params.point_pressure.value(),
        chatter_pitch: params.chatter_pitch.value(),
        chatter_damping: params.chatter_damping.value(),
        grind_speed: params.grind_speed.value(),
        grind_pressure: params.grind_pressure.value(),
        surface_grit: params.surface_grit.value(),
        grit_color: params.grit_color.value(),
        drag_speed: params.drag_speed.value(),
        ridge_spacing: params.ridge_spacing.value(),
        ridge_depth: params.ridge_depth.value(),
        drag_exciter_mass: params.drag_exciter_mass.value(),
        pull_speed: params.pull_speed.value(),
        break_threshold: params.break_threshold.value(),
        slip_stochasticity: params.slip_stochasticity.value(),
        creak_sharpness: params.creak_sharpness.value(),
        air_pressure: params.air_pressure.value(),
        nozzle_width: params.nozzle_width.value(),
        turbulence_chaos: params.turbulence_chaos.value(),
        mains_frequency: params.mains_frequency.value(),
        coil_proximity: params.coil_proximity.value(),
        voltage_sag: params.voltage_sag.value(),
        pull_distance: params.pull_distance.value(),
        hook_stiffness: params.hook_stiffness.value(),
        snap_force: params.snap_force.value(),
        flow_rate: params.flow_rate.value(),
        particle_mass: params.particle_mass.value(),
        mass_variance: params.mass_variance.value(),
        strike_position: params.strike_position.value(),
        coupling_stiffness: params.coupling_stiffness.value(),
        position_wander: params.position_wander.value(),
        position_envelope: params.position_envelope.value(),
        position_wander_rate: params.position_wander_rate.value(),
        fundamental_anchor: params.fundamental_anchor.value(),
        res_damping: params.res_damping.value(),
        res_brightness: params.res_brightness.value(),
        thickness: params.thickness.value(),
        heat: params.heat.value(),
        sludge: params.sludge.value(),
        character: dsp::CharacterParams {
            pipe_diameter: params.pipe_diameter.value(),
            plate_aspect: params.plate_aspect.value(),
            plate_stiffness: params.plate_stiffness.value(),
            tank_volume: params.tank_volume.value(),
            tank_cavity_mix: params.tank_cavity_mix.value(),
            chain_link_mass: params.chain_link_mass.value(),
            chain_instability: params.chain_instability.value(),
            beam_shear: params.beam_shear.value(),
            cable_braid: params.cable_braid.value(),
            cable_tension_drop: params.cable_tension_drop.value(),
            spring_dispersion: params.spring_dispersion.value(),
            spring_slosh: params.spring_slosh.value(),
            sheet_thinness: params.sheet_thinness.value(),
            cog_dissonance: params.cog_dissonance.value(),
        },
        mode_count_scale: quality_mode_count_scale(QualityMode::from_int(
            params.quality_mode.value(),
        )),
    };

    // Apply Mass / Corrosion / Brightness macro biases to the voice
    // controls. Violence routes through size/rust/damage and the
    // post-chain (drive, filter), not through VoiceControls.
    apply_macro_bias_to_controls(&mut controls, &bias);

    // Drone mode forces the MSEG loop ON between decay (stage 3) and
    // sustain (stage 4) so friction voices ring indefinitely until
    // note-off. Hit-style families retain their one-shot envelope.
    if matches!(play_mode, PlayMode::Drone) {
        controls.loop_mode = 1; // Forward loop
        controls.loop_start_stage = 3;
        controls.loop_end_stage = 4;
    }

    // The selected exciter, 1–16 (values outside fall back to Hand Strike in
    // `ExciterType::from_int`).
    let exciter_type = params.exciter.value();

    // Macro-biased note-on inputs.
    let biased_size = (params.size.value() * bias.size_factor).clamp(0.05, 10.0);
    let biased_rust = (params.rust.value() + bias.rust_offset).clamp(0.0, 5.0);
    let biased_damage = (params.damage.value() + bias.damage_offset).clamp(0.0, 10.0);

    NoteSetup {
        profile,
        size: biased_size,
        rust: biased_rust,
        damage: biased_damage,
        exciter: exciter_type,
        controls,
    }
}

fn handle_note_event(plugin: &mut Corrosion, event: NoteEvent<()>) {
    match event {
        NoteEvent::NoteOn {
            note,
            velocity,
            voice_id,
            channel,
            ..
        } => {
            let play_mode = PlayMode::from_int(plugin.params.play_mode.value());
            let address = voice::manager::NoteAddress { voice_id, channel };
            let velocity = note_event_velocity_to_voice_velocity(velocity);
            if play_mode == PlayMode::Kit {
                // Kit mode: the key's pad, or silence (`per-key-kits`). The
                // pad sounds at the key plus its tune, with its stored sound;
                // only the quality mode follows the live setting (it sets
                // CPU cost, not the sound's design).
                let Some(pad) = plugin.params.kit_table.get(note) else {
                    return;
                };
                pad.play(
                    &mut plugin.voice_manager,
                    address,
                    note,
                    velocity,
                    quality_mode_count_scale(QualityMode::from_int(
                        plugin.params.quality_mode.value(),
                    )),
                );
                return;
            }
            // Tonal and Drone: the global Object and the live parameters.
            let object = Object::from_int(plugin.params.object.value());
            let setup = note_setup(&plugin.params, object, play_mode);
            plugin.voice_manager.note_on_addressed(
                address,
                note,
                velocity,
                setup.profile,
                setup.size,
                setup.rust,
                setup.damage,
                setup.exciter,
                setup.controls,
            );
        }
        // Note-off, poly pressure, per-note tuning and choke address a voice
        // by its voice ID when the host gives one, else by key and channel
        // (`m12-per-note-expression`).
        NoteEvent::NoteOff {
            note,
            voice_id,
            channel,
            ..
        } => {
            plugin
                .voice_manager
                .note_off_addressed(voice::manager::NoteAddress { voice_id, channel }, note);
        }
        NoteEvent::PolyTuning {
            note,
            voice_id,
            channel,
            tuning,
            ..
        } => {
            plugin.voice_manager.set_note_tuning(
                voice::manager::NoteAddress { voice_id, channel },
                note,
                tuning,
            );
        }
        NoteEvent::Choke {
            note,
            voice_id,
            channel,
            ..
        } => {
            plugin
                .voice_manager
                .choke(voice::manager::NoteAddress { voice_id, channel }, note);
        }
        // Channel pitch bend — host delivers normalized 0.0..=1.0 (0.5 neutral).
        // Convert to semitones using the standard ±2 default range so a plain
        // MIDI controller bends an expected interval.
        NoteEvent::MidiPitchBend { value, .. } => {
            let semitones = (value - 0.5) * 2.0 * voice::PITCH_BEND_RANGE_SEMITONES;
            plugin.voice_manager.set_pitch_bend_semitones(semitones);
        }
        // Channel aftertouch — broadcasts to every voice on the channel.
        NoteEvent::MidiChannelPressure { pressure, .. } => {
            plugin.voice_manager.set_channel_pressure(pressure);
        }
        // Per-note aftertouch — routes only to the addressed voice.
        NoteEvent::PolyPressure {
            note,
            voice_id,
            channel,
            pressure,
            ..
        } => {
            plugin.voice_manager.set_poly_pressure_addressed(
                voice::manager::NoteAddress { voice_id, channel },
                note,
                pressure,
            );
        }
        // CC1 mod wheel, CC64 sustain, and the channel-mode messages CC120,
        // CC121 and CC123 are routed; other CCs reach the plugin and are
        // ignored.
        NoteEvent::MidiCC { cc: 1, value, .. } => {
            plugin.voice_manager.set_mod_wheel(value);
        }
        // Sustain pedal: down at 64 or above (`m13-sustain-pedal-and-panic`).
        NoteEvent::MidiCC { cc: 64, value, .. } => {
            plugin.voice_manager.set_sustain(value >= 0.5);
        }
        // All Notes Off: every held key released; a down pedal still holds.
        NoteEvent::MidiCC { cc: 123, .. } => {
            plugin.voice_manager.all_notes_off();
        }
        // All Sound Off: a 5 ms fade, then every voice and tail is cleared.
        NoteEvent::MidiCC { cc: 120, .. } => {
            plugin.start_panic();
        }
        // Reset All Controllers: pedal up, mod wheel, bend and pressure at rest.
        NoteEvent::MidiCC { cc: 121, .. } => {
            plugin.voice_manager.set_sustain(false);
            plugin.voice_manager.set_mod_wheel(0.0);
            plugin.voice_manager.set_pitch_bend_semitones(0.0);
            plugin.voice_manager.set_channel_pressure(0.0);
        }
        _ => {}
    }
}

/// Convert NIH-plug's normalized note velocity into the MIDI-scale velocity
/// expected by the current voice layer.
///
/// `NoteEvent::NoteOn::velocity` is documented by NIH-plug as `[0, 1]`, while
/// `Voice::note_on()` and the existing voice/renderer tests use the traditional
/// MIDI `0..127` scale. Keeping the conversion at the host boundary prevents
/// hosted notes from being attenuated twice before they reach the exciters.
#[inline]
fn note_event_velocity_to_voice_velocity(velocity: f32) -> f32 {
    velocity.clamp(0.0, 1.0) * 127.0
}

/// Processes pending MIDI events that are scheduled for the current sample.
///
/// This function implements sample-accurate MIDI timing by checking if events
/// should be processed at the current sample position. Events with timing
/// less than or equal to the current sample_id are processed immediately.
///
/// # Arguments
/// * `plugin` - Mutable reference to the plugin instance
/// * `sample_id` - Current sample index within the buffer
/// * `next_event` - Pointer to the next pending event (updated as events are consumed)
/// * `fetch_next` - Closure that retrieves the next event from the host
///
/// # Type Parameters
/// * `F` - Closure type for fetching next event
fn process_pending_events<F>(
    plugin: &mut Corrosion,
    sample_id: u32,
    next_event: &mut Option<NoteEvent<()>>,
    mut fetch_next: F,
) where
    F: FnMut() -> Option<NoteEvent<()>>,
{
    // Process all events scheduled for or before the current sample
    while let Some(event) = *next_event {
        if event.timing() > sample_id {
            // Event is in the future, stop processing
            break;
        }

        // Handle the current event
        handle_note_event(plugin, event);

        // Fetch the next event from the host
        *next_event = fetch_next();
    }
}

/// Returns the plugin version from Cargo.toml at compile time.
///
/// # Returns
/// Plugin version string (e.g., "1.0.0")
pub fn corrosion_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// Main plugin struct containing all state.
///
/// This struct implements the nih_plug Plugin trait and contains:
/// - Parameter storage (`Arc<CorrosionParams>`)
/// - Voice manager for polyphony
/// - Post-processing effects chain
///
/// # Thread Safety
/// The plugin is designed for single-threaded audio callback usage.
/// Parameters are shared via Arc but are read-only during processing.
pub struct Corrosion {
    /// Shared parameter storage - Arc allows sharing with GUI thread
    params: Arc<CorrosionParams>,

    /// Voice manager handles polyphony, voice allocation, and voice stealing
    voice_manager: VoiceManager,

    /// Post-processing chain applies global effects to mixed output
    post_chain: dsp::PostProcessingChain,

    /// Per-sample smoother for master drive so rapid automation doesn't zipper.
    drive_smoother: OnePoleSmoother,
    /// Per-sample smoother for master output gain.
    output_gain_smoother: OnePoleSmoother,
    /// Optional lookahead peak limiter for the left output channel.
    /// Engaged only when `limiter_mode == 1`; otherwise the master path
    /// falls through to `apply_output_limiter`. Both use the Analog Ceiling.
    lookahead_left: dsp::LookaheadLimiter,
    /// Optional lookahead peak limiter for the right output channel.
    lookahead_right: dsp::LookaheadLimiter,
    /// Last reported plugin latency in samples. Tracked so we only call
    /// `context.set_latency_samples` when the value actually changes (toggling
    /// the limiter mode).
    reported_latency_samples: u32,
    /// All Sound Off fade: the gain applied to the output, and how much it
    /// falls per sample. A step of 0 means no panic is in progress
    /// (`m13-sustain-pedal-and-panic`).
    panic_gain: f32,
    panic_step: f32,
    /// The diode stage's reduction, published once per block for the
    /// editor's limiter dot (`add-asymmetric-diode-stage`).
    diode_meter: Arc<dsp::DiodeMeter>,
    /// Notes played on the editor's keyboard, and the held notes published
    /// back for its highlights (`add-editor-keyboard`).
    editor_notes: Arc<gui_notes::EditorNotes>,
    /// Which notes the editor turned on, so a release-all stops only those.
    editor_note_state: gui_notes::EditorNoteState,
    /// Removes the voices' static deflection from their mix before the
    /// master drive (`block-voice-mix-dc`).
    mix_dc_blocker: dsp::StereoDcBlocker,
    /// Test-only switch: `false` bypasses the voice mix's DC blocker, to
    /// compare against the path without it (`block-voice-mix-dc`).
    pub(crate) mix_dc_blocker_enabled: bool,
    /// The host rate the post chain, and the output limiters, were last
    /// configured for; `None` after `initialize` and `reset`. Their
    /// rate-dependent state (smoothing coefficients, the body's tables, the
    /// Space delays, the filter's coefficients, the limiters' release) is
    /// rebuilt only when the rate changes, not every block
    /// (`trim-post-chain-per-sample-work`).
    post_chain_rate: Option<u32>,
    limiter_rate: Option<u32>,
    /// The Limiter Mode the output path is using (`None` until the first
    /// block after `new`/`initialize`/`reset`), and the samples left of the
    /// crossfade from the other mode after a change.
    limiter_mode_in_use: Option<i32>,
    limiter_fade_remaining: u32,
    /// Test-only switch: `true` reconfigures the post chain's and the
    /// limiters' sample-rate state on every block, as the plugin did before
    /// `trim-post-chain-per-sample-work`, to compare against.
    #[cfg(test)]
    pub(crate) reconfigure_every_block: bool,
}

/// The per-block values `Corrosion::begin_block` resolves and each
/// output frame of that block reads.
#[derive(Clone, Copy, Debug)]
struct BlockSetup {
    sample_rate: u32,
    width: f32,
    /// 0 Hard, 1 Lookahead.
    limiter_mode: i32,
    /// The Analog Ceiling, which both limiter modes target.
    limiter_threshold: f32,
}

impl Default for Corrosion {
    /// Creates a default plugin instance with initialized subsystems.
    fn default() -> Self {
        let params = Arc::new(CorrosionParams::default());
        let initial_drive = params.drive.value();
        let initial_output = params.output.value();

        Self {
            params,
            voice_manager: VoiceManager::new(),
            post_chain: dsp::PostProcessingChain::new(),
            drive_smoother: OnePoleSmoother::new(initial_drive),
            output_gain_smoother: OnePoleSmoother::new(initial_output),
            lookahead_left: dsp::LookaheadLimiter::new(LIMITER_THRESHOLD),
            lookahead_right: dsp::LookaheadLimiter::new(LIMITER_THRESHOLD),
            reported_latency_samples: 0,
            panic_gain: 1.0,
            panic_step: 0.0,
            diode_meter: Arc::new(dsp::DiodeMeter::new()),
            editor_notes: Arc::new(gui_notes::EditorNotes::new()),
            editor_note_state: gui_notes::EditorNoteState::default(),
            mix_dc_blocker: dsp::StereoDcBlocker::new(VOICE_MIX_DC_CUTOFF_HZ),
            mix_dc_blocker_enabled: true,
            post_chain_rate: None,
            limiter_rate: None,
            limiter_mode_in_use: None,
            limiter_fade_remaining: 0,
            #[cfg(test)]
            reconfigure_every_block: false,
        }
    }
}

impl Corrosion {
    /// Per-buffer setup of the output limiters: sample rate and threshold.
    /// The threshold is the Analog Ceiling, which both limiter modes target.
    /// Returns the limiter mode (0 Hard, 1 Lookahead) and that threshold.
    fn configure_output_limiters(&mut self, sample_rate: u32) -> (i32, f32) {
        let limiter_mode = self.params.limiter_mode.value();
        let limiter_threshold = self.params.analog_ceiling.value().clamp(0.1, 1.0);
        if self.rate_changed(self.limiter_rate, sample_rate) {
            self.limiter_rate = Some(sample_rate);
            self.lookahead_left.set_sample_rate(sample_rate as f32);
            self.lookahead_right.set_sample_rate(sample_rate as f32);
        }
        self.lookahead_left.set_threshold(limiter_threshold);
        self.lookahead_right.set_threshold(limiter_threshold);
        (limiter_mode, limiter_threshold)
    }

    /// Whether a stage configured for `configured` needs `sample_rate`'s
    /// state: the rate changed, or nothing has been configured since
    /// `initialize`/`reset`. Re-sending the same rate every block would
    /// also re-prime the Space glides, so automation would jump at each
    /// block instead of gliding.
    fn rate_changed(&self, configured: Option<u32>, sample_rate: u32) -> bool {
        #[cfg(test)]
        if self.reconfigure_every_block {
            return true;
        }
        configured != Some(sample_rate)
    }

    /// Push the current parameter values (plus macro biases) into the post
    /// chain. Called once per buffer from `process()`; shared with offline
    /// measurement tests so they configure the chain exactly as the plugin does.
    fn apply_post_chain_params(
        &mut self,
        sample_rate: u32,
        host_tempo: Option<f32>,
        bias: &MacroBias,
        body_amount: f32,
    ) {
        if self.rate_changed(self.post_chain_rate, sample_rate) {
            self.post_chain_rate = Some(sample_rate);
            self.post_chain.set_sample_rate(sample_rate as f32);
        }
        let biased_cutoff =
            (self.params.filter_cutoff.value() * bias.filter_cutoff_factor).clamp(20.0, 20_000.0);
        self.post_chain.set_filter_params(
            biased_cutoff,
            self.params.filter_resonance.value(),
            self.params.component_tolerance.value(),
        );
        self.post_chain.set_drive_params(
            (self.params.drive_amount.value() + bias.drive_amount_offset).clamp(0.0, 5.0),
            self.params.bias_starvation.value(),
            (self.params.chaos_depth.value() + bias.chaos_depth_offset).clamp(0.0, 1.0),
        );
        // Chassis Volume only tunes the body; BODY alone sets its mix (C5).
        self.post_chain.set_body_params(
            self.params.chassis_material.value(),
            self.params.chassis_volume.value(),
        );
        self.post_chain.set_body_amount(body_amount);
        self.post_chain.set_spread_params(
            self.params.spread_width.value(),
            self.params.listener_proximity.value(),
        );

        self.post_chain
            .set_space_mode(dsp::SpaceMode::from_int(self.params.space_mode.value()));
        self.post_chain
            .set_quality_mode(dsp::PostQualityMode::from_int(
                self.params.quality_mode.value(),
            ));
        self.post_chain
            .set_space_amount(self.params.space_amount.value());
        self.post_chain.set_factory_params(
            self.params.factory_size.value(),
            self.params.machinery_clutter.value(),
            self.params.wall_impedance.value(),
        );
        self.post_chain.set_spring_params(
            self.params.spring_tension.value(),
            self.params.wire_stiffness.value(),
            self.params.spring_tank_size.value(),
        );
        // Tempo-synced echo delay (P1.6). When sync_rate is engaged and the
        // host reports a BPM, the sync_rate selects a musical division which
        // overrides the free-running delay_time knob. Otherwise the knob
        // value passes through unchanged. The remap inside
        // `sync_rate_to_delay_time` keeps the echo's existing 0..1 contract.
        let effective_delay_time = sync_rate_to_delay_time(
            self.params.sync_rate.value(),
            host_tempo,
            self.params.delay_time.value(),
        );
        self.post_chain.set_echo_params(
            effective_delay_time,
            self.params.machinery_movement.value(),
            self.params.high_frequency_damping.value(),
        );
        self.post_chain.set_clipper_params(
            self.params.analog_ceiling.value(),
            self.params.diode_softness.value(),
            self.params.diode_asymmetry.value(),
        );
    }

    /// The latency to report to the host for `limiter_mode` (0 Hard, 1
    /// Lookahead), or `None` when it equals the last reported value. Hosts
    /// may re-negotiate buses on every `set_latency_samples` call, so only
    /// changes are reported.
    fn latency_change(&mut self, limiter_mode: i32) -> Option<u32> {
        let target_latency = if limiter_mode == 1 {
            dsp::LOOKAHEAD_LIMITER_SAMPLES as u32
        } else {
            0
        };
        if target_latency == self.reported_latency_samples {
            return None;
        }
        self.reported_latency_samples = target_latency;
        Some(target_latency)
    }

    /// Per-buffer setup, run once at the start of every block before any
    /// sample is rendered: drive and output-gain smoother targets, limiter
    /// configuration, post-chain parameters (with macro biases) and the live
    /// controls of held voices. These setters recompute coefficients (filter
    /// tan(), FEM freqs, reverb delays) that must not run at audio rate, and
    /// the per-sample version compounded the FactoryReverb comb delays. Host
    /// automation is applied at buffer granularity, so per-buffer updates are
    /// sufficient.
    ///
    /// `process()` and the offline renderer both call it through
    /// `process_block`, so tools and tests run the plugin's exact setup (H13).
    fn begin_block(&mut self, sample_rate: u32, host_tempo: Option<f32>) -> BlockSetup {
        // Every voice, idle ones included, follows a host rate change.
        if self.voice_manager.sample_rate() != sample_rate {
            self.voice_manager.set_sample_rate(sample_rate);
        }
        let width = self.params.width.value();
        let body_amount = body_mix(self.params.body.value());

        // Resolve the macro bias once for the whole buffer so per-buffer DSP
        // setters and per-buffer held-note automation see the same numbers.
        let bias = resolve_macro_bias(&self.params);

        self.mix_dc_blocker.set_sample_rate(sample_rate as f32);
        self.drive_smoother.set_sample_rate(sample_rate as f32);
        self.drive_smoother
            .set_target((self.params.drive.value() + bias.drive_offset).clamp(0.0, 5.0));
        self.output_gain_smoother
            .set_sample_rate(sample_rate as f32);
        self.output_gain_smoother
            .set_target(self.params.output.value());

        let (limiter_mode, limiter_threshold) = self.configure_output_limiters(sample_rate);
        self.follow_limiter_mode(limiter_mode);

        self.apply_post_chain_params(sample_rate, host_tempo, &bias, body_amount);

        // Push subset of controls into still-held voices so sustaining notes
        // respond to damping / brightness / strike-position automation. Drive
        // is already live above (captured each buffer into `drive`). Macros
        // bias damping/brightness here so a Corrosion or Brightness twist also
        // tracks held notes, not just new ones.
        let live_damping =
            (self.params.res_damping.value() + bias.res_damping_offset).clamp(0.0, 1.0);
        let live_brightness =
            (self.params.res_brightness.value() + bias.res_brightness_offset).clamp(0.0, 1.0);
        self.voice_manager.update_live_controls(
            live_damping,
            live_brightness,
            self.params.strike_position.value(),
            self.params.coupling_stiffness.value(),
            self.params.position_wander.value(),
            self.params.position_envelope.value(),
            self.params.position_wander_rate.value(),
            self.params.fundamental_anchor.value(),
            self.params.exciter_pressure.value(),
            sample_rate,
        );

        BlockSetup {
            sample_rate,
            width,
            limiter_mode,
            limiter_threshold,
        }
    }

    /// One output frame before the limiter: voices, master drive (smoothed
    /// per sample), the post chain, then the smoothed output gain.
    #[inline]
    fn render_frame_unlimited(&mut self, block: &BlockSetup) -> (f32, f32) {
        // Generate stereo audio from all active voices
        let (left, right) = self
            .voice_manager
            .process_sample_stereo(block.sample_rate, block.width);
        let (left, right) = self.block_mix_dc(left, right);

        // Apply drive/saturation with per-sample smoothed master drive.
        let drive_smoothed = self.drive_smoother.next();
        let left = apply_drive(left, drive_smoothed);
        let right = apply_drive(right, drive_smoothed);

        // Apply post-processing chain
        let (left, right) = self.post_chain.process(left, right);

        let gain = self.output_gain_smoother.next();
        let (left, right) = (left * gain, right * gain);
        if self.panic_step > 0.0 {
            return self.panic_frame(left, right);
        }
        (left, right)
    }

    /// The voice mix without its DC (`block-voice-mix-dc`).
    #[inline]
    fn block_mix_dc(&mut self, left: f32, right: f32) -> (f32, f32) {
        if self.mix_dc_blocker_enabled {
            self.mix_dc_blocker.process(left, right)
        } else {
            (left, right)
        }
    }

    /// Start All Sound Off: fade the output to silence over
    /// `PANIC_FADE_SECONDS`, then clear every voice and the post chain.
    fn start_panic(&mut self) {
        let sample_rate = self.voice_manager.sample_rate().max(1) as f32;
        self.panic_step = 1.0 / (PANIC_FADE_SECONDS * sample_rate);
    }

    /// One frame of the All Sound Off fade. At the end of the fade the
    /// voices, post chain and lookahead limiters are cleared in place
    /// (allocation-free), so the output is exactly zero until a new note.
    #[cold]
    #[inline(never)]
    fn panic_frame(&mut self, left: f32, right: f32) -> (f32, f32) {
        self.panic_gain -= self.panic_step;
        if self.panic_gain > 0.0 {
            return (left * self.panic_gain, right * self.panic_gain);
        }
        self.voice_manager.silence();
        self.mix_dc_blocker.reset();
        self.post_chain.reset();
        self.lookahead_left.reset();
        self.lookahead_right.reset();
        self.panic_gain = 1.0;
        self.panic_step = 0.0;
        (0.0, 0.0)
    }

    /// The selected output limiter. Hard (default) clamps each sample;
    /// Lookahead introduces ~1 ms of delay and pulls peaks back via the
    /// smoothed gain reduction in `LookaheadLimiter`. Both stop at the Analog
    /// Ceiling, so it is the output ceiling whatever the gain.
    #[inline]
    /// Called at each block's start with the block's Limiter Mode (0 Hard,
    /// 1 Lookahead). A change starts a crossfade from the old path to the
    /// new one over the lookahead's delay; the first mode after `new`,
    /// `initialize` or `reset` applies at once.
    fn follow_limiter_mode(&mut self, mode: i32) {
        if let Some(previous) = self.limiter_mode_in_use {
            if previous != mode {
                self.limiter_fade_remaining = dsp::LOOKAHEAD_LIMITER_SAMPLES as u32;
                if mode == 1 {
                    self.lookahead_left.release_gain();
                    self.lookahead_right.release_gain();
                }
            }
        }
        self.limiter_mode_in_use = Some(mode);
    }

    /// The limited frame. While Hard is in use the Lookahead lines are still
    /// fed (not limited), so they always hold the last millisecond of the
    /// signal; a mode change crossfades the two paths over that delay
    /// (`fix-internals-wiki-findings`). Steady in either mode, the output is
    /// what that path alone gives.
    fn limit_frame(&mut self, left: f32, right: f32, block: &BlockSetup) -> (f32, f32) {
        let lookahead = block.limiter_mode == 1;
        let fading = self.limiter_fade_remaining > 0;
        if !fading {
            return if lookahead {
                (
                    self.lookahead_left.process(left),
                    self.lookahead_right.process(right),
                )
            } else {
                self.lookahead_left.feed(left);
                self.lookahead_right.feed(right);
                (
                    apply_output_limiter(left, block.limiter_threshold),
                    apply_output_limiter(right, block.limiter_threshold),
                )
            };
        }
        let hard = (
            apply_output_limiter(left, block.limiter_threshold),
            apply_output_limiter(right, block.limiter_threshold),
        );
        let delayed = (
            self.lookahead_left.process(left),
            self.lookahead_right.process(right),
        );
        let (to, from) = if lookahead {
            (delayed, hard)
        } else {
            (hard, delayed)
        };
        let from_weight =
            self.limiter_fade_remaining as f32 / dsp::LOOKAHEAD_LIMITER_SAMPLES as f32;
        self.limiter_fade_remaining -= 1;
        (
            to.0 * (1.0 - from_weight) + from.0 * from_weight,
            to.1 * (1.0 - from_weight) + from.1 * from_weight,
        )
    }

    /// What `initialize` does without a host context: voices learn the rate
    /// before they play (`m03-m20-start-at-host-rate-and-report-latency`),
    /// the restored Limiter Mode's latency is recorded, and the pad table is
    /// rebuilt from the restored kit (nih-plug calls `initialize` again after
    /// restoring state, holding the plugin lock, so not while `process`
    /// runs; `per-key-kits`). Returns the latency to report. The web host
    /// calls it too (`add-web-app`).
    fn prepare(&mut self, sample_rate: f32) -> u32 {
        self.voice_manager.set_sample_rate(sample_rate as u32);
        self.post_chain_rate = None;
        self.limiter_rate = None;
        self.limiter_mode_in_use = None;
        self.limiter_fade_remaining = 0;
        self.mix_dc_blocker.set_sample_rate(sample_rate);
        let latency = if self.params.limiter_mode.value() == 1 {
            dsp::LOOKAHEAD_LIMITER_SAMPLES as u32
        } else {
            0
        };
        self.reported_latency_samples = latency;
        let kit = self.params.kit.read().unwrap_or_else(|e| e.into_inner());
        self.params.kit_table.load(&kit);
        latency
    }

    /// One host block: `begin_block`, then for each sample the MIDI events
    /// due at it and one output frame. `write` receives each sample's index
    /// in the block, its output frame (`render_frame_unlimited`, then
    /// `limit_frame`) and the same frame before the limiter
    /// (which level measurements use to count limiter hits).
    ///
    /// This is the plugin's whole audio path below the host API: `process()`
    /// calls it with the host's buffer and events, `offline::render_preset`
    /// with its own (H13). Returns the block's setup so `process()` can report
    /// the limiter latency.
    fn process_block<F, W>(
        &mut self,
        block_len: usize,
        sample_rate: u32,
        host_tempo: Option<f32>,
        next_event: &mut Option<NoteEvent<()>>,
        mut fetch_next: F,
        mut write: W,
    ) -> BlockSetup
    where
        F: FnMut() -> Option<NoteEvent<()>>,
        W: FnMut(usize, (f32, f32), (f32, f32)),
    {
        let block = self.begin_block(sample_rate, host_tempo);
        self.handle_editor_notes();
        for sample_id in 0..block_len {
            // Handle any MIDI events scheduled for this sample
            process_pending_events(self, sample_id as u32, next_event, &mut fetch_next);
            let (left, right) = self.render_frame_unlimited(&block);
            let limited = self.limit_frame(left, right, &block);
            write(sample_id, limited, (left, right));
        }
        self.editor_notes
            .publish_held(self.voice_manager.active_notes());
        // The diode stage's reduction for the editor's dot, published here
        // so every host of this block path (the plugin, the web app, the
        // offline renderer) feeds it.
        self.diode_meter
            .publish(self.post_chain.take_clipper_reduction_db());
        block
    }

    /// Play the notes the editor's keyboard queued since the last block, as
    /// host notes on channel 0 with no voice ID at the block's first sample,
    /// before the block's host events (`add-editor-keyboard`).
    /// Allocation-free: the `Arc` clone only bumps a count.
    fn handle_editor_notes(&mut self) {
        let shared = Arc::clone(&self.editor_notes);
        let mut state = self.editor_note_state;
        state.drain(&shared, |event| {
            let event = match event {
                gui_notes::EditorNoteEvent::On { note, velocity } => NoteEvent::NoteOn {
                    timing: 0,
                    voice_id: None,
                    channel: 0,
                    note,
                    velocity: f32::from(velocity) / 127.0,
                },
                gui_notes::EditorNoteEvent::Off { note } => NoteEvent::NoteOff {
                    timing: 0,
                    voice_id: None,
                    channel: 0,
                    note,
                    velocity: 0.0,
                },
            };
            handle_note_event(self, event);
        });
        self.editor_note_state = state;
    }
}

impl Plugin for Corrosion {
    // Plugin metadata constants
    const NAME: &'static str = "Corrosion";
    const VENDOR: &'static str = "Corrosion Contributors";
    // The site's only domain; hosts show it in their plugin info. VST3
    // reports `EMAIL` in its factory info (CLAP has no email field).
    const URL: &'static str = "https://corrosion-vst.org/";
    const EMAIL: &'static str = "g.martinez@synaptech-solutions.com";
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");

    /// Audio I/O configuration - stereo output, no input
    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[AudioIOLayout {
        main_input_channels: None,                // No audio input (instrument)
        main_output_channels: NonZeroU32::new(2), // Stereo output
        aux_input_ports: &[],
        aux_output_ports: &[],
        names: PortNames::const_default(),
    }];

    /// MIDI input configuration - full CC support so the plugin receives
    /// pitch bend, channel/poly pressure, and mod wheel in addition to notes.
    const MIDI_INPUT: MidiConfig = MidiConfig::MidiCCs;

    /// No SysEx message support
    type SysExMessage = ();

    /// No background tasks
    type BackgroundTask = ();

    /// Returns parameter interface for host automation
    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }

    /// Migrate host state (a saved DAW project) before nih-plug restores it.
    /// The host restores parameters by ID, never through the preset loader,
    /// so this applies the preset migrations that would otherwise be skipped.
    fn filter_state(state: &mut PluginState) {
        migrate_host_wander_rate(&mut state.params);
        migrate_host_onset_level(&mut state.params);
        migrate_host_diode_stage(&mut state.params);
        migrate_host_old_kit_mode(state);
        migrate_host_position_wander(state);
        migrate_host_gesture_modifiers(state);
        migrate_host_default_patch(&mut state.params);
        migrate_host_release_snap(&mut state.params);
    }

    /// Called once when plugin is instantiated.
    ///
    /// # Returns
    /// true if initialization succeeded
    fn initialize(
        &mut self,
        _audio_io_layout: &AudioIOLayout,
        buffer_config: &BufferConfig,
        context: &mut impl InitContext<Self>,
    ) -> bool {
        let latency = self.prepare(buffer_config.sample_rate);
        // Report the restored Limiter Mode's latency now, before the host's
        // delay compensation is settled; `process()` reports later changes.
        context.set_latency_samples(latency);
        true
    }

    /// Resets all plugin state. NIH-plug calls it after `initialize` and
    /// whenever the host asks for a reset (hosts do so around playback).
    ///
    /// Clears voice and post-processing state in place. Hosts may call this
    /// on the audio thread, so it must not allocate (review C3).
    fn reset(&mut self) {
        self.voice_manager.reset();
        self.mix_dc_blocker.reset();
        self.post_chain.reset();
        // Start the master drive where `begin_block` aims it (Drive plus the
        // Violence bias), so the first note after a reset isn't driven by a
        // ramp from the unbiased Drive (H13).
        let bias = resolve_macro_bias(&self.params);
        self.drive_smoother =
            OnePoleSmoother::new((self.params.drive.value() + bias.drive_offset).clamp(0.0, 5.0));
        self.output_gain_smoother = OnePoleSmoother::new(self.params.output.value());
        self.lookahead_left.reset();
        self.lookahead_right.reset();
        self.post_chain_rate = None;
        self.limiter_rate = None;
        self.limiter_mode_in_use = None;
        self.limiter_fade_remaining = 0;
        self.panic_gain = 1.0;
        self.panic_step = 0.0;
    }

    /// Main audio processing callback - called for each buffer.
    ///
    /// This is the core real-time processing loop. It:
    /// 1. Processes MIDI events with sample-accurate timing
    /// 2. Generates audio from all active voices
    /// 3. Applies post-processing effects
    /// 4. Outputs final stereo signal
    ///
    /// # Real-Time Constraints
    /// - No heap allocations
    /// - No blocking operations
    /// - Must complete within buffer duration
    fn process(
        &mut self,
        buffer: &mut Buffer,
        _aux: &mut AuxiliaryBuffers,
        context: &mut impl ProcessContext<Self>,
    ) -> ProcessStatus {
        // Get first MIDI event, sample rate and tempo from the host
        let mut next_event = context.next_event();
        let sample_rate = context.transport().sample_rate as u32;
        let host_tempo = context.transport().tempo.map(|t| t as f32);

        // A closed editor releases the notes it was holding
        // (`add-editor-keyboard`); its state outlives the window.
        #[cfg(feature = "gui")]
        self.editor_note_state
            .observe_editor_open(self.params.editor_state.is_open(), &self.editor_notes);

        // Everything from here to the output samples is `process_block`,
        // shared with the offline renderer (`offline::render_preset`, H13).
        let block_len = buffer.samples();
        let outputs = buffer.as_slice();
        let block = self.process_block(
            block_len,
            sample_rate,
            host_tempo,
            &mut next_event,
            || context.next_event(),
            |sample_id, (left, right), _unlimited| {
                for (idx, channel) in outputs.iter_mut().enumerate() {
                    if idx == 0 {
                        channel[sample_id] = left;
                    } else if idx == 1 {
                        channel[sample_id] = right;
                    }
                }
            },
        );

        // Report plugin latency to the host. Only update when it changes —
        // hosts may re-negotiate buses on every set_latency_samples call.
        if let Some(latency) = self.latency_change(block.limiter_mode) {
            context.set_latency_samples(latency);
        }

        ProcessStatus::Normal
    }

    /// Creates the plugin editor GUI (if gui feature is enabled).
    ///
    /// # Returns
    /// Some(Editor) if GUI is available, None otherwise
    fn editor(&mut self, _async_executor: AsyncExecutor<Self>) -> Option<Box<dyn Editor>> {
        #[cfg(feature = "gui")]
        {
            gui::create_editor(
                self.params.clone(),
                self.params.editor_state.clone(),
                self.diode_meter.clone(),
                self.editor_notes.clone(),
            )
        }
        #[cfg(not(feature = "gui"))]
        {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        handle_note_event, note_event_velocity_to_voice_velocity, process_pending_events,
        Corrosion, Object,
    };
    use crate::params::object_param;
    use nih_plug::prelude::NoteEvent;
    use std::sync::Arc;

    /// Hosts show Corrosion Contributors as the vendor (German Martinez from
    /// 2026-11-16, Synaptech Solutions before). The VST3 class ID keeps its old bytes: changing it would
    /// orphan the plugin in saved projects.
    #[test]
    fn plugin_vendor_is_corrosion_contributors() {
        use nih_plug::prelude::{Plugin, Vst3Plugin};
        assert_eq!(Corrosion::VENDOR, "Corrosion Contributors");
        assert_eq!(&Corrosion::VST3_CLASS_ID, b"CorrosionAudio01");
    }

    /// H13: after `reset()` the master drive starts where `begin_block`
    /// aims it, Drive plus the Violence bias (clamped), so the first note
    /// after a host reset is driven like every later one instead of ramping
    /// from the unbiased Drive. The offline renderer starts from a reset, so
    /// this also keeps its renders equal to a settled plugin.
    #[test]
    fn reset_starts_the_drive_smoother_at_the_biased_drive() {
        use nih_plug::prelude::Plugin;
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/presets/legacy/chain_whip_snap.corrosion-preset"
        );
        let base = crate::presets::Preset::load(std::path::Path::new(path)).expect("load preset");
        for (violence, drive) in [(0.75, base.drive), (0.2, base.drive), (1.0, 5.0)] {
            let mut preset = base.clone();
            preset.extra.macro_violence = violence;
            preset.drive = drive;
            let mut plugin = Corrosion {
                params: Arc::new(preset.into_params()),
                ..Corrosion::default()
            };
            plugin.reset();
            let bias = super::resolve_macro_bias(&plugin.params);
            assert!(
                bias.drive_offset != 0.0,
                "Violence {violence}: no drive bias"
            );
            let target = (plugin.params.drive.value() + bias.drive_offset).clamp(0.0, 5.0);
            plugin.begin_block(48_000, None);
            let first = plugin.drive_smoother.next();
            assert_eq!(
                first.to_bits(),
                target.to_bits(),
                "Violence {violence}, Drive {drive}: first drive {first}, target {target}"
            );
        }
    }

    /// C3 follow-up: `Plugin::reset` with notes ringing through Echo and
    /// Spring must not allocate (checked in debug builds, where the checking
    /// allocator is installed) and must leave the whole chain silent.
    #[test]
    fn body_maps_to_a_zero_to_one_mix() {
        assert_eq!(super::body_mix(0.0), 0.0);
        assert!((super::body_mix(2.62) - 0.524).abs() < 1e-6);
        assert_eq!(super::body_mix(5.0), 1.0);
        assert_eq!(super::body_mix(7.0), 1.0);
        assert_eq!(super::body_mix(-1.0), 0.0);
    }

    #[test]
    fn plugin_reset_with_sounding_space_is_alloc_free_and_silent() {
        use nih_plug::prelude::Plugin;
        for file in ["hanging_chain_echo", "spring_reverb_tap"] {
            let path = format!(
                "{}/tests/fixtures/presets/legacy/{file}.corrosion-preset",
                env!("CARGO_MANIFEST_DIR")
            );
            let preset = crate::presets::Preset::load(std::path::Path::new(&path)).unwrap();
            // Through the plugin's own output path (`process_block`, H13).
            let mut renderer = crate::offline::PresetRenderer::new(&preset);
            let notes = [48, 55, 60, 67].map(|note| crate::offline::OfflineNote::on(0, note, 1.0));
            let before = renderer.render(&notes, 48_000, 24_000).output;
            let loudest = before
                .iter()
                .fold(0.0_f32, |m, &(l, r)| m.max(l.abs()).max(r.abs()));
            assert!(loudest > 0.01, "{file}: nothing sounding before reset");

            assert_no_alloc::assert_no_alloc(|| renderer.plugin_mut().reset());
            let after = renderer.render(&[], 48_000, 48_000).output;
            for (i, &(l, r)) in after.iter().enumerate() {
                assert!(
                    l == 0.0 && r == 0.0,
                    "{file}: sample {i} after reset = ({l}, {r})"
                );
            }
        }
    }

    /// C5: with BODY at 0, Chassis Volume must not bring the body back in
    /// (it used to win a `max()` against BODY).
    #[test]
    fn chassis_volume_does_not_override_body_zero() {
        let render = |chassis_volume: f32| {
            let mut params = crate::params::CorrosionParams::default();
            params.body = crate::params::float_param_for_test("Body", 0.0, 0.0, 5.0);
            params.chassis_volume =
                crate::params::float_param_for_test("Chassis Volume", chassis_volume, 0.0, 1.0);
            let mut plugin = Corrosion {
                params: Arc::new(params),
                ..Corrosion::default()
            };
            let bias = super::resolve_macro_bias(&plugin.params);
            plugin.apply_post_chain_params(48_000, None, &bias, 0.0);
            (0..4_800)
                .map(|i| {
                    let x = 0.1 * (i as f32 * 0.03).sin();
                    plugin.post_chain.process(x, x).0
                })
                .collect::<Vec<_>>()
        };
        let reference = render(0.0);
        for volume in [0.5, 1.0] {
            assert_eq!(render(volume), reference, "chassis volume {volume}");
        }
    }

    /// Tests that multiple note events are processed correctly across a buffer.
    ///
    /// Verifies sample-accurate event timing and energy accumulation.
    #[test]
    fn processes_multiple_note_events_across_buffer() {
        let mut plugin = Corrosion::default();
        let mut single_note_plugin = Corrosion::default();
        let mut events = vec![
            NoteEvent::NoteOn {
                timing: 0,
                voice_id: None,
                channel: 0,
                note: 48,
                velocity: 1.0,
            },
            NoteEvent::NoteOn {
                timing: 3,
                voice_id: None,
                channel: 0,
                note: 52,
                velocity: 1.0,
            },
            NoteEvent::NoteOn {
                timing: 7,
                voice_id: None,
                channel: 0,
                note: 55,
                velocity: 1.0,
            },
        ]
        .into_iter();

        let mut next_event = events.next();

        for sample_id in 0..8 {
            process_pending_events(&mut plugin, sample_id, &mut next_event, || events.next());
        }

        handle_note_event(
            &mut single_note_plugin,
            NoteEvent::NoteOn {
                timing: 0,
                voice_id: None,
                channel: 0,
                note: 48,
                velocity: 1.0,
            },
        );

        // Compare energy of stacked notes vs single note
        let mut stacked_energy = 0.0f32;
        let mut single_note_energy = 0.0f32;
        for _ in 0..48_000 {
            stacked_energy += plugin.voice_manager.process_sample(48_000).abs();
            single_note_energy += single_note_plugin
                .voice_manager
                .process_sample(48_000)
                .abs();
        }

        assert!(
            stacked_energy > single_note_energy * 1.15,
            "stacked notes should accumulate energy, stacked={stacked_energy} single={single_note_energy}"
        );
        assert!(next_event.is_none(), "all queued events should be consumed");
    }

    #[test]
    fn note_event_velocity_is_converted_for_voice_layer() {
        assert_eq!(note_event_velocity_to_voice_velocity(0.0), 0.0);
        assert_eq!(note_event_velocity_to_voice_velocity(0.5), 63.5);
        assert_eq!(note_event_velocity_to_voice_velocity(1.0), 127.0);
    }

    #[test]
    fn hosted_normalized_note_velocity_reaches_output_chain() {
        // The default patch through the plugin's own output path
        // (`process_block`, H13): a host note at velocity 1.0, on the patch
        // the reference was measured on (the default before
        // `default-patch-decay`: BODY 2.62, Output 0 dB).
        let mut renderer =
            crate::offline::PresetRenderer::from_params(crate::params::CorrosionParams {
                body: crate::params::body_param(2.62),
                output: crate::params::output_param(1.0),
                ..crate::params::CorrosionParams::default()
            });
        let peak = renderer
            .render(&[crate::offline::OfflineNote::on(0, 60, 1.0)], 48_000, 4096)
            .output
            .iter()
            .fold(0.0f32, |m, &(l, r)| m.max(l.abs()).max(r.abs()));

        eprintln!("hosted normalized note peak={peak:.6}");
        // Level guard: within ±6 dB of the 0.452 reference. It was 0.118
        // (measured when the default BODY, 2.62, was chosen to keep the
        // pre-C5 level); `resolve-exciter-tradeoffs` sets every exciter's
        // drive for a common level instead of its worst note, which raised
        // the default patch about 12 dB.
        assert!(
            (0.226..=0.902).contains(&peak),
            "default note peak {peak} is more than 6 dB from 0.452"
        );
    }

    /// Tests that Object parameter displays correct names.
    #[test]
    fn object_param_displays_names() {
        let params = crate::CorrosionParams::default();

        assert_eq!(params.object.to_string(), Object::Pipe.name());
    }

    /// Tests that changing object parameter affects runtime output.
    #[test]
    fn direct_object_param_changes_runtime_profile() {
        let mut pipe_plugin = Corrosion::default();
        let mut tank_plugin = Corrosion::default();

        Arc::get_mut(&mut pipe_plugin.params).unwrap().object = object_param(Object::Pipe.to_int());
        Arc::get_mut(&mut tank_plugin.params).unwrap().object = object_param(Object::Tank.to_int());

        let event = NoteEvent::NoteOn {
            timing: 0,
            voice_id: None,
            channel: 0,
            note: 60,
            velocity: 1.0,
        };
        handle_note_event(&mut pipe_plugin, event);
        handle_note_event(&mut tank_plugin, event);

        let sample_rate = 48_000u32;
        let pipe_energy: f32 = (0..4096)
            .map(|_| pipe_plugin.voice_manager.process_sample(sample_rate).abs())
            .sum();
        let tank_energy: f32 = (0..4096)
            .map(|_| tank_plugin.voice_manager.process_sample(sample_rate).abs())
            .sum();

        assert_ne!(
            pipe_energy, tank_energy,
            "expected direct object param to change runtime profile output"
        );
    }

    #[test]
    fn neutral_macros_produce_neutral_bias() {
        // Every macro at exactly the default 0.5 must produce the NEUTRAL
        // bias — otherwise existing presets would silently drift.
        let params = crate::CorrosionParams::default();
        let bias = super::resolve_macro_bias(&params);
        let neutral = super::MacroBias::NEUTRAL;
        assert!((bias.mass_factor - neutral.mass_factor).abs() < 1e-6);
        assert!((bias.size_factor - neutral.size_factor).abs() < 1e-6);
        assert!((bias.res_damping_offset - neutral.res_damping_offset).abs() < 1e-6);
        assert!((bias.res_brightness_offset - neutral.res_brightness_offset).abs() < 1e-6);
        assert!((bias.rust_offset - neutral.rust_offset).abs() < 1e-6);
        assert!((bias.damage_offset - neutral.damage_offset).abs() < 1e-6);
        assert!((bias.drive_offset - neutral.drive_offset).abs() < 1e-6);
        assert!((bias.drive_amount_offset - neutral.drive_amount_offset).abs() < 1e-6);
        assert!((bias.chaos_depth_offset - neutral.chaos_depth_offset).abs() < 1e-6);
        assert!((bias.filter_cutoff_factor - neutral.filter_cutoff_factor).abs() < 1e-6);
    }

    #[test]
    fn corrosion_macro_darkens_and_dampens_voice() {
        // Crank Corrosion to the max and confirm the voice gets dimmer and
        // shorter than a neutral copy. We compare two plugin instances —
        // identical except for macro_corrosion — and integrate output energy.
        use crate::params::float_param_for_test;

        let mut bright_plugin = Corrosion::default();
        let mut corroded_plugin = Corrosion::default();
        Arc::get_mut(&mut corroded_plugin.params)
            .unwrap()
            .macro_corrosion = float_param_for_test("Corrosion", 1.0, 0.0, 1.0);

        let event = NoteEvent::NoteOn {
            timing: 0,
            voice_id: None,
            channel: 0,
            note: 60,
            velocity: 1.0,
        };
        handle_note_event(&mut bright_plugin, event);
        handle_note_event(&mut corroded_plugin, event);

        let sample_rate = 48_000u32;
        let bright_energy: f32 = (0..8_192)
            .map(|_| {
                bright_plugin
                    .voice_manager
                    .process_sample(sample_rate)
                    .abs()
            })
            .sum();
        let corroded_energy: f32 = (0..8_192)
            .map(|_| {
                corroded_plugin
                    .voice_manager
                    .process_sample(sample_rate)
                    .abs()
            })
            .sum();

        assert!(
            corroded_energy < bright_energy,
            "max Corrosion should reduce total voice energy: bright={bright_energy}, corroded={corroded_energy}"
        );
    }

    #[test]
    fn violence_macro_drives_post_chain_drive() {
        // Violence routes to the post-chain `drive_amount` smoother target.
        // We invoke the per-buffer setup path indirectly by reading the
        // drive_smoother's target after process_buffer initialization.
        use crate::params::float_param_for_test;

        let mut violent = Corrosion::default();
        Arc::get_mut(&mut violent.params).unwrap().macro_violence =
            float_param_for_test("Violence", 1.0, 0.0, 1.0);

        let bias = super::resolve_macro_bias(&violent.params);
        let neutral_bias = super::resolve_macro_bias(&Corrosion::default().params);
        assert!(
            bias.drive_offset > neutral_bias.drive_offset + 0.4,
            "Violence at 1.0 should push drive offset above the neutral midpoint"
        );
        assert!(bias.damage_offset > 1.5);
        assert!(bias.chaos_depth_offset > 0.15);
    }

    /// RMS of a quiet 1 kHz tone through the post chain, set up the way
    /// `process()` sets it, with `drive_amount` and the Violence macro
    /// (neutral at 0.5).
    fn post_chain_drive_rms(drive_amount: f32, violence: f32) -> f32 {
        use crate::params::float_param_for_test;
        let mut plugin = Corrosion::default();
        {
            let params = Arc::get_mut(&mut plugin.params).unwrap();
            params.drive_amount = float_param_for_test("Drive Amount", drive_amount, 0.0, 5.0);
            params.macro_violence = float_param_for_test("Violence", violence, 0.0, 1.0);
        }
        let bias = super::resolve_macro_bias(&plugin.params);
        plugin.apply_post_chain_params(48_000, None, &bias, 0.0);
        let mut sum = 0.0f64;
        for i in 0..4_800 {
            let x = 0.05 * (std::f32::consts::TAU * 1_000.0 * i as f32 / 48_000.0).sin();
            let (l, _) = plugin.post_chain.process(x, x);
            sum += (l * l) as f64;
        }
        (sum / 4_800.0).sqrt() as f32
    }

    // --- Master drive mix (`h02-normalize-master-drive-mix`) ---

    #[test]
    fn master_drive_crossfades_below_one() {
        for x in [-0.6f32, -0.05, 0.01, 0.3, 0.9] {
            let expected = 0.5 * x + 0.5 * super::drive_shape(x, 0.5);
            let out = super::apply_drive(x, 0.5);
            assert!(
                (out - expected).abs() < 1e-6,
                "drive 0.5, input {x}: {out} vs crossfade {expected}"
            );
        }
    }

    #[test]
    fn master_drive_has_no_dry_from_one_up() {
        for drive in [1.0f32, 2.5, 5.0] {
            for x in [-0.6f32, -0.05, 0.01, 0.3, 0.9] {
                let (out, shaped) = (super::apply_drive(x, drive), super::drive_shape(x, drive));
                assert!(
                    (out - shaped).abs() < 1e-6,
                    "drive {drive}, input {x}: {out} has a dry part (shaped {shaped})"
                );
            }
        }
    }

    #[test]
    fn master_drive_never_inverts() {
        for drive in [0.0f32, 0.5, 1.0, 2.0, 3.0, 4.0, 5.0] {
            for x in [-1.0f32, -0.3, -0.01, 0.0, 0.01, 0.3, 1.0] {
                let out = super::apply_drive(x, drive);
                assert!(
                    out.signum() == x.signum() || (x == 0.0 && out == 0.0),
                    "drive {drive}, input {x}: output {out} has the wrong sign"
                );
            }
        }
    }

    /// Share of output power outside the 1 kHz fundamental for a
    /// 0.25-amplitude 1 kHz sine through the master drive at 48 kHz.
    fn master_drive_harmonic_share(drive: f32) -> f64 {
        let n = 4_800; // 100 whole periods
        let out: Vec<f64> = (0..n)
            .map(|i| {
                let x = 0.25 * (std::f32::consts::TAU * 1_000.0 * i as f32 / 48_000.0).sin();
                super::apply_drive(x, drive) as f64
            })
            .collect();
        let total: f64 = out.iter().map(|y| y * y).sum::<f64>() / n as f64;
        let (mut re, mut im) = (0.0f64, 0.0f64);
        for (i, y) in out.iter().enumerate() {
            let phase = std::f64::consts::TAU * 1_000.0 * i as f64 / 48_000.0;
            re += y * phase.cos();
            im += y * phase.sin();
        }
        let fundamental = 2.0 * (re * re + im * im) / (n as f64 * n as f64);
        1.0 - fundamental / total
    }

    #[test]
    fn higher_master_drive_saturates_more() {
        let shares = [1.0f32, 2.0, 5.0].map(master_drive_harmonic_share);
        assert!(
            shares[0] < shares[1] && shares[1] < shares[2],
            "harmonic share at drive 1/2/5: {shares:?}"
        );
    }

    #[test]
    fn drive_amount_above_one_reaches_the_drive() {
        // `h01-unclamp-post-drive-amount`: the whole 0–5 range is audible.
        let (one, three, five) = (
            post_chain_drive_rms(1.0, 0.5),
            post_chain_drive_rms(3.0, 0.5),
            post_chain_drive_rms(5.0, 0.5),
        );
        assert!(
            three > one * 1.05 && five > three * 1.05,
            "drive amounts 1/3/5 give RMS {one:.5}/{three:.5}/{five:.5}"
        );
    }

    #[test]
    fn violence_pushes_drive_amount_past_one() {
        let (plain, violent) = (
            post_chain_drive_rms(1.0, 0.5),
            post_chain_drive_rms(1.0, 1.0),
        );
        assert!(
            violent > plain * 1.02,
            "Violence at drive amount 1: RMS {violent:.5} vs {plain:.5}"
        );
    }

    #[test]
    fn brightness_macro_opens_filter() {
        use crate::params::float_param_for_test;

        let mut bright = Corrosion::default();
        Arc::get_mut(&mut bright.params).unwrap().macro_brightness =
            float_param_for_test("Brightness", 1.0, 0.0, 1.0);
        let bias = super::resolve_macro_bias(&bright.params);
        assert!(
            bias.filter_cutoff_factor > 1.5,
            "Brightness at 1.0 should open the filter by > +1 octave: factor={}",
            bias.filter_cutoff_factor
        );
    }

    #[test]
    fn sync_rate_below_threshold_returns_free_running_value() {
        // sync_rate ≈ 0 must pass through the knob unchanged regardless of
        // whether the host reports a tempo.
        let knob = 0.42;
        assert_eq!(
            super::sync_rate_to_delay_time(0.0, Some(120.0), knob),
            knob,
            "sync off should ignore the host tempo"
        );
        assert_eq!(
            super::sync_rate_to_delay_time(0.0, None, knob),
            knob,
            "sync off without tempo also passes through"
        );
    }

    #[test]
    fn sync_rate_without_tempo_falls_back_to_knob() {
        // Even if sync_rate is engaged, hosts that don't report BPM must not
        // silently change the delay.
        let knob = 0.3;
        assert_eq!(
            super::sync_rate_to_delay_time(0.9, None, knob),
            knob,
            "no tempo should fall back to the free-running value"
        );
    }

    #[test]
    fn sync_rate_quarter_note_at_120bpm() {
        // At 120 BPM a quarter note = 0.5 s. The middle of the sync_rate
        // range lands inside the 1/4 band. Normalized delay_time = (0.5 - 0.02) / 0.78 ≈ 0.615.
        let tempo = Some(120.0);
        let synced = super::sync_rate_to_delay_time(0.5, tempo, 0.25);
        let expected = (0.5 - 0.02) / 0.78;
        assert!(
            (synced - expected).abs() < 0.02,
            "1/4 note @ 120 BPM should give normalized delay ≈ {expected}, got {synced}"
        );
    }

    /// The sync parameter's displayed text at `value`.
    fn sync_display(params: &crate::params::CorrosionParams, value: f32) -> String {
        use nih_plug::prelude::Param;
        let normalized = params.sync_rate.preview_normalized(value);
        params
            .sync_rate
            .normalized_value_to_string(normalized, false)
    }

    /// The echo's delay in seconds for a normalized delay time.
    fn echo_seconds(delay_time: f32) -> f32 {
        0.02 + delay_time * 0.78
    }

    #[test]
    fn fresh_instance_has_sync_off() {
        // `h03-default-tempo-sync-off`: with the host reporting 120 BPM, the
        // default sync leaves Delay Time in charge.
        let plugin = Corrosion::default();
        let default = plugin.params.sync_rate.value();
        for knob in [0.1f32, 0.42, 0.9] {
            assert_eq!(
                super::sync_rate_to_delay_time(default, Some(120.0), knob),
                knob,
                "default sync_rate {default} should leave Delay Time {knob} free-running"
            );
        }
    }

    #[test]
    fn sync_display_names_the_division() {
        let plugin = Corrosion::default();
        let params = &plugin.params;
        for (value, text, seconds) in [
            (0.0f32, "Off", None),
            (0.3, "1/8", Some(0.25)),
            // 2/1 is 4 s at 120 BPM: halved to 0.5 s, on the beat.
            (1.0, "2/1", Some(0.5)),
        ] {
            assert_eq!(sync_display(params, value), text, "display at {value}");
            let delay = echo_seconds(super::sync_rate_to_delay_time(value, Some(120.0), 0.42));
            match seconds {
                None => assert!(
                    (delay - echo_seconds(0.42)).abs() < 1e-6,
                    "{value}: free-running"
                ),
                Some(s) => assert!(
                    (delay - s).abs() < 1e-4,
                    "{value}: delay {delay} s, expected {s} s"
                ),
            }
        }
    }

    #[test]
    fn typed_sync_division_round_trips() {
        use nih_plug::prelude::Param;
        let plugin = Corrosion::default();
        let param = &plugin.params.sync_rate;
        let names = std::iter::once("Off").chain(crate::params::SYNC_DIVISIONS.iter().map(|d| d.1));
        for name in names {
            let normalized = param
                .string_to_normalized_value(name)
                .unwrap_or_else(|| panic!("{name} should parse"));
            assert_eq!(param.normalized_value_to_string(normalized, false), name);
        }
    }

    #[test]
    fn sync_display_matches_behaviour_across_the_range() {
        let plugin = Corrosion::default();
        let params = &plugin.params;
        for step in 0..=100 {
            let value = step as f32 / 100.0;
            let shown = sync_display(params, value);
            let expected = match crate::params::sync_division(value) {
                None => "Off",
                Some(i) => crate::params::SYNC_DIVISIONS[i].1,
            };
            assert_eq!(shown, expected, "display at {value}");
            // The division the echo plays at 60 BPM, where one beat is 1 s.
            let delay = echo_seconds(super::sync_rate_to_delay_time(value, Some(60.0), 0.5));
            match crate::params::sync_division(value) {
                None => assert!((delay - echo_seconds(0.5)).abs() < 1e-6),
                Some(i) => {
                    // Halved until it fits in 0.8 s, so it stays on the beat.
                    let beats = crate::params::SYNC_DIVISIONS[i].0;
                    let mut expected = beats;
                    while expected > 0.8 {
                        expected *= 0.5;
                    }
                    assert!(
                        (delay - expected).abs() < 1e-4,
                        "{value}: {delay} s for {beats} beats"
                    );
                }
            }
        }
    }

    #[test]
    fn long_synced_divisions_stay_on_the_beat() {
        // At 120 BPM a beat is 0.5 s. Divisions that fit play as written;
        // longer ones are halved until they fit, landing on 1/4 here.
        let tempo = Some(120.0);
        for (division, beats, expected) in [
            ("1/8", 0.5f32, 0.25f32),
            ("1/4", 1.0, 0.5),
            ("1/2", 2.0, 0.5),
            ("1/1", 4.0, 0.5),
            ("2/1", 8.0, 0.5),
        ] {
            let index = crate::params::SYNC_DIVISIONS
                .iter()
                .position(|d| d.1 == division)
                .unwrap();
            assert_eq!(crate::params::SYNC_DIVISIONS[index].0, beats);
            // The middle of the division's band on the Sync control.
            let bands = crate::params::SYNC_DIVISIONS.len() as f32;
            let off = crate::params::SYNC_OFF_BELOW;
            let value = off + (index as f32 + 0.5) / bands * (1.0 - off);
            let delay = echo_seconds(super::sync_rate_to_delay_time(value, tempo, 0.42));
            assert!(
                (delay - expected).abs() < 1e-4,
                "{division} at 120 BPM: {delay} s, expected {expected} s"
            );
        }
        // At 90 BPM (0.667 s a beat) 1/1 is 2.667 s: halved twice to 0.667 s.
        let value = super::fit_on_the_beat(4.0 * 60.0 / 90.0);
        assert!((value - 60.0 / 90.0).abs() < 1e-5, "{value}");
    }

    #[test]
    fn higher_sync_rate_gives_longer_delay() {
        // The mapping is monotone: a larger sync_rate always picks a longer
        // (or equal) musical division.
        let tempo = Some(120.0);
        let mut prev = 0.0_f32;
        for step in 1..=10 {
            let sync = step as f32 / 10.0;
            let delay = super::sync_rate_to_delay_time(sync, tempo, 0.25);
            assert!(
                delay + 1e-4 >= prev,
                "sync_rate->delay must be monotone non-decreasing: sync={sync}, prev={prev}, delay={delay}"
            );
            prev = delay;
        }
    }

    /// "Bow at Env Amount 0": a held Bow note on a Plate sounds (within
    /// 12 dB of Env Amount 1) instead of going silent, and its force reaches
    /// zero within MSEG Release plus one buffer after the note-off.
    #[test]
    fn bow_at_env_amount_zero_is_audible() {
        use crate::offline::{OfflineNote, PresetRenderer};
        use crate::params::Object;
        use crate::presets::Preset;

        let sr = 48_000usize;
        let render = |amount: f32| {
            let mut p = Preset::from_params("bow", &crate::params::CorrosionParams::default());
            p.exciter = 1;
            p.object = Object::Plate;
            p.extra.env_amount = amount;
            let notes = [
                OfflineNote::on(0, 60, 100.0 / 127.0),
                OfflineNote::off(2 * sr, 60),
            ];
            let out = PresetRenderer::new(&p)
                .render(&notes, sr as u32, 2 * sr)
                .output;
            let held = &out[sr / 10..];
            10.0 * (held
                .iter()
                .map(|&(l, r)| f64::from(l * l + r * r) / 2.0)
                .sum::<f64>()
                / held.len() as f64
                + 1e-20)
                .log10()
        };
        let (flat, full) = (render(0.0), render(1.0));
        assert!(flat > -80.0, "Env Amount 0 is silent ({flat:.1} dBFS)");
        assert!(
            (flat - full).abs() <= 12.0,
            "Env Amount 0 {flat:.1} vs 1 {full:.1} dBFS"
        );

        let mut plugin = Corrosion::default();
        let params = Arc::get_mut(&mut plugin.params).unwrap();
        params.exciter = crate::params::exciter_param(1);
        params.env_amount = crate::params::env_amount_param(0.0);
        let release = params.mseg_release.value();
        handle_note_event(
            &mut plugin,
            NoteEvent::NoteOn {
                timing: 0,
                voice_id: None,
                channel: 0,
                note: 60,
                velocity: 100.0 / 127.0,
            },
        );
        let voice = plugin
            .voice_manager
            .voices_for_test()
            .iter()
            .find(|v| v.is_rendering())
            .expect("voice should be active");
        let mut mseg = voice.mseg_for_test().clone();
        let held: Vec<f32> = (0..2 * sr).map(|_| mseg.process_sample()).collect();
        assert!(
            held[sr..].iter().all(|&x| x > 0.1),
            "the force stopped while held"
        );
        mseg.release();
        let limit = (release * sr as f32) as usize + 512;
        let mut n = 0;
        while mseg.is_active() {
            mseg.process_sample();
            n += 1;
            assert!(n <= limit, "force still running {n} samples after note-off");
        }
    }

    /// "Drone's forced loop at the defaults": a held Bow note on a Plate
    /// returns from the sustain level (0.5) to the peak (0.75) over the
    /// restart glide (2–20 ms), never in one sample.
    #[test]
    fn drone_loop_restart_has_no_step() {
        use crate::params::{play_mode_param, PlayMode};

        let mut plugin = Corrosion::default();
        let params = Arc::get_mut(&mut plugin.params).unwrap();
        params.play_mode = play_mode_param(PlayMode::Drone.to_int());
        params.exciter = crate::params::exciter_param(1);
        params.object = crate::params::object_param(crate::params::Object::Plate.to_int());
        handle_note_event(
            &mut plugin,
            NoteEvent::NoteOn {
                timing: 0,
                voice_id: None,
                channel: 0,
                note: 60,
                velocity: 1.0,
            },
        );
        let voice = plugin
            .voice_manager
            .voices_for_test()
            .iter()
            .find(|v| v.is_rendering())
            .expect("voice should be active");
        let mut mseg = voice.mseg_for_test().clone();
        let sr = 48_000usize;
        let env: Vec<f32> = (0..3 * sr).map(|_| mseg.process_sample()).collect();
        let held = &env[sr / 2..];
        let (lo, hi) = held
            .iter()
            .fold((f32::MAX, f32::MIN), |(a, b), &x| (a.min(x), b.max(x)));
        assert!(
            (lo - 0.5).abs() < 0.01 && (hi - 0.75).abs() < 0.01,
            "range {lo}..{hi}"
        );
        let (mut run, mut longest, mut shortest, mut step) = (0usize, 0usize, usize::MAX, 0.0f32);
        for w in held.windows(2) {
            step = step.max((w[1] - w[0]).abs());
            if w[1] > w[0] {
                run += 1;
            } else if run > 0 {
                longest = longest.max(run);
                shortest = shortest.min(run);
                run = 0;
            }
        }
        assert!(longest > 0, "no restart in 2.5 s");
        assert!(
            shortest >= sr / 500 && longest <= sr / 50,
            "returns to the peak took {shortest}..{longest} samples (2–20 ms)"
        );
        let bound = (hi - lo) / shortest as f32 * 1.001;
        assert!(step <= bound, "largest step {step} (bound {bound})");
    }

    #[test]
    fn drone_mode_forces_mseg_loop_on() {
        // In Drone mode, the friction voice's MSEG must come up with the loop
        // enabled — even if the preset stored loop_mode = 0 (Off).
        use crate::params::{play_mode_param, PlayMode};

        let mut plugin = Corrosion::default();
        Arc::get_mut(&mut plugin.params).unwrap().play_mode =
            play_mode_param(PlayMode::Drone.to_int());
        // Pick a friction exciter (Bow = 1).
        Arc::get_mut(&mut plugin.params).unwrap().exciter = crate::params::exciter_param(1);

        handle_note_event(
            &mut plugin,
            NoteEvent::NoteOn {
                timing: 0,
                voice_id: None,
                channel: 0,
                note: 60,
                velocity: 1.0,
            },
        );

        let voice = plugin
            .voice_manager
            .voices_for_test()
            .iter()
            .find(|v| v.is_rendering())
            .expect("voice should be active");
        assert!(
            voice.mseg_loop_enabled_for_test(),
            "Drone mode should force MSEG loop on for friction voices"
        );
    }
}

/// CLAP plugin format implementation
impl ClapPlugin for Corrosion {
    const CLAP_ID: &'static str = "com.corrosion.corrosion";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Industrial physical modeling synthesizer");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] =
        &[ClapFeature::Instrument, ClapFeature::Synthesizer];
}

/// VST3 plugin format implementation
#[cfg(not(target_arch = "wasm32"))]
impl Vst3Plugin for Corrosion {
    const VST3_CLASS_ID: [u8; 16] = *b"CorrosionAudio01";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] =
        &[Vst3SubCategory::Instrument, Vst3SubCategory::Synth];
}

// Export plugin entry points for CLAP and VST3 hosts. The web build (wasm32)
// has no plugin host, so it exports neither.
#[cfg(not(target_arch = "wasm32"))]
nih_export_clap!(Corrosion);
// nih-plug's VST3 export expands `vst3_com::vtable`, which trips the
// `semicolon_in_expressions_from_non_local_macros` future-incompat lint on
// newer toolchains (Rust 1.99+). The code is upstream's, so the lint is
// allowed on a wrapper module (a lint attribute on the macro call itself is
// ignored). The exported entry point is `#[no_mangle]`, so the module path
// doesn't change the symbol hosts load.
#[cfg(not(target_arch = "wasm32"))]
#[allow(semicolon_in_expressions_from_non_local_macros)]
mod vst3_export {
    use super::Corrosion;
    use nih_plug::prelude::*;

    nih_export_vst3!(Corrosion);
}

#[cfg(test)]
mod vendor_metadata_tests {
    use super::Corrosion;
    use nih_plug::prelude::Plugin;

    /// Hosts show the vendor's site and contact; both used to be empty.
    #[test]
    fn vendor_url_and_email_are_set() {
        assert_eq!(Corrosion::URL, "https://corrosion-vst.org/");
        assert_eq!(Corrosion::EMAIL, "g.martinez@synaptech-solutions.com");
    }
}

/// Offline measurement harness for the C5 post-chain re-routing
/// (OpenSpec change `fix-post-chain-body-routing`). Ignored by default; run
/// with `cargo test --release --no-default-features --lib c5_preset_measurements -- --ignored --nocapture`.
#[cfg(test)]
mod c5_measurements {
    use super::{apply_drive, handle_note_event, resolve_macro_bias, Corrosion, LIMITER_THRESHOLD};
    use crate::dsp::{FemBodyResonator, LadderFilter, LorenzDrive};
    use crate::presets::Preset;
    use nih_plug::prelude::NoteEvent;
    use std::sync::Arc;

    const SAMPLE_RATE: u32 = 48_000;

    /// One preset's measurements: post-chain output peak/RMS and limiter hits
    /// (through the real chain), plus body-vs-dry energies from a replica of
    /// the pre-C5 mono routing.
    pub(crate) struct PresetMeasurement {
        pub name: String,
        pub peak: f32,
        pub rms: f32,
        pub limiter_hits: usize,
        /// Old routing: E(0.7·body) / E(0.3·dry).
        pub old_body_to_dry: f32,
        /// New parallel routing: BODY (0–5) whose body/dry energy ratio
        /// matches `old_body_to_dry`, before clamping to the BODY range.
        pub implied_body: f32,
    }

    pub(crate) fn measure_preset(path: &std::path::Path) -> PresetMeasurement {
        let preset = Preset::load(path).expect("load preset");
        let name = preset.name.clone();
        let mut plugin = Corrosion {
            params: Arc::new(preset.into_params()),
            ..Corrosion::default()
        };
        let params = plugin.params.clone();
        let bias = resolve_macro_bias(&params);
        let body_amount = super::body_mix(params.body.value());
        plugin.apply_post_chain_params(SAMPLE_RATE, None, &bias, body_amount);

        // Replica of the pre-C5 mono filter → drive → body path.
        let sr = SAMPLE_RATE as f32;
        let biased_cutoff =
            (params.filter_cutoff.value() * bias.filter_cutoff_factor).clamp(20.0, 20_000.0);
        let mut filter = LadderFilter::new();
        filter.set_sample_rate(sr);
        filter.set_parameters(
            biased_cutoff,
            params.filter_resonance.value(),
            params.component_tolerance.value(),
        );
        let mut drive = LorenzDrive::new();
        drive.set_sample_rate(sr);
        drive.set_parameters(
            (params.drive_amount.value() + bias.drive_amount_offset).clamp(0.0, 5.0),
            params.bias_starvation.value(),
            (params.chaos_depth.value() + bias.chaos_depth_offset).clamp(0.0, 1.0),
        );
        let mut body = FemBodyResonator::new();
        body.set_sample_rate(sr);
        body.set_parameters(
            params.chassis_material.value(),
            params.chassis_volume.value().max(body_amount),
        );
        // Old body output carried a (0.5 + 0.5·volume) gain the new routing drops.
        let old_body_gain = 0.5 + 0.5 * params.chassis_volume.value().max(body_amount);

        handle_note_event(
            &mut plugin,
            NoteEvent::NoteOn {
                timing: 0,
                voice_id: None,
                channel: 0,
                note: 60,
                velocity: 1.0,
            },
        );

        let master_drive = (params.drive.value() + bias.drive_offset).clamp(0.0, 5.0);
        let width = params.width.value();
        let output = params.output.value();
        let total = SAMPLE_RATE as usize * 2;
        let (mut peak, mut sum_sq, mut hits) = (0.0_f32, 0.0_f64, 0usize);
        let (mut e_dry, mut e_old_body, mut e_driven, mut e_new_body) =
            (0.0_f64, 0.0_f64, 0.0_f64, 0.0_f64);
        for i in 0..total {
            if i == total / 2 {
                handle_note_event(
                    &mut plugin,
                    NoteEvent::NoteOff {
                        timing: 0,
                        voice_id: None,
                        channel: 0,
                        note: 60,
                        velocity: 0.0,
                    },
                );
            }
            let (l, r) = plugin
                .voice_manager
                .process_sample_stereo(SAMPLE_RATE, width);
            let l = apply_drive(l, master_drive);
            let r = apply_drive(r, master_drive);

            let mono = (l + r) * 0.5;
            let driven = drive.process(filter.process(mono));
            let bodied = body.process(driven);
            e_dry += 0.09 * ((l * l + r * r) as f64);
            e_old_body += 0.49 * 2.0 * (bodied * bodied) as f64;
            e_driven += 2.0 * (driven * driven) as f64;
            let unity_body = bodied / old_body_gain;
            e_new_body += 2.0 * (unity_body * unity_body) as f64;

            let (pl, pr) = plugin.post_chain.process(l, r);
            for x in [pl * output, pr * output] {
                if x.abs() > LIMITER_THRESHOLD {
                    hits += 1;
                }
                let x = x.clamp(-LIMITER_THRESHOLD, LIMITER_THRESHOLD);
                peak = peak.max(x.abs());
                sum_sq += (x * x) as f64;
            }
        }
        let old_body_to_dry = (e_old_body / e_dry.max(1e-30)) as f32;
        // amount² · E(new body) / E(driven) = old ratio → BODY = 5 · amount.
        let amount = ((old_body_to_dry as f64) * e_driven / e_new_body.max(1e-30)).sqrt();
        PresetMeasurement {
            name,
            peak,
            rms: (sum_sq / (2 * total) as f64).sqrt() as f32,
            limiter_hits: hits,
            old_body_to_dry,
            implied_body: (5.0 * amount) as f32,
        }
    }

    /// Render one preset through the plugin's output path with BODY forced
    /// to `body` (0–5) and its output scaled by `output_scale`: note 60 at
    /// full velocity, released at 1 s, 2 s total. Returns (peak, rms, limiter
    /// hits).
    pub(crate) fn render_preset(
        path: &std::path::Path,
        body: f32,
        output_scale: f32,
    ) -> (f32, f32, usize) {
        frame_stats(&render_preset_frames(path, body, output_scale))
    }

    /// (peak, rms, limiter hits) of rendered frames, after the hard limiter.
    fn frame_stats(frames: &[(f32, f32)]) -> (f32, f32, usize) {
        let (mut peak, mut sum_sq, mut hits) = (0.0_f32, 0.0_f64, 0usize);
        for x in frames.iter().flat_map(|&(l, r)| [l, r]) {
            if x.abs() > LIMITER_THRESHOLD {
                hits += 1;
            }
            let x = x.clamp(-LIMITER_THRESHOLD, LIMITER_THRESHOLD);
            peak = peak.max(x.abs());
            sum_sq += (x * x) as f64;
        }
        (
            peak,
            (sum_sq / (2 * frames.len()) as f64).sqrt() as f32,
            hits,
        )
    }

    /// The stereo output frames (after `output`, before the limiter) of the
    /// note pattern `render_preset` measures: note on, note off at 1 s, 2 s total.
    pub(crate) fn render_preset_frames(
        path: &std::path::Path,
        body: f32,
        output_scale: f32,
    ) -> Vec<(f32, f32)> {
        render_frames(Preset::load(path).expect("load preset"), body, output_scale)
    }

    /// `preset` with BODY set to `body` (0–5) and its output scaled by
    /// `output_scale`, rendered by the offline renderer (the plugin's own
    /// output path, H13). Returns the frames before the output limiter, so
    /// the level checks can count limiter hits.
    fn render_frames(mut preset: Preset, body: f32, output_scale: f32) -> Vec<(f32, f32)> {
        preset.body = body;
        preset.output *= output_scale;
        let notes = [
            crate::offline::OfflineNote::on(0, 60, 1.0),
            crate::offline::OfflineNote::off(SAMPLE_RATE as usize, 60),
        ];
        crate::offline::render_preset_pre_limiter(&preset, &notes, SAMPLE_RATE, 2.0)
    }

    /// The default patch: BODY whose default-note peak (the
    /// `hosted_normalized_note_velocity_reaches_output_chain` setup: note 60,
    /// velocity 1, 4096 samples) matches the pre-C5 peak of 0.118.
    #[test]
    #[ignore]
    fn c5_default_body() {
        // Through the plugin's own output path (`process_block`, H13); the
        // default output is 1, so the pre-limiter frames are the post chain's.
        let peak_at = |amount: f32| {
            let mut params = crate::params::CorrosionParams::default();
            params.body = crate::params::float_param_for_test("Body", amount * 5.0, 0.0, 5.0);
            crate::offline::PresetRenderer::from_params(params)
                .render(
                    &[crate::offline::OfflineNote::on(0, 60, 1.0)],
                    SAMPLE_RATE,
                    4_096,
                )
                .pre_limiter
                .iter()
                .fold(0.0_f32, |m, &(l, r)| m.max(l.abs()).max(r.abs()))
        };
        let (mut lo, mut hi) = (0.0_f32, 1.0_f32);
        for _ in 0..16 {
            let mid = 0.5 * (lo + hi);
            if peak_at(mid) < 0.118 {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        let amount = 0.5 * (lo + hi);
        println!(
            "DEFAULT body {:.2} → peak {:.4} (BODY 0 peak {:.4}, BODY 5 peak {:.4})",
            amount * 5.0,
            peak_at(amount),
            peak_at(0.0),
            peak_at(1.0)
        );
    }

    /// Each factory preset rendered with its stored BODY and output:
    /// (name, BODY 0–5, stored output, peak, rms, limiter hits).
    fn preset_levels() -> Vec<(String, f32, f32, f32, f32, usize)> {
        factory_preset_paths()
            .into_iter()
            .map(|path| {
                let preset = Preset::load(&path).unwrap();
                let (peak, rms, hits) = render_preset(&path, preset.body, 1.0);
                (preset.name, preset.body, preset.output, peak, rms, hits)
            })
            .collect()
    }

    fn median(mut xs: Vec<f32>) -> f32 {
        xs.sort_by(f32::total_cmp);
        xs[xs.len() / 2]
    }

    /// The light level pass for the placeholder presets
    /// (`normalize-object-loudness`, design Decision 4). Keeps each preset's
    /// output unless it hits the limiter (trimmed in 5 % steps until it
    /// doesn't) or its RMS is more than 12 dB below the median (raised to
    /// 12 dB below). Prints the seeder's `PRESET_LEVELS` table.
    ///
    /// An output above 1 is a raise from an earlier pass, so it starts from
    /// 1 again and the floor rule re-derives it (`resolve-exciter-tradeoffs`:
    /// the raises compensated for exciters that are now at a common level).
    #[test]
    #[ignore]
    fn preset_levels_table() {
        let levels: Vec<_> = preset_levels()
            .into_iter()
            .map(|(name, body, output, peak, rms, hits)| {
                if output > 1.0 {
                    let path = factory_preset_paths()
                        .into_iter()
                        .find(|p| Preset::load(p).unwrap().name == name)
                        .unwrap();
                    let (peak, rms, hits) = render_preset(&path, body, 1.0 / output);
                    (name, body, 1.0, peak, rms, hits)
                } else {
                    (name, body, output, peak, rms, hits)
                }
            })
            .collect();
        let floor = median(levels.iter().map(|l| l.4).collect()) * 10f32.powf(-12.0 / 20.0);
        println!("LEVELS // median floor {floor:.5}");
        for (name, body, output, peak0, rms0, hits0) in levels {
            let path = factory_preset_paths()
                .into_iter()
                .find(|p| Preset::load(p).unwrap().name == name)
                .unwrap();
            let stored = Preset::load(&path).unwrap().output;
            // `render_preset` scales the stored output; start from `output`.
            let mut scale = output / stored;
            if rms0 < floor {
                scale *= floor / rms0.max(1e-9);
            }
            let mut result = render_preset(&path, body, scale);
            let mut steps = 0;
            while result.2 > 0 && steps < 200 {
                scale *= 0.95;
                result = render_preset(&path, body, scale);
                steps += 1;
            }
            let out = ((stored * scale) * 1000.0).round() / 1000.0;
            println!(
                "LEVELS (\"{name}\", {body:.2}, {out:.3}), // rms {:.5} (was {rms0:.5}), peak {:.4} (was {peak0:.4}), hits {} (was {hits0})",
                result.1, result.0, result.2
            );
        }
    }

    /// The factory presets' levels are sane: a held middle C at full
    /// velocity keeps at most 1 % of its samples above the limiter threshold
    /// and sits no more than 12 dB below the median RMS.
    ///
    /// The note is held, not released at 1 s as in the placeholder bank's
    /// pass: releasing Bow, Stiff Point Scrape or Corrugated Drag snaps the
    /// resonator free, up to +37 dB over the held note
    /// (`reorganize-factory-presets` design, Measurements; a Release Snap
    /// control is proposed in `docs/BACKLOG.md`).
    #[test]
    #[ignore]
    fn preset_levels_are_sane() {
        // Kits are silent on C4; their pads are levelled one by one
        // (`presets::factory::tests::every_drum_pad_meets_the_quality_floor`).
        let levels: Vec<(String, f32, f32, usize)> = factory_preset_paths()
            .into_iter()
            .map(|path| Preset::load(&path).unwrap())
            .filter(|preset| preset.play_mode != crate::params::PlayMode::Kit.to_int())
            .map(|preset| {
                let notes = [crate::offline::OfflineNote::on(0, 60, 1.0)];
                let frames =
                    crate::offline::render_preset_pre_limiter(&preset, &notes, SAMPLE_RATE, 2.0);
                let (peak, rms, hits) = frame_stats(&frames);
                (preset.name, peak, rms, hits)
            })
            .collect();
        let samples = 2 * 2 * SAMPLE_RATE as usize;
        let median_rms = median(levels.iter().map(|l| l.2).collect());
        let mut failures = Vec::new();
        for (name, peak, rms, hits) in &levels {
            let below = 20.0 * (rms / median_rms).log10();
            println!(
                "SANE {name}: rms {rms:.5} ({below:+.1} dB vs median), peak {peak:.4}, hits {hits}"
            );
            if *hits as f32 > 0.01 * samples as f32 {
                failures.push(format!("{name}: {hits} limiter hits (> 1 %)"));
            }
            if below < -12.0 - 0.1 {
                failures.push(format!("{name}: {below:+.1} dB below the median"));
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }

    /// Every preset file under `presets/factory`, in all its folders, sorted.
    pub(crate) fn factory_preset_paths() -> Vec<std::path::PathBuf> {
        preset_paths_under(concat!(env!("CARGO_MANIFEST_DIR"), "/presets/factory"))
    }

    /// The 50 presets of the old placeholder bank, kept as test fixtures
    /// (`tests/fixtures/presets/legacy`), sorted.
    pub(crate) fn legacy_preset_paths() -> Vec<std::path::PathBuf> {
        preset_paths_under(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/presets/legacy"
        ))
    }

    fn preset_paths_under(dir: &str) -> Vec<std::path::PathBuf> {
        fn walk(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
            for entry in std::fs::read_dir(dir).expect("read preset folder") {
                let path = entry.expect("dir entry").path();
                if path.is_dir() {
                    walk(&path, out);
                } else if path.extension().is_some_and(|e| e == "corrosion-preset") {
                    out.push(path);
                }
            }
        }
        let mut paths = Vec::new();
        walk(std::path::Path::new(dir), &mut paths);
        paths.sort();
        paths
    }

    #[test]
    #[ignore]
    fn c5_preset_measurements() {
        println!("| preset | peak | rms | limiter hits | old body/dry | implied BODY |");
        println!("|---|---|---|---|---|---|");
        for path in factory_preset_paths() {
            let m = measure_preset(&path);
            println!(
                "| {} | {:.4} | {:.5} | {} | {:.3} | {:.2} |",
                m.name, m.peak, m.rms, m.limiter_hits, m.old_body_to_dry, m.implied_body
            );
        }
    }

    /// C6 audition numbers for the factory presets that use Space = Spring:
    /// level, and for the spring's own contribution (render minus the same
    /// render with space amount 0) its L/R balance and correlation and its
    /// share of the output, plus the spring's first-echo delay.
    #[test]
    #[ignore]
    fn c6_spring_preset_measurements() {
        let spring_presets: Vec<_> = legacy_preset_paths()
            .into_iter()
            .filter(|p| Preset::load(p).unwrap().into_params().space_mode.value() == 2)
            .collect();
        assert_eq!(spring_presets.len(), 2, "expected two Spring presets");
        println!("| preset | peak | rms | limiter hits | spring/output (dB) | spring side/mid (dB) | spring L/R corr | first echo (ms) |");
        println!("|---|---|---|---|---|---|---|---|");
        for path in spring_presets {
            let preset = Preset::load(&path).unwrap();
            let frames = render_preset_frames(&path, preset.body, 1.0);
            let (peak, rms, hits) = frame_stats(&frames);
            let mut dry_preset = Preset::load(&path).unwrap();
            dry_preset.extra.space_amount = 0.0;
            let dry = render_frames(dry_preset, preset.body, 1.0);
            let wet: Vec<(f32, f32)> = frames
                .iter()
                .zip(&dry)
                .map(|(&(l, r), &(dl, dr))| (l - dl, r - dr))
                .collect();
            let energy = |xs: &[(f32, f32)]| -> f64 {
                xs.iter().map(|&(l, r)| (l * l + r * r) as f64).sum()
            };
            let spring_share_db = 10.0 * (energy(&wet) / energy(&frames).max(1e-30)).log10();

            let (mut e_mid, mut e_side, mut lr, mut ll, mut rr) = (0.0f64, 0.0, 0.0, 0.0, 0.0);
            for &(l, r) in &wet {
                let (l, r) = (l as f64, r as f64);
                e_mid += (0.5 * (l + r)).powi(2);
                e_side += (0.5 * (l - r)).powi(2);
                lr += l * r;
                ll += l * l;
                rr += r * r;
            }
            let side_mid_db = 10.0 * (e_side / e_mid.max(1e-30)).log10();
            let corr = lr / (ll * rr).sqrt().max(1e-30);

            // First-echo delay: an impulse through this preset's post chain,
            // with the spring on minus off. The two are identical until the
            // spring's first echo returns.
            let impulse_mid = |space_amount: f32| -> Vec<f32> {
                let mut p = Preset::load(&path).unwrap();
                p.extra.space_amount = space_amount;
                let mut plugin = Corrosion {
                    params: Arc::new(p.into_params()),
                    ..Corrosion::default()
                };
                let params = plugin.params.clone();
                let bias = resolve_macro_bias(&params);
                plugin.apply_post_chain_params(SAMPLE_RATE, None, &bias, preset.body / 5.0);
                (0..SAMPLE_RATE as usize / 4)
                    .map(|i| {
                        let x = if i == 0 { 0.1 } else { 0.0 };
                        let (l, r) = plugin.post_chain.process(x, x);
                        0.5 * (l + r)
                    })
                    .collect()
            };
            let space_amount = preset.extra.space_amount;
            let first_echo = impulse_mid(space_amount)
                .iter()
                .zip(&impulse_mid(0.0))
                .position(|(a, b)| a != b)
                .expect("spring never echoed");
            let echo_ms = first_echo as f32 * 1_000.0 / SAMPLE_RATE as f32;
            println!(
                "| {} | {peak:.4} | {rms:.5} | {hits} | {spring_share_db:.1} | {side_mid_db:.1} | {corr:.3} | {echo_ms:.1} |",
                preset.name
            );
        }
    }
}

/// The output ceiling in both limiter modes (`h07-hard-limiter-honors-analog-ceiling`).
#[cfg(test)]
mod output_ceiling_tests {
    use super::{Corrosion, LIMITER_THRESHOLD};
    use crate::params::{limiter_mode_param, CorrosionParams};
    use nih_plug::prelude::{FloatParam, FloatRange};
    use std::sync::Arc;

    const SAMPLE_RATE: u32 = 48_000;

    /// A full-velocity C4 through the whole plugin path (voices, master
    /// drive, post chain, output gain, limiter; `process_block`) at `ceiling`,
    /// output `gain` and
    /// limiter `mode`: half a second, 48 kHz.
    fn render(ceiling: f32, gain: f32, mode: i32) -> Vec<(f32, f32)> {
        let params = CorrosionParams {
            analog_ceiling: FloatParam::new(
                "Analog Ceiling",
                ceiling,
                FloatRange::Linear { min: 0.5, max: 1.0 },
            ),
            limiter_mode: limiter_mode_param(mode),
            output: crate::params::float_param_for_test("Output", gain, 0.0, 100.0),
            // The patch these ceilings were measured on: the default before
            // `default-patch-decay` (BODY 2.62).
            body: crate::params::body_param(2.62),
            ..CorrosionParams::default()
        };
        crate::offline::PresetRenderer::from_params(params)
            .render(
                &[crate::offline::OfflineNote::on(0, 60, 1.0)],
                SAMPLE_RATE,
                SAMPLE_RATE as usize / 2,
            )
            .output
    }

    fn peak(frames: &[(f32, f32)]) -> f32 {
        frames
            .iter()
            .fold(0.0f32, |m, &(l, r)| m.max(l.abs()).max(r.abs()))
    }

    #[test]
    fn hard_mode_stays_under_a_low_ceiling() {
        let peak = peak(&render(0.5, 4.0, 0));
        assert!(peak <= 0.5, "Hard, ceiling 0.5, gain 4: peak {peak:.4}");
    }

    #[test]
    fn both_limiter_modes_reach_the_same_ceiling() {
        for (mode, name) in [(0, "Hard"), (1, "Lookahead")] {
            let peak = peak(&render(0.7, 4.0, mode));
            assert!(
                (0.65..=0.7).contains(&peak),
                "{name}, ceiling 0.7: peak {peak:.4}, expected 0.65..=0.7"
            );
        }
    }

    #[test]
    fn factory_preset_is_bit_identical_at_the_default_ceiling() {
        let path = &super::c5_measurements::legacy_preset_paths()[0];
        let preset = crate::presets::Preset::load(path).expect("load preset");
        assert_eq!(preset.extra.analog_ceiling, LIMITER_THRESHOLD);
        assert_eq!(preset.extra.limiter_mode, 0);
        let mut plugin = Corrosion {
            params: Arc::new(preset.into_params()),
            ..Corrosion::default()
        };
        let (mode, threshold) = plugin.configure_output_limiters(SAMPLE_RATE);
        let block = super::BlockSetup {
            sample_rate: SAMPLE_RATE,
            width: 1.0,
            limiter_mode: mode,
            limiter_threshold: threshold,
        };
        // Frames after output gain, before the limiter. Output ×4 so the
        // clamp is exercised, not just passed through.
        let frames = super::c5_measurements::render_preset_frames(path, 2.5, 4.0);
        let mut over = 0;
        for &(l, r) in &frames {
            let (ol, or) = plugin.limit_frame(l, r, &block);
            let fixed = (
                l.clamp(-LIMITER_THRESHOLD, LIMITER_THRESHOLD),
                r.clamp(-LIMITER_THRESHOLD, LIMITER_THRESHOLD),
            );
            assert_eq!(
                (ol.to_bits(), or.to_bits()),
                (fixed.0.to_bits(), fixed.1.to_bits()),
                "{}: output differs from a fixed {LIMITER_THRESHOLD} clamp",
                path.display()
            );
            if l.abs() > LIMITER_THRESHOLD || r.abs() > LIMITER_THRESHOLD {
                over += 1;
            }
        }
        assert!(over > 0, "{}: no sample reached the clamp", path.display());
    }
}

/// Host-state migration (`h09-route-envelope-to-strike-position`).
#[cfg(test)]
mod host_state_tests {
    use super::Corrosion;
    use nih_plug::prelude::{Param, Plugin, PluginState};
    use nih_plug::wrapper::state::ParamValue;

    fn state(params: &[(&str, f32)]) -> PluginState {
        PluginState {
            version: "0.2.0".into(),
            params: params
                .iter()
                .map(|&(id, v)| (id.to_string(), ParamValue::F32(v)))
                .collect(),
            fields: Default::default(),
        }
    }

    fn f32_param(state: &PluginState, id: &str) -> f32 {
        match state.params.get(id) {
            Some(&ParamValue::F32(v)) => v,
            other => panic!("{id}: {other:?}"),
        }
    }

    #[test]
    fn old_host_state_keeps_its_wander() {
        let mut saved = state(&[("position_envelope", 0.5), ("position_wander", 0.3)]);
        Corrosion::filter_state(&mut saved);
        assert!((f32_param(&saved, "position_wander_rate") - 2.55).abs() < 1e-5);
        assert_eq!(f32_param(&saved, "position_envelope"), 0.0);
        // Old state also predates the wander's half-value depth, so its
        // value is doubled (the same depth; `fix-internals-wiki-findings`).
        assert_eq!(f32_param(&saved, "position_wander"), 0.6);
    }

    #[test]
    fn current_host_state_is_left_alone() {
        let mut saved = state(&[("position_envelope", 0.5), ("position_wander_rate", 1.5)]);
        Corrosion::filter_state(&mut saved);
        assert_eq!(f32_param(&saved, "position_wander_rate"), 1.5);
        assert_eq!(f32_param(&saved, "position_envelope"), 0.5);
    }

    #[test]
    fn old_host_state_keeps_its_onset_level() {
        // `m01-m04-m05-clarify-parameters` (M1): Onset used to set the onset
        // stage's level too (clamped to 0–1).
        let mut saved = state(&[("mseg_onset", 0.4)]);
        Corrosion::filter_state(&mut saved);
        assert_eq!(f32_param(&saved, "mseg_onset"), 0.4);
        assert_eq!(f32_param(&saved, "mseg_onset_level"), 0.4);
    }

    #[test]
    fn old_host_state_keeps_its_release_snap() {
        let mut old = state(&[("exciter_pressure", 0.4)]);
        Corrosion::filter_state(&mut old);
        assert_eq!(f32_param(&old, "release_snap"), 1.0);
        let mut current = state(&[("release_snap", 0.3)]);
        Corrosion::filter_state(&mut current);
        assert_eq!(f32_param(&current, "release_snap"), 0.3);
    }

    #[test]
    fn current_host_onset_level_is_left_alone() {
        let mut saved = state(&[("mseg_onset", 0.4), ("mseg_onset_level", 0.2)]);
        Corrosion::filter_state(&mut saved);
        assert_eq!(f32_param(&saved, "mseg_onset_level"), 0.2);
    }

    #[test]
    fn old_project_keeps_its_output_gain() {
        // The host stores Output's plain value, the gain, so the taper change
        // keeps a saved project's level (`m01-m04-m05-clarify-parameters`).
        let mut saved = state(&[("output", 2.0)]);
        Corrosion::filter_state(&mut saved);
        assert_eq!(f32_param(&saved, "output"), 2.0);
        let params = crate::params::CorrosionParams::default();
        let restored = params
            .output
            .preview_plain(params.output.preview_normalized(2.0));
        assert!((restored - 2.0).abs() < 1e-4, "restored gain {restored}");
    }

    #[test]
    fn old_host_state_loads_the_old_clipper() {
        // `add-asymmetric-diode-stage`: state saved before Diode Asymmetry
        // gets the hard, symmetric knee closest to the old clipper.
        let mut saved = state(&[("diode_softness", 0.7)]);
        Corrosion::filter_state(&mut saved);
        assert_eq!(f32_param(&saved, "diode_softness"), 0.0);
        assert_eq!(f32_param(&saved, "diode_asymmetry"), 0.0);
    }

    #[test]
    fn current_host_diode_state_is_left_alone() {
        let mut saved = state(&[("diode_softness", 0.7), ("diode_asymmetry", 0.4)]);
        Corrosion::filter_state(&mut saved);
        assert_eq!(f32_param(&saved, "diode_softness"), 0.7);
        assert_eq!(f32_param(&saved, "diode_asymmetry"), 0.4);
    }

    #[test]
    fn host_state_without_position_envelope_is_left_alone() {
        let mut saved = state(&[("position_wander", 0.3)]);
        Corrosion::filter_state(&mut saved);
        assert!(!saved.params.contains_key("position_wander_rate"));
    }
}

/// `m03-m20-start-at-host-rate-and-report-latency`: latency reported at
/// initialization, and voices rated before they play.
#[cfg(test)]
pub(crate) mod host_rate_and_latency_tests {
    use super::Corrosion;
    use crate::offline::{OfflineNote, PresetRenderer};
    use crate::params::{exciter_param, limiter_mode_param, CorrosionParams};
    use nih_plug::prelude::*;
    use std::cell::RefCell;
    use std::sync::Arc;

    /// An `InitContext` that records every latency the plugin reports.
    #[derive(Default)]
    struct RecordingInit {
        latencies: RefCell<Vec<u32>>,
    }

    impl InitContext<Corrosion> for RecordingInit {
        fn plugin_api(&self) -> PluginApi {
            PluginApi::Vst3
        }
        fn execute(&self, _task: ()) {}
        fn set_latency_samples(&self, samples: u32) {
            self.latencies.borrow_mut().push(samples);
        }
        fn set_current_voice_capacity(&self, _capacity: u32) {}
    }

    fn buffer_config(sample_rate: f32) -> BufferConfig {
        BufferConfig {
            sample_rate,
            min_buffer_size: None,
            max_buffer_size: 512,
            process_mode: ProcessMode::Realtime,
        }
    }

    pub(crate) fn initialized(params: CorrosionParams, sample_rate: f32) -> (Corrosion, Vec<u32>) {
        let mut plugin = Corrosion {
            params: Arc::new(params),
            ..Corrosion::default()
        };
        let mut init = RecordingInit::default();
        assert!(plugin.initialize(
            &Corrosion::AUDIO_IO_LAYOUTS[0],
            &buffer_config(sample_rate),
            &mut init
        ));
        let latencies = init.latencies.into_inner();
        (plugin, latencies)
    }

    fn with_limiter(mode: i32) -> CorrosionParams {
        CorrosionParams {
            limiter_mode: limiter_mode_param(mode),
            ..CorrosionParams::default()
        }
    }

    /// Spec "Session restored with Lookahead".
    #[test]
    fn lookahead_latency_is_reported_at_initialization() {
        let (mut plugin, latencies) = initialized(with_limiter(1), 48_000.0);
        assert_eq!(
            latencies,
            vec![crate::dsp::LOOKAHEAD_LIMITER_SAMPLES as u32]
        );
        // The first block has nothing further to report.
        assert_eq!(plugin.latency_change(1), None);
    }

    /// Spec "Session restored with Hard".
    #[test]
    fn hard_limiter_reports_no_latency_at_initialization() {
        let (_, latencies) = initialized(with_limiter(0), 48_000.0);
        assert!(latencies.iter().all(|&l| l == 0), "reported {latencies:?}");
    }

    /// Spec "Mode changed while playing": reported once, at the first block
    /// with the new mode.
    #[test]
    fn mode_change_while_playing_is_reported_once() {
        let (mut plugin, _) = initialized(with_limiter(0), 48_000.0);
        assert_eq!(plugin.latency_change(0), None);
        assert_eq!(
            plugin.latency_change(1),
            Some(crate::dsp::LOOKAHEAD_LIMITER_SAMPLES as u32)
        );
        assert_eq!(plugin.latency_change(1), None);
        assert_eq!(plugin.latency_change(0), Some(0));
    }

    /// A renderer for `params` whose plugin was initialized at `sample_rate`
    /// (as a host does before playback) and, when `primed`, has already
    /// played a note at that rate and been reset.
    fn renderer(params: CorrosionParams, sample_rate: u32, primed: bool) -> PresetRenderer {
        let mut renderer = PresetRenderer::from_params(params);
        let mut init = RecordingInit::default();
        assert!(renderer.plugin_mut().initialize(
            &Corrosion::AUDIO_IO_LAYOUTS[0],
            &buffer_config(sample_rate as f32),
            &mut init
        ));
        if primed {
            let _ = renderer.render(&[OfflineNote::on(0, 60, 1.0)], sample_rate, 1_024);
            renderer.plugin_mut().reset();
        }
        renderer
    }

    /// Spec "First note at 96 kHz": a note renders the same samples on a
    /// voice that has never played as on one that has played at that rate.
    #[test]
    fn first_note_does_not_depend_on_voice_history() {
        let mut differing = Vec::new();
        for exciter in 1..=16 {
            let params = || CorrosionParams {
                exciter: exciter_param(exciter),
                ..CorrosionParams::default()
            };
            let notes = [OfflineNote::on(0, 60, 1.0)];
            let fresh = renderer(params(), 96_000, false)
                .render(&notes, 96_000, 4_096)
                .pre_limiter;
            let primed = renderer(params(), 96_000, true)
                .render(&notes, 96_000, 4_096)
                .pre_limiter;
            if let Some(first) = fresh.iter().zip(&primed).position(|(a, b)| a != b) {
                differing.push(format!("exciter {exciter} from frame {first}"));
            }
        }
        assert!(
            differing.is_empty(),
            "fresh and primed renders differ: {differing:?}"
        );
    }

    /// Spec "Bend before the first sample", checked on the bank itself: after
    /// a note-on and a +2-semitone bend, before any sample is rendered, every
    /// mode's pole angle is its bent frequency's angle at 44.1 kHz.
    #[test]
    fn bend_before_first_sample_tunes_the_poles_for_the_host_rate() {
        let offsets = bent_pole_errors(true);
        assert!(
            offsets.iter().all(|&cents| cents <= 0.05),
            "pole angles off by up to {:.3} cents",
            offsets.iter().cloned().fold(0.0, f64::max)
        );
    }

    /// Pole-angle error, in cents, of every mode of a note bent +2 semitones
    /// before its first sample at 44.1 kHz, on a plugin that was (or wasn't)
    /// initialized at that rate.
    fn bent_pole_errors(initialize: bool) -> Vec<f64> {
        let mut renderer = if initialize {
            renderer(CorrosionParams::default(), 44_100, false)
        } else {
            PresetRenderer::from_params(CorrosionParams::default())
        };
        let plugin = renderer.plugin_mut();
        super::handle_note_event(
            plugin,
            NoteEvent::NoteOn {
                timing: 0,
                voice_id: None,
                channel: 0,
                note: 60,
                velocity: 1.0,
            },
        );
        super::handle_note_event(
            plugin,
            NoteEvent::MidiPitchBend {
                timing: 0,
                channel: 0,
                value: 1.0,
            },
        );
        let voice = plugin
            .voice_manager
            .voices_for_test()
            .iter()
            .find(|v| v.is_active())
            .expect("a voice plays the note");
        voice
            .resonator_for_test()
            .mode_tuning_for_test()
            .filter_map(|(frequency, angle)| {
                let expected = std::f64::consts::TAU * frequency as f64 / 44_100.0;
                (expected < std::f64::consts::PI)
                    .then(|| (angle / expected).ln().abs() / std::f64::consts::LN_2 * 1200.0)
            })
            .collect()
    }

    /// Spec "Bend before the first sample": a bend in the same block as the
    /// note-on, before its first sample, is applied at the host's rate. A
    /// voice that has played at 44.1 kHz is the reference.
    #[test]
    fn bend_before_first_sample_uses_the_host_rate() {
        let render = |primed: bool| {
            let mut renderer = renderer(CorrosionParams::default(), 44_100, primed);
            let plugin = renderer.plugin_mut();
            super::handle_note_event(
                plugin,
                NoteEvent::NoteOn {
                    timing: 0,
                    voice_id: None,
                    channel: 0,
                    note: 60,
                    velocity: 1.0,
                },
            );
            super::handle_note_event(
                plugin,
                NoteEvent::MidiPitchBend {
                    timing: 0,
                    channel: 0,
                    value: 1.0,
                },
            );
            renderer.render(&[], 44_100, 4_096).pre_limiter
        };
        let (fresh, primed) = (render(false), render(true));
        let first = fresh.iter().zip(&primed).position(|(a, b)| a != b);
        assert_eq!(first, None, "the bent note differs from frame {first:?}");
    }
}

/// `m13-sustain-pedal-and-panic`: the sustain pedal and the channel-mode
/// messages (All Notes Off, All Sound Off, Reset All Controllers).
#[cfg(test)]
mod midi_control_tests {
    use crate::offline::PresetRenderer;
    use crate::params::CorrosionParams;
    use crate::presets::Preset;
    use nih_plug::prelude::NoteEvent;

    const SR: u32 = 48_000;
    /// Event frames are multiples of the offline block size, so events land
    /// at block starts exactly as a host would deliver them there.
    const BLOCK: usize = crate::offline::OFFLINE_BLOCK_SIZE;

    #[derive(Clone, Copy, Debug)]
    enum Act {
        On(u8),
        Off(u8),
        Cc(u8, f32),
    }

    fn apply(plugin: &mut crate::Corrosion, act: Act) {
        let event = match act {
            Act::On(note) => NoteEvent::NoteOn {
                timing: 0,
                voice_id: None,
                channel: 0,
                note,
                velocity: 1.0,
            },
            Act::Off(note) => NoteEvent::NoteOff {
                timing: 0,
                voice_id: None,
                channel: 0,
                note,
                velocity: 0.0,
            },
            Act::Cc(cc, value) => NoteEvent::MidiCC {
                timing: 0,
                channel: 0,
                cc,
                value,
            },
        };
        super::handle_note_event(plugin, event);
    }

    /// Render `blocks` blocks of `renderer`, applying each `(block, act)` at
    /// the start of its block. Returns the frames before the limiter.
    fn script(
        mut renderer: PresetRenderer,
        blocks: usize,
        acts: &[(usize, Act)],
    ) -> (Vec<(f32, f32)>, PresetRenderer) {
        let mut out = Vec::with_capacity(blocks * BLOCK);
        for block in 0..blocks {
            for &(at, act) in acts {
                if at == block {
                    apply(renderer.plugin_mut(), act);
                }
            }
            out.extend(renderer.render(&[], SR, BLOCK).pre_limiter);
        }
        (out, renderer)
    }

    fn default_renderer() -> PresetRenderer {
        PresetRenderer::from_params(CorrosionParams::default())
    }

    /// A bowed (sustaining) patch: unlike a strike, its sound changes when
    /// the key is released, so the pedal's effect is audible.
    fn bowed_renderer() -> PresetRenderer {
        PresetRenderer::from_params(CorrosionParams {
            exciter: crate::params::exciter_param(1),
            ..CorrosionParams::default()
        })
    }

    fn assert_identical(a: &[(f32, f32)], b: &[(f32, f32)], what: &str) {
        assert_eq!(a.len(), b.len());
        let first = a.iter().zip(b).position(|(x, y)| x != y);
        assert_eq!(first, None, "{what}: renders differ from frame {first:?}");
    }

    const PEDAL_DOWN: Act = Act::Cc(64, 1.0);
    const PEDAL_UP: Act = Act::Cc(64, 0.0);
    const CHORD: [u8; 3] = [60, 64, 67];

    /// Spec "Chord held by the pedal": keys released under the pedal sound
    /// as if held until the pedal lifts, then release.
    #[test]
    fn pedal_holds_a_released_chord() {
        let mut pedal = vec![(0, PEDAL_DOWN)];
        let mut held = Vec::new();
        for n in CHORD {
            pedal.push((1, Act::On(n)));
            pedal.push((10, Act::Off(n)));
            held.push((1, Act::On(n)));
            held.push((94, Act::Off(n)));
        }
        pedal.push((94, PEDAL_UP));
        let (with_pedal, _) = script(bowed_renderer(), 188, &pedal);
        let (keys_held, _) = script(bowed_renderer(), 188, &held);
        assert_identical(&with_pedal, &keys_held, "pedal-held chord vs keys held");
    }

    /// Spec "Key still down when the pedal lifts".
    #[test]
    fn key_held_through_pedal_up_keeps_sounding() {
        let acts = [
            (0, PEDAL_DOWN),
            (1, Act::On(60)),
            (40, PEDAL_UP),
            (90, Act::Off(60)),
        ];
        let (with_pedal, _) = script(bowed_renderer(), 140, &acts);
        let (no_pedal, _) = script(
            bowed_renderer(),
            140,
            &[(1, Act::On(60)), (90, Act::Off(60))],
        );
        assert_identical(&with_pedal, &no_pedal, "key held across pedal-up");
    }

    /// Spec "Pedal up without notes": a released tail is unaffected.
    #[test]
    fn pedal_without_held_notes_changes_nothing() {
        let tail = [(0, Act::On(60)), (2, Act::Off(60))];
        let mut with_pedal = tail.to_vec();
        with_pedal.extend([(10, PEDAL_DOWN), (30, PEDAL_UP)]);
        let (a, _) = script(bowed_renderer(), 60, &tail);
        let (b, _) = script(bowed_renderer(), 60, &with_pedal);
        assert_identical(&a, &b, "tail with and without an empty pedal");
    }

    /// Spec "Repeated note under the pedal": at most one pedal-held voice per
    /// note, and the last strike is still held by the pedal.
    #[test]
    fn repeated_note_under_the_pedal_keeps_one_voice() {
        let mut renderer = bowed_renderer();
        let pedal_held = |renderer: &mut PresetRenderer| {
            renderer
                .plugin_mut()
                .voice_manager
                .voices_for_test()
                .iter()
                .filter(|v| v.is_pedal_held() && v.note() == 60)
                .count()
        };
        apply(renderer.plugin_mut(), PEDAL_DOWN);
        for strike in 0..10 {
            for act in [Act::On(60), Act::Off(60)] {
                apply(renderer.plugin_mut(), act);
                let _ = renderer.render(&[], SR, BLOCK);
                let held = pedal_held(&mut renderer);
                assert!(
                    held <= 1,
                    "strike {strike}, {act:?}: {held} pedal-held voices"
                );
            }
        }
        let active = renderer
            .plugin_mut()
            .voice_manager
            .voices_for_test()
            .iter()
            .filter(|v| v.is_active() && v.note() == 60)
            .count();
        assert_eq!(active, 1, "the last strike is still held by the pedal");
    }

    /// `Plugin::reset` lifts the pedal (design decision 8): after a reset, a
    /// key-up releases its note even though the pedal went down before.
    #[test]
    fn plugin_reset_lifts_the_pedal() {
        use nih_plug::prelude::Plugin;
        let mut renderer = bowed_renderer();
        apply(renderer.plugin_mut(), PEDAL_DOWN);
        renderer.plugin_mut().reset();
        assert!(!renderer.plugin_mut().voice_manager.sustain_down());
        apply(renderer.plugin_mut(), Act::On(60));
        let _ = renderer.render(&[], SR, BLOCK);
        apply(renderer.plugin_mut(), Act::Off(60));
        let active = renderer
            .plugin_mut()
            .voice_manager
            .voices_for_test()
            .iter()
            .filter(|v| v.is_active())
            .count();
        assert_eq!(active, 0, "the note is held after a reset");
    }

    /// Spec "Stuck notes": All Notes Off releases every held key at once.
    #[test]
    fn all_notes_off_releases_held_keys() {
        let notes = [48u8, 55, 60, 64];
        let mut cc = Vec::new();
        let mut offs = Vec::new();
        for n in notes {
            cc.push((1, Act::On(n)));
            offs.push((1, Act::On(n)));
            offs.push((20, Act::Off(n)));
        }
        cc.push((20, Act::Cc(123, 0.0)));
        let (a, _) = script(bowed_renderer(), 60, &cc);
        let (b, _) = script(bowed_renderer(), 60, &offs);
        assert_identical(&a, &b, "All Notes Off vs four note-offs");
    }

    /// Spec "Pedal down": All Notes Off doesn't override the pedal.
    #[test]
    fn all_notes_off_respects_the_pedal() {
        let notes = [48u8, 55, 60, 64];
        let mut cc = vec![(0, PEDAL_DOWN)];
        let mut held = Vec::new();
        for n in notes {
            cc.push((1, Act::On(n)));
            held.push((1, Act::On(n)));
            held.push((60, Act::Off(n)));
        }
        cc.push((20, Act::Cc(123, 0.0)));
        cc.push((60, PEDAL_UP));
        let (a, _) = script(bowed_renderer(), 100, &cc);
        let (b, _) = script(bowed_renderer(), 100, &held);
        assert_identical(
            &a,
            &b,
            "All Notes Off under the pedal vs keys held to pedal-up",
        );
    }

    fn space_renderer() -> PresetRenderer {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/presets/legacy/plate_resonance_bath.corrosion-preset"
        );
        PresetRenderer::new(&Preset::load(std::path::Path::new(path)).expect("load preset"))
    }

    /// Spec "Panic with a reverb tail": silence within 10 ms, by a fade, and
    /// silence until a new note.
    #[test]
    fn all_sound_off_fades_to_silence() {
        let panic_block = 40;
        let acts = [
            (0, Act::On(48)),
            (0, Act::On(60)),
            (10, Act::Off(48)),
            (10, Act::Off(60)),
            (panic_block, Act::Cc(120, 0.0)),
        ];
        let (out, _) = script(space_renderer(), 100, &acts);
        let start = panic_block * BLOCK;
        let ten_ms = SR as usize / 100;
        assert!(
            out[start - ten_ms..start]
                .iter()
                .any(|&(l, r)| l.abs() > 1e-3 || r.abs() > 1e-3),
            "nothing ringing before the panic"
        );
        let step = |w: &[(f32, f32)]| {
            w.windows(2).fold(0.0f32, |m, p| {
                m.max((p[1].0 - p[0].0).abs()).max((p[1].1 - p[0].1).abs())
            })
        };
        let before = step(&out[start - ten_ms..=start]);
        let during = step(&out[start..start + ten_ms]);
        assert!(
            during <= before,
            "fade step {during} > step before {before}"
        );
        let silent_from = out[start..]
            .iter()
            .position(|&(l, r)| l == 0.0 && r == 0.0)
            .map(|i| start + i)
            .expect("never silent");
        assert!(
            silent_from <= start + ten_ms,
            "silent only at {silent_from}"
        );
        assert!(
            out[silent_from..]
                .iter()
                .all(|&(l, r)| l == 0.0 && r == 0.0),
            "sound after the panic finished"
        );
    }

    /// Spec "Playing after a panic": a note after All Sound Off renders as
    /// on a freshly reset plugin.
    #[test]
    fn playing_after_a_panic_is_like_after_a_reset() {
        use nih_plug::prelude::Plugin;
        let (_, mut panicked) = script(
            space_renderer(),
            30,
            &[(0, Act::On(60)), (20, Act::Cc(120, 0.0))],
        );
        // The fade ended mid-block and restarted the voice manager's frame
        // counter, which seeds each note's noise. The reset plugin plays its
        // note at the same count, so only state left behind could differ.
        let since_silence = panicked.plugin_mut().voice_manager.frame_counter_for_test() as usize;
        assert!(since_silence > 0 && since_silence < 10 * BLOCK);
        apply(panicked.plugin_mut(), Act::On(62));
        let after_panic = panicked.render(&[], SR, 20 * BLOCK).pre_limiter;
        let mut fresh = space_renderer();
        fresh.plugin_mut().reset();
        let _ = fresh.render(&[], SR, since_silence);
        apply(fresh.plugin_mut(), Act::On(62));
        let after_reset = fresh.render(&[], SR, 20 * BLOCK).pre_limiter;
        assert_identical(
            &after_panic,
            &after_reset,
            "note after panic vs after reset",
        );
    }

    /// Spec "Controllers left set": Reset All Controllers lifts the pedal and
    /// returns mod wheel, bend and pressure to rest.
    #[test]
    fn reset_all_controllers_returns_controls_to_rest() {
        let acts = [
            (0, PEDAL_DOWN),
            (0, Act::Cc(1, 1.0)),
            (1, Act::On(60)),
            (2, Act::Off(60)),
            (5, Act::Cc(121, 0.0)),
        ];
        let (_, mut renderer) = script(default_renderer(), 6, &acts);
        let held = renderer
            .plugin_mut()
            .voice_manager
            .voices_for_test()
            .iter()
            .filter(|v| v.is_active())
            .count();
        assert_eq!(held, 0, "pedal-held notes not released");

        // Mod wheel, bend and channel pressure left set, then reset: the next
        // note renders as on a plugin whose controllers were never touched.
        let mut set = default_renderer();
        apply(set.plugin_mut(), Act::Cc(1, 1.0));
        for event in [
            NoteEvent::MidiPitchBend {
                timing: 0,
                channel: 0,
                value: 1.0,
            },
            NoteEvent::MidiChannelPressure {
                timing: 0,
                channel: 0,
                pressure: 1.0,
            },
        ] {
            super::handle_note_event(set.plugin_mut(), event);
        }
        apply(set.plugin_mut(), Act::Cc(121, 0.0));
        let (after, _) = script(set, 20, &[(0, Act::On(64))]);
        let (rest, _) = script(default_renderer(), 20, &[(0, Act::On(64))]);
        assert_identical(&after, &rest, "note after Reset All Controllers vs at rest");
    }

    /// Spec "Pedal and panic in a checked zone": handling the pedal, All
    /// Notes Off, All Sound Off and Reset All Controllers, and rendering
    /// through them, doesn't allocate (checked in debug builds).
    #[test]
    fn controller_messages_are_alloc_free() {
        let mut renderer = bowed_renderer();
        let plugin = renderer.plugin_mut();
        let mut buffer = vec![(0.0f32, 0.0f32); BLOCK];
        let mut block = |plugin: &mut crate::Corrosion| {
            let mut next = None;
            plugin.process_block(
                BLOCK,
                SR,
                None,
                &mut next,
                || None,
                |i, frame, _| {
                    buffer[i] = frame;
                },
            );
        };
        for n in [48u8, 55, 60, 64] {
            apply(plugin, Act::On(n));
        }
        block(plugin);
        assert_no_alloc::assert_no_alloc(|| {
            apply(plugin, PEDAL_DOWN);
            for n in [48u8, 55, 60, 64] {
                apply(plugin, Act::Off(n));
            }
            block(plugin);
            apply(plugin, Act::On(60));
            apply(plugin, Act::Off(60));
            apply(plugin, PEDAL_UP);
            block(plugin);
            for n in [50u8, 57] {
                apply(plugin, Act::On(n));
            }
            apply(plugin, Act::Cc(123, 0.0));
            block(plugin);
            apply(plugin, PEDAL_DOWN);
            apply(plugin, Act::Cc(1, 1.0));
            apply(plugin, Act::Cc(121, 0.0));
            block(plugin);
            apply(plugin, Act::On(62));
            apply(plugin, Act::Cc(120, 0.0));
            for _ in 0..4 {
                block(plugin);
            }
        });
    }

    /// Spec "Full pool under the pedal": a pedal-held note is stolen before a
    /// held key.
    #[test]
    fn pedal_held_notes_are_stolen_before_held_keys() {
        let mut acts = vec![(0, PEDAL_DOWN)];
        for n in 0..16u8 {
            acts.push((1, Act::On(40 + n)));
        }
        for n in 0..8u8 {
            acts.push((30, Act::Off(40 + n)));
        }
        acts.push((31, Act::On(80)));
        let (_, mut renderer) = script(bowed_renderer(), 32, &acts);
        let sounding: Vec<u8> = renderer
            .plugin_mut()
            .voice_manager
            .sounding_notes()
            .collect();
        let missing: Vec<u8> = (40..56).filter(|n| !sounding.contains(n)).collect();
        assert_eq!(missing.len(), 1, "sounding {sounding:?}");
        assert!(
            missing[0] < 48,
            "stole held key {} instead of a pedal-held note",
            missing[0]
        );
    }
}

/// `block-voice-mix-dc`: the voice mix reaches the master drive without DC,
/// keeps its audible low end, and behaves the same at every host rate.
#[cfg(test)]
mod voice_mix_dc_tests {
    use super::Corrosion;
    use crate::offline::{OfflineNote, PresetRenderer};
    use crate::params::{
        diode_asymmetry_param, exciter_param, float_param_for_test, object_param, play_mode_param,
        CorrosionParams, ExciterType,
    };
    use nih_plug::prelude::*;

    const PLATE: i32 = 1;
    const NOTE: u8 = 48;

    /// `exciter` on the Plate with BODY 0, Space off and no drive (both
    /// drives default to 0). Diode Asymmetry 0 bypasses the clipper's own
    /// DC blocker, which would otherwise hide the voices' offset.
    fn dry_params(exciter: ExciterType) -> CorrosionParams {
        CorrosionParams {
            exciter: exciter_param(exciter.to_int()),
            object: object_param(PLATE),
            body: float_param_for_test("Body", 0.0, 0.0, 5.0),
            diode_asymmetry: diode_asymmetry_param(0.0),
            ..CorrosionParams::default()
        }
    }

    /// The plugin's output for `notes` over `frames` frames at
    /// `sample_rate`, with the voice mix's DC blocker on or bypassed.
    fn render(
        params: CorrosionParams,
        notes: &[OfflineNote],
        sample_rate: u32,
        frames: usize,
        blocker: bool,
    ) -> Vec<(f32, f32)> {
        let mut renderer = PresetRenderer::from_params(params);
        renderer.plugin_mut().mix_dc_blocker_enabled = blocker;
        renderer.render(notes, sample_rate, frames).output
    }

    fn channel(frames: &[(f32, f32)], right: bool) -> Vec<f32> {
        frames
            .iter()
            .map(|&(l, r)| if right { r } else { l })
            .collect()
    }

    fn mean(x: &[f32]) -> f64 {
        x.iter().map(|&v| v as f64).sum::<f64>() / x.len() as f64
    }

    fn rms(x: &[f32]) -> f64 {
        (x.iter().map(|&v| (v as f64).powi(2)).sum::<f64>() / x.len() as f64).sqrt()
    }

    /// Mean of a held bow's output (Drone) over the second half of a
    /// two-second note, as a fraction of its RMS there, worst channel.
    fn held_bow_dc_share(sample_rate: u32, blocker: bool) -> f64 {
        let frames = 2 * sample_rate as usize;
        // Drone keeps the bow sounding while held; in Tonal the envelope
        // leaves it almost still (an AC level near -67 dBFS on the Plate).
        let params = CorrosionParams {
            play_mode: play_mode_param(2),
            ..dry_params(ExciterType::Bow)
        };
        let out = render(
            params,
            &[OfflineNote::on(0, NOTE, 1.0)],
            sample_rate,
            frames,
            blocker,
        );
        let held = &out[frames / 2..];
        [false, true]
            .into_iter()
            .map(|right| {
                let x = channel(held, right);
                mean(&x).abs() / rms(&x)
            })
            .fold(0.0, f64::max)
    }

    /// Largest |mean| over 20 ms windows (5 ms hop) of the first 400 ms of
    /// a felt mallet strike, worst channel.
    fn strike_window_mean(sample_rate: u32, blocker: bool) -> f64 {
        let frames = (0.4 * sample_rate as f64) as usize;
        let out = render(
            dry_params(ExciterType::FeltMallet),
            &[OfflineNote::on(0, NOTE, 1.0)],
            sample_rate,
            frames,
            blocker,
        );
        let window = (0.02 * sample_rate as f64) as usize;
        let hop = window / 4;
        let mut worst = 0.0f64;
        for right in [false, true] {
            let x = channel(&out, right);
            let mut start = 0;
            while start + window <= x.len() {
                worst = worst.max(mean(&x[start..start + window]).abs());
                start += hop;
            }
        }
        worst
    }

    /// Level change, in dB, of a `frequency` sine through the voice mix's
    /// DC blocker at `sample_rate`, measured over the last second of two.
    fn sine_gain_db(frequency: f32, sample_rate: u32) -> f64 {
        let mut plugin = Corrosion::default();
        plugin.reset();
        let _ = plugin.begin_block(sample_rate, None);
        let frames = 2 * sample_rate as usize;
        let (mut input, mut output) = (Vec::new(), Vec::new());
        for n in 0..frames {
            let x = 0.5
                * (std::f64::consts::TAU * frequency as f64 * n as f64 / sample_rate as f64).sin()
                    as f32;
            let (l, _) = plugin.block_mix_dc(x, x);
            if n >= frames / 2 {
                input.push(x);
                output.push(l);
            }
        }
        20.0 * (rms(&output) / rms(&input)).log10()
    }

    /// Spec "Held bow".
    #[test]
    fn held_bow_has_no_dc() {
        let share = held_bow_dc_share(48_000, true);
        assert!(share < 0.02, "DC is {:.2} % of the RMS", share * 100.0);
    }

    /// Spec "Felt mallet strike".
    #[test]
    fn felt_mallet_strike_offset_is_removed() {
        let with = strike_window_mean(48_000, true);
        let without = strike_window_mean(48_000, false);
        let drop_db = 20.0 * (without / with).log10();
        assert!(
            drop_db >= 12.0,
            "largest 20 ms mean {with:.5} with vs {without:.5} without ({drop_db:.1} dB)"
        );
    }

    /// Spec "Low sine".
    #[test]
    fn low_sines_keep_their_level() {
        for frequency in [30.0, 100.0] {
            let gain = sine_gain_db(frequency, 48_000);
            assert!(gain.abs() <= 0.2, "{frequency} Hz: {gain:+.3} dB");
        }
    }

    /// Spec "A note without an offset": a hand strike on the Pipe (the
    /// default patch) keeps its RMS within 0.1 dB.
    #[test]
    fn note_without_offset_keeps_its_level() {
        let change = hand_strike_change_db();
        assert!(change.abs() <= 0.1, "RMS changes by {change:+.3} dB");
    }

    /// RMS change, in dB, the blocker makes to a one-second hand strike on
    /// the Pipe (default settings) and its release.
    fn hand_strike_change_db() -> f64 {
        let notes = [OfflineNote::on(0, 60, 1.0), OfflineNote::off(48_000, 60)];
        let level = |blocker: bool| {
            let out = render(CorrosionParams::default(), &notes, 48_000, 96_000, blocker);
            let x: Vec<f32> = out.iter().flat_map(|&(l, r)| [l, r]).collect();
            rms(&x)
        };
        20.0 * (level(true) / level(false)).log10()
    }

    /// Spec "Other rates".
    #[test]
    fn bounds_hold_at_other_rates() {
        for rate in [44_100, 96_000] {
            for frequency in [30.0, 100.0] {
                let gain = sine_gain_db(frequency, rate);
                assert!(
                    gain.abs() <= 0.2,
                    "{rate} Hz, {frequency} Hz: {gain:+.3} dB"
                );
            }
            let share = held_bow_dc_share(rate, true);
            assert!(
                share < 0.02,
                "{rate} Hz: DC is {:.2} % of the RMS",
                share * 100.0
            );
        }
    }

    /// Each factory preset as the level checks play it (C4 on, off at 1 s,
    /// 2 s at 48 kHz), with the voice mix's blocker on or off and the
    /// preset's Diode Asymmetry or 0: worst channel's share of output power
    /// at DC (mean² / mean square) and largest |20 ms mean| (5 ms hop).
    fn factory_output_dc(
        path: &std::path::Path,
        blocker: bool,
        asymmetry_zero: bool,
    ) -> (f64, f64) {
        let preset = crate::presets::Preset::load(path).expect("load preset");
        let mut params = preset.into_params();
        if asymmetry_zero {
            params.diode_asymmetry = diode_asymmetry_param(0.0);
        }
        let notes = [OfflineNote::on(0, 60, 1.0), OfflineNote::off(48_000, 60)];
        let out = render(params, &notes, 48_000, 96_000, blocker);
        let (mut share, mut window_mean) = (0.0f64, 0.0f64);
        for right in [false, true] {
            let x = channel(&out, right);
            let power = rms(&x).powi(2);
            if power > 0.0 {
                share = share.max(mean(&x).powi(2) / power);
            }
            let mut start = 0;
            while start + 960 <= x.len() {
                window_mean = window_mean.max(mean(&x[start..start + 960]).abs());
                start += 240;
            }
        }
        (share, window_mean)
    }

    /// Each factory preset as stored: RMS and peak with the diode stage's
    /// own DC blocker on and off (`add-asymmetric-diode-stage`, the open
    /// question left by `block-voice-mix-dc`).
    #[test]
    #[ignore]
    fn print_diode_dc_stage_level_change() {
        println!("| Preset | RMS change | Peak off | Peak on |");
        println!("|---|---|---|---|");
        let mut worst = (0.0f64, String::new());
        for path in crate::c5_measurements::factory_preset_paths() {
            let measure = |dc_stage: bool| {
                let preset = crate::presets::Preset::load(&path).expect("load preset");
                let mut renderer = PresetRenderer::from_params(preset.into_params());
                renderer
                    .plugin_mut()
                    .post_chain
                    .set_clipper_dc_stage_for_test(dc_stage);
                let notes = [OfflineNote::on(0, 60, 1.0), OfflineNote::off(48_000, 60)];
                let out = renderer.render(&notes, 48_000, 96_000).pre_limiter;
                let x: Vec<f32> = out.iter().flat_map(|&(l, r)| [l, r]).collect();
                let peak = x.iter().fold(0.0f32, |m, v| m.max(v.abs()));
                (rms(&x), peak)
            };
            let ((rms_off, peak_off), (rms_on, peak_on)) = (measure(false), measure(true));
            let change = 20.0 * (rms_on / rms_off).log10();
            let name = path.file_stem().unwrap().to_string_lossy().to_string();
            if change.abs() > worst.0.abs() {
                worst = (change, name.clone());
            }
            println!("| {name} | {change:+.3} dB | {peak_off:.4} | {peak_on:.4} |");
        }
        println!("worst {:+.3} dB ({})", worst.0, worst.1);
    }

    /// The factory bank's output DC before and after the blocker
    /// (`block-voice-mix-dc` task 2.2).
    #[test]
    #[ignore]
    fn print_factory_output_dc() {
        for asymmetry_zero in [true, false] {
            println!(
                "\n{}",
                if asymmetry_zero {
                    "Diode Asymmetry 0"
                } else {
                    "Stored Diode Asymmetry"
                }
            );
            println!(
                "| Preset | DC share, off | DC share, on | 20 ms mean, off | 20 ms mean, on |"
            );
            println!("|---|---|---|---|---|");
            let (mut off_1, mut off_20, mut on_1, mut on_20) = (0, 0, 0, 0);
            let (mut worst_on, mut worst_window_on) = (0.0f64, 0.0f64);
            for path in crate::c5_measurements::factory_preset_paths() {
                let (s_off, w_off) = factory_output_dc(&path, false, asymmetry_zero);
                let (s_on, w_on) = factory_output_dc(&path, true, asymmetry_zero);
                off_1 += (s_off >= 0.01) as usize;
                off_20 += (s_off >= 0.20) as usize;
                on_1 += (s_on >= 0.01) as usize;
                on_20 += (s_on >= 0.20) as usize;
                worst_on = worst_on.max(s_on);
                worst_window_on = worst_window_on.max(w_on);
                println!(
                    "| {} | {:.2} % | {:.3} % | {:.4} | {:.4} |",
                    path.file_stem().unwrap().to_string_lossy(),
                    s_off * 100.0,
                    s_on * 100.0,
                    w_off,
                    w_on
                );
            }
            println!(
                "off: {off_1} presets >= 1 %, {off_20} >= 20 %; on: {on_1} >= 1 %, {on_20} >= 20 %; worst on {:.3} %, worst 20 ms mean on {:.4}",
                worst_on * 100.0,
                worst_window_on
            );
        }
    }

    /// Prints the measurements the bounds were set from.
    #[test]
    #[ignore]
    fn print_voice_mix_dc() {
        println!(
            "hand strike on the Pipe: {:+.4} dB",
            hand_strike_change_db()
        );
        for rate in [44_100, 48_000, 96_000] {
            println!(
                "{rate} Hz: held bow DC share {:.3} % (bypassed {:.3} %), strike 20 ms mean {:.5} (bypassed {:.5}), 30 Hz {:+.3} dB, 100 Hz {:+.3} dB",
                held_bow_dc_share(rate, true) * 100.0,
                held_bow_dc_share(rate, false) * 100.0,
                strike_window_mean(rate, true),
                strike_window_mean(rate, false),
                sine_gain_db(30.0, rate),
                sine_gain_db(100.0, rate),
            );
        }
    }
}

/// `m12-per-note-expression`: notes addressed by voice ID, per-note tuning,
/// per-note pressure and chokes.
#[cfg(test)]
mod note_expression_tests {
    use crate::offline::PresetRenderer;
    use crate::params::CorrosionParams;
    use crate::voice::Voice;
    use nih_plug::prelude::NoteEvent;

    const SR: u32 = 48_000;

    fn plugin() -> PresetRenderer {
        PresetRenderer::from_params(CorrosionParams::default())
    }

    fn on(plugin: &mut crate::Corrosion, note: u8, voice_id: Option<i32>) {
        super::handle_note_event(
            plugin,
            NoteEvent::NoteOn {
                timing: 0,
                voice_id,
                channel: 0,
                note,
                velocity: 1.0,
            },
        );
    }

    fn off(plugin: &mut crate::Corrosion, note: u8, voice_id: Option<i32>) {
        super::handle_note_event(
            plugin,
            NoteEvent::NoteOff {
                timing: 0,
                voice_id,
                channel: 0,
                note,
                velocity: 0.0,
            },
        );
    }

    /// Advance the voices `frames` samples (no post chain), returning the
    /// voice mix.
    fn run(plugin: &mut crate::Corrosion, frames: usize) -> Vec<(f32, f32)> {
        (0..frames)
            .map(|_| plugin.voice_manager.process_sample_stereo(SR, 1.0))
            .collect()
    }

    /// Sounding voices on `note`, oldest first.
    fn voices_on(plugin: &crate::Corrosion, note: u8) -> Vec<&Voice> {
        let mut voices: Vec<&Voice> = plugin
            .voice_manager
            .voices_for_test()
            .iter()
            .filter(|v| v.is_rendering() && v.note() == note)
            .collect();
        voices.sort_by_key(|v| v.start_frame());
        voices
    }

    /// Two notes on key 60, started 10 ms apart with voice IDs 1 then 2.
    fn overlapping(renderer: &mut PresetRenderer, ids: (Option<i32>, Option<i32>)) {
        let plugin = renderer.plugin_mut();
        on(plugin, 60, ids.0);
        run(plugin, 480);
        on(plugin, 60, ids.1);
        run(plugin, 480);
    }

    /// Spec "Overlapping notes on one key".
    #[test]
    fn note_off_releases_the_addressed_voice() {
        let mut renderer = plugin();
        overlapping(&mut renderer, (Some(1), Some(2)));
        let plugin = renderer.plugin_mut();
        off(plugin, 60, Some(2));
        let voices = voices_on(plugin, 60);
        assert_eq!(voices.len(), 2, "both notes still sound (one as a tail)");
        assert!(voices[0].is_active(), "ID 1 (older) keeps sounding");
        assert!(!voices[1].is_active(), "ID 2 (newer) is released");
    }

    /// Spec "Plain MIDI host": without IDs the oldest held voice on the key
    /// is released.
    #[test]
    fn plain_midi_note_off_releases_the_oldest() {
        let mut renderer = plugin();
        overlapping(&mut renderer, (None, None));
        let plugin = renderer.plugin_mut();
        off(plugin, 60, None);
        let voices = voices_on(plugin, 60);
        assert!(!voices[0].is_active(), "the older voice is released");
        assert!(voices[1].is_active(), "the newer voice keeps sounding");
    }

    /// Each mode frequency of the sounding voice on `note`.
    fn mode_frequencies(plugin: &crate::Corrosion, note: u8) -> Vec<f32> {
        voices_on(plugin, note)[0]
            .resonator_for_test()
            .mode_specs_for_test()
            .map(|spec| spec.frequency_hz)
            .collect()
    }

    fn tuning(plugin: &mut crate::Corrosion, note: u8, voice_id: Option<i32>, semitones: f32) {
        super::handle_note_event(
            plugin,
            NoteEvent::PolyTuning {
                timing: 0,
                voice_id,
                channel: 0,
                note,
                tuning: semitones,
            },
        );
    }

    fn assert_ratio(before: &[f32], after: &[f32], ratio: f32, what: &str) {
        assert_eq!(before.len(), after.len(), "{what}: mode count changed");
        for (i, (b, a)) in before.iter().zip(after).enumerate() {
            let got = a / b;
            assert!(
                (got / ratio - 1.0).abs() < 1e-4,
                "{what}: mode {i} moved ×{got:.5}, expected ×{ratio:.5}"
            );
        }
    }

    /// Spec "One note of a chord bent".
    #[test]
    fn tuning_retunes_only_the_addressed_note() {
        let mut renderer = plugin();
        let plugin = renderer.plugin_mut();
        for (note, id) in [(60, 1), (64, 2), (67, 3)] {
            on(plugin, note, Some(id));
        }
        run(plugin, 64);
        let before: Vec<Vec<f32>> = [60, 64, 67]
            .iter()
            .map(|&n| mode_frequencies(plugin, n))
            .collect();
        tuning(plugin, 64, Some(2), 1.0);
        let semitone = 2.0_f32.powf(1.0 / 12.0);
        assert_ratio(&before[1], &mode_frequencies(plugin, 64), semitone, "E");
        assert_ratio(&before[0], &mode_frequencies(plugin, 60), 1.0, "C");
        assert_ratio(&before[2], &mode_frequencies(plugin, 67), 1.0, "G");
    }

    /// Spec "Tuning plus channel bend": +1 per-note and +2 channel bend
    /// sound 3 semitones up, in either order.
    #[test]
    fn tuning_adds_to_the_channel_bend() {
        for tuning_first in [true, false] {
            let mut renderer = plugin();
            let plugin = renderer.plugin_mut();
            on(plugin, 60, Some(7));
            run(plugin, 64);
            let before = mode_frequencies(plugin, 60);
            let bend = NoteEvent::MidiPitchBend {
                timing: 0,
                channel: 0,
                value: 1.0, // +2 semitones
            };
            if tuning_first {
                tuning(plugin, 60, Some(7), 1.0);
                super::handle_note_event(plugin, bend);
            } else {
                super::handle_note_event(plugin, bend);
                tuning(plugin, 60, Some(7), 1.0);
            }
            assert_ratio(
                &before,
                &mode_frequencies(plugin, 60),
                2.0_f32.powf(3.0 / 12.0),
                if tuning_first {
                    "tuning then bend"
                } else {
                    "bend then tuning"
                },
            );
        }
    }

    /// Spec "Pressure on one of two same-key notes".
    #[test]
    fn pressure_reaches_only_the_addressed_voice() {
        let mut renderer = plugin();
        overlapping(&mut renderer, (Some(1), Some(2)));
        let plugin = renderer.plugin_mut();
        // ID 2 is the newer voice, so a key-only match (the older one) is
        // distinguishable from the ID match.
        super::handle_note_event(
            plugin,
            NoteEvent::PolyPressure {
                timing: 0,
                voice_id: Some(2),
                channel: 0,
                note: 60,
                pressure: 0.8,
            },
        );
        let voices = voices_on(plugin, 60);
        assert_eq!(voices[0].poly_pressure_for_test(), 0.0, "ID 1 responded");
        assert!(
            (voices[1].poly_pressure_for_test() - 0.8).abs() < 1e-6,
            "ID 2 didn't respond"
        );
    }

    /// Largest sample-to-sample step of either channel.
    fn largest_step(frames: &[(f32, f32)]) -> f32 {
        frames
            .windows(2)
            .map(|w| (w[1].0 - w[0].0).abs().max((w[1].1 - w[0].1).abs()))
            .fold(0.0, f32::max)
    }

    /// Spec "Choked ringing note": a ringing Pipe note (the default patch),
    /// choked by key and by voice ID.
    #[test]
    fn choke_fades_within_two_ms_and_frees_the_voice() {
        for voice_id in [None, Some(5)] {
            let mut renderer = plugin();
            let plugin = renderer.plugin_mut();
            on(plugin, 48, voice_id);
            let ring = run(plugin, 4_800);
            let before = largest_step(&ring[ring.len() - 96..]);
            assert!(before > 1e-4, "the note isn't ringing");
            super::handle_note_event(
                plugin,
                NoteEvent::Choke {
                    timing: 0,
                    voice_id,
                    channel: 0,
                    note: 48,
                },
            );
            let mut after = vec![*ring.last().unwrap()];
            after.extend(run(plugin, 192));
            let silent_from = after
                .iter()
                .rposition(|&(l, r)| l != 0.0 || r != 0.0)
                .map_or(0, |last| last + 1);
            assert!(
                silent_from <= 97,
                "{voice_id:?}: output reaches zero at sample {silent_from} (bound 96, 2 ms)"
            );
            let step = largest_step(&after);
            assert!(
                step <= before,
                "{voice_id:?}: step {step:.5} after the choke, {before:.5} before"
            );
            assert!(
                voices_on(plugin, 48).is_empty(),
                "{voice_id:?}: the voice isn't idle"
            );
        }
    }

    /// A choke for a key with no matching voice ID chokes every voice on the
    /// key and channel, and leaves other keys alone.
    #[test]
    fn choke_without_matching_id_chokes_the_key() {
        let mut renderer = plugin();
        let plugin = renderer.plugin_mut();
        on(plugin, 60, Some(1));
        on(plugin, 60, Some(2));
        on(plugin, 64, Some(3));
        run(plugin, 480);
        super::handle_note_event(
            plugin,
            NoteEvent::Choke {
                timing: 0,
                voice_id: Some(99),
                channel: 0,
                note: 60,
            },
        );
        run(plugin, 192);
        assert!(voices_on(plugin, 60).is_empty(), "key 60 still sounds");
        assert!(voices_on(plugin, 64)[0].is_active(), "key 64 was choked");
    }

    /// Mode frequencies of each sounding voice on `note`, oldest first.
    fn frequencies_by_age(plugin: &crate::Corrosion, note: u8) -> Vec<Vec<f32>> {
        voices_on(plugin, note)
            .iter()
            .map(|v| {
                v.resonator_for_test()
                    .mode_specs_for_test()
                    .map(|spec| spec.frequency_hz)
                    .collect()
            })
            .collect()
    }

    /// Spec "One note of a chord bent", addressed by ID alone: two notes on
    /// one key, a tuning for ID 2 (the newer) moves only that voice. A
    /// key-and-channel match would move both.
    #[test]
    fn tuning_by_id_moves_one_of_two_same_key_notes() {
        let mut renderer = plugin();
        overlapping(&mut renderer, (Some(1), Some(2)));
        let plugin = renderer.plugin_mut();
        let before = frequencies_by_age(plugin, 60);
        tuning(plugin, 60, Some(2), 1.0);
        let after = frequencies_by_age(plugin, 60);
        assert_ratio(&before[0], &after[0], 1.0, "ID 1");
        assert_ratio(&before[1], &after[1], 2.0_f32.powf(1.0 / 12.0), "ID 2");
    }

    /// Spec "Choked ringing note", addressed by ID alone: of two notes on one
    /// key, a choke for ID 2 stops only that voice.
    #[test]
    fn choke_by_id_stops_one_of_two_same_key_notes() {
        let mut renderer = plugin();
        overlapping(&mut renderer, (Some(1), Some(2)));
        let plugin = renderer.plugin_mut();
        let first_start = voices_on(plugin, 60)[0].start_frame();
        super::handle_note_event(
            plugin,
            NoteEvent::Choke {
                timing: 0,
                voice_id: Some(2),
                channel: 0,
                note: 60,
            },
        );
        run(plugin, 192);
        let voices = voices_on(plugin, 60);
        assert_eq!(voices.len(), 1, "both or neither voice was choked");
        assert_eq!(voices[0].start_frame(), first_start, "ID 1 was choked");
        assert!(voices[0].is_active(), "ID 1 should still be held");
    }

    /// A host that reuses a voice ID while the old note's tail still sounds
    /// (the plugin sends no voice-terminated event): expression for that ID
    /// reaches the new, held note, not the tail.
    #[test]
    fn reused_id_addresses_the_held_note_not_the_tail() {
        let mut renderer = plugin();
        let plugin = renderer.plugin_mut();
        on(plugin, 60, Some(5));
        run(plugin, 480);
        off(plugin, 60, Some(5));
        run(plugin, 64);
        on(plugin, 60, Some(5));
        run(plugin, 64);
        let voices = voices_on(plugin, 60);
        assert_eq!(voices.len(), 2, "the first note's tail should still sound");
        assert!(!voices[0].is_active() && voices[1].is_active());
        let before = frequencies_by_age(plugin, 60);
        tuning(plugin, 60, Some(5), 1.0);
        super::handle_note_event(
            plugin,
            NoteEvent::PolyPressure {
                timing: 0,
                voice_id: Some(5),
                channel: 0,
                note: 60,
                pressure: 0.6,
            },
        );
        let after = frequencies_by_age(plugin, 60);
        assert_ratio(&before[0], &after[0], 1.0, "tail");
        assert_ratio(&before[1], &after[1], 2.0_f32.powf(1.0 / 12.0), "held note");
        let voices = voices_on(plugin, 60);
        assert_eq!(
            voices[0].poly_pressure_for_test(),
            0.0,
            "the tail got pressure"
        );
        assert!((voices[1].poly_pressure_for_test() - 0.6).abs() < 1e-6);
    }
}

/// The editor keyboard's path into the engine (`add-editor-keyboard`).
#[cfg(test)]
mod editor_keyboard_tests {
    use crate::gui_notes::EditorNoteEvent;
    use nih_plug::prelude::NoteEvent;

    const SR: u32 = 48_000;
    const BLOCK: usize = 256;

    /// Render one block, with `host` as the block's host events, and return
    /// the output samples.
    fn block(plugin: &mut crate::Corrosion, host: Vec<NoteEvent<()>>) -> Vec<(f32, f32)> {
        let mut host = host.into_iter();
        let mut next = host.next();
        let mut out = Vec::with_capacity(BLOCK);
        plugin.process_block(
            BLOCK,
            SR,
            None,
            &mut next,
            || host.next(),
            |_, frame, _| out.push(frame),
        );
        out
    }

    fn held(plugin: &crate::Corrosion) -> Vec<u8> {
        let mut notes: Vec<u8> = plugin.voice_manager.active_notes().collect();
        notes.sort_unstable();
        notes
    }

    /// Spec "An editor note plays a voice": an editor note-on renders
    /// exactly like a host note-on on channel 0 with no voice ID.
    #[test]
    fn an_editor_note_plays_like_a_host_note() {
        let mut editor = crate::Corrosion::default();
        let mut host = crate::Corrosion::default();
        assert!(editor.editor_notes.try_push(EditorNoteEvent::On {
            note: 60,
            velocity: 100
        }));
        let host_on = NoteEvent::NoteOn {
            timing: 0,
            voice_id: None,
            channel: 0,
            note: 60,
            velocity: 100.0 / 127.0,
        };
        let mut a = block(&mut editor, Vec::new());
        let mut b = block(&mut host, vec![host_on]);
        assert_eq!(held(&editor), vec![60]);
        for _ in 0..4 {
            a.extend(block(&mut editor, Vec::new()));
            b.extend(block(&mut host, Vec::new()));
        }
        assert!(
            a.iter().any(|&(l, _)| l.abs() > 1e-4),
            "the editor note is silent"
        );
        assert_eq!(a, b);
    }

    /// Spec "Order is kept".
    #[test]
    fn editor_events_keep_their_order_in_one_block() {
        let mut plugin = crate::Corrosion::default();
        for event in [
            EditorNoteEvent::On {
                note: 60,
                velocity: 100,
            },
            EditorNoteEvent::Off { note: 60 },
            EditorNoteEvent::On {
                note: 62,
                velocity: 100,
            },
        ] {
            assert!(plugin.editor_notes.try_push(event));
        }
        let _ = block(&mut plugin, Vec::new());
        assert_eq!(held(&plugin), vec![62]);
    }

    /// Editor notes come before the block's host events.
    #[test]
    fn editor_notes_come_before_host_events() {
        let mut plugin = crate::Corrosion::default();
        plugin.editor_notes.try_push(EditorNoteEvent::On {
            note: 60,
            velocity: 100,
        });
        let host_off = NoteEvent::NoteOff {
            timing: 0,
            voice_id: None,
            channel: 0,
            note: 60,
            velocity: 0.0,
        };
        let _ = block(&mut plugin, vec![host_off]);
        assert!(held(&plugin).is_empty());
    }

    /// Spec "Closing the editor releases held notes", on the engine side:
    /// a release-all stops editor notes and leaves host notes alone.
    #[test]
    fn release_all_stops_only_editor_notes() {
        let mut plugin = crate::Corrosion::default();
        plugin.editor_notes.try_push(EditorNoteEvent::On {
            note: 60,
            velocity: 100,
        });
        let host_on = NoteEvent::NoteOn {
            timing: 0,
            voice_id: None,
            channel: 0,
            note: 67,
            velocity: 0.8,
        };
        let _ = block(&mut plugin, vec![host_on]);
        assert_eq!(held(&plugin), vec![60, 67]);
        plugin.editor_notes.request_release_all();
        let _ = block(&mut plugin, Vec::new());
        assert_eq!(held(&plugin), vec![67]);
    }

    /// Spec "Host MIDI lights a key".
    #[test]
    fn host_notes_are_published_as_held() {
        let mut plugin = crate::Corrosion::default();
        let on = NoteEvent::NoteOn {
            timing: 10,
            voice_id: None,
            channel: 0,
            note: 64,
            velocity: 0.8,
        };
        let _ = block(&mut plugin, vec![on]);
        assert!(plugin.editor_notes.held().contains(64));
        let off = NoteEvent::NoteOff {
            timing: 10,
            voice_id: None,
            channel: 0,
            note: 64,
            velocity: 0.0,
        };
        let _ = block(&mut plugin, vec![off]);
        assert!(!plugin.editor_notes.held().contains(64));
    }
}

/// When the post chain is configured (`trim-post-chain-per-sample-work`):
/// its sample-rate state follows the host rate, not every block.
#[cfg(test)]
mod post_chain_configuration_tests {
    use super::Corrosion;
    use crate::offline::{OfflineNote, PresetRenderer};
    use crate::presets::Preset;
    use nih_plug::prelude::Plugin;
    use std::sync::Arc;

    const SR: u32 = 48_000;
    const BLOCK: usize = crate::offline::OFFLINE_BLOCK_SIZE;

    fn frame_bits(frames: &[(f32, f32)]) -> Vec<(u32, u32)> {
        frames
            .iter()
            .map(|&(l, r)| (l.to_bits(), r.to_bits()))
            .collect()
    }

    /// Spec "Steady settings are bit-identical": Space, BODY above 0, master
    /// drive, Component Tolerance 0, 16 notes in 512-sample blocks.
    #[test]
    fn steady_settings_render_identically_without_per_block_reconfiguration() {
        let mut preset = Preset::from_params("Steady", &crate::CorrosionParams::default());
        preset.body = 2.0;
        preset.drive = 1.2;
        preset.extra.component_tolerance = 0.0;
        preset.extra.space_mode = 1;
        preset.extra.space_amount = 0.4;
        let notes: Vec<OfflineNote> = (52..68)
            .map(|note| OfflineNote::on(0, note, 0.85))
            .collect();
        let render = |every_block: bool| {
            let mut renderer = PresetRenderer::new(&preset);
            renderer.plugin_mut().reconfigure_every_block = every_block;
            renderer.render(&notes, SR, 24_000).output
        };
        assert_eq!(
            frame_bits(&render(false)),
            frame_bits(&render(true)),
            "the steady render moved without the per-block reconfiguration"
        );
    }

    /// A plugin whose post chain has been configured by one block at `rate`.
    fn configured_at(rate: u32) -> Corrosion {
        let mut preset = Preset::from_params("Rate", &crate::CorrosionParams::default());
        preset.body = 2.0;
        preset.extra.space_mode = 3;
        preset.extra.space_amount = 0.5;
        preset.extra.component_tolerance = 0.0;
        let mut plugin = Corrosion {
            params: Arc::new(preset.into_params()),
            ..Corrosion::default()
        };
        plugin.reset();
        plugin.begin_block(rate, None);
        plugin
    }

    /// Spec "A rate change still takes effect": after a block at 96 kHz the
    /// chain matches one configured at 96 kHz from new.
    #[test]
    fn a_rate_change_reconfigures_the_post_chain() {
        let mut changed = configured_at(SR);
        for _ in 0..3 {
            changed.begin_block(SR, None);
        }
        changed.begin_block(96_000, None);
        let mut fresh = configured_at(96_000);
        let run = |plugin: &mut Corrosion| {
            plugin.post_chain.reset();
            plugin.begin_block(96_000, None);
            (0..9_600)
                .map(|i| {
                    let x = 0.4 * (std::f32::consts::TAU * 220.0 * i as f32 / 96_000.0).sin();
                    plugin.post_chain.process(x, x)
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(frame_bits(&run(&mut changed)), frame_bits(&run(&mut fresh)));
    }

    /// The largest sample-to-sample step of the chain's left output around
    /// a control change made between blocks, as the host automates: before
    /// it (the last 0.5 s), in the second after it, and 3–4 s after it.
    /// The plugin's own per-block configuration runs (`begin_block`).
    fn steps_through_the_plugin(
        before: impl Fn(&mut Preset),
        after: impl Fn(&mut Preset),
    ) -> (f32, f32, f32) {
        let make = |f: &dyn Fn(&mut Preset)| {
            let mut preset = Preset::from_params("Glide", &crate::CorrosionParams::default());
            preset.body = 0.0;
            preset.extra.space_amount = 1.0;
            preset.extra.spread_width = 0.0;
            preset.extra.analog_ceiling = 1.0;
            preset.extra.diode_asymmetry = 0.0;
            f(&mut preset);
            Arc::new(preset.into_params())
        };
        let mut plugin = Corrosion {
            params: make(&before),
            ..Corrosion::default()
        };
        plugin.reset();
        let change_block = 141; // sample 72 192, 1.5 s in
        let mut out = Vec::new();
        for block in 0..516 {
            if block == change_block {
                plugin.params = make(&after);
            }
            plugin.begin_block(SR, None);
            for i in block * BLOCK..(block + 1) * BLOCK {
                let x = 0.5 * (std::f32::consts::TAU * 203.0 * i as f32 / SR as f32).sin();
                out.push(plugin.post_chain.process(x, x).0);
            }
        }
        let step = |xs: &[f32]| {
            xs.windows(2)
                .map(|w| (w[1] - w[0]).abs())
                .fold(0.0, f32::max)
        };
        let at = change_block * BLOCK;
        (
            step(&out[at - 24_000..at]),
            step(&out[at - 1..at + 48_000]),
            step(&out[at + 144_000..at + 192_000]),
        )
    }

    /// The delay-length glides reach the plugin: automating Delay Time
    /// between blocks bends the repeats instead of jumping them. The echo's
    /// bound, as its unit test (spec "Echo Delay Time jump").
    #[test]
    fn delay_time_automation_glides_through_the_plugin() {
        let (before, transient, _) = steps_through_the_plugin(
            |p| {
                p.extra.space_mode = 3;
                p.extra.delay_time = 0.25;
                p.extra.machinery_movement = 0.0;
                p.extra.high_frequency_damping = 0.0;
            },
            |p| {
                p.extra.space_mode = 3;
                p.extra.delay_time = 0.75;
                p.extra.machinery_movement = 0.0;
                p.extra.high_frequency_damping = 0.0;
            },
        );
        assert!(
            transient <= 2.5 * before,
            "Delay Time through the plugin: step {transient:.4} after, {before:.4} before ({:.1}×)",
            transient / before
        );
    }

    /// Factory Size and Tank Size glide through the plugin too (the reverbs'
    /// bound: against the larger steady state).
    #[test]
    fn size_automation_glides_through_the_plugin() {
        for (name, mode, set) in [
            (
                "Factory Size 0.2 → 0.8",
                1,
                (|p: &mut Preset, v: f32| p.extra.factory_size = v) as fn(&mut Preset, f32),
            ),
            ("Tank Size 0.2 → 0.8", 2, |p: &mut Preset, v: f32| {
                p.extra.spring_tank_size = v
            }),
        ] {
            let (before, transient, settled) = steps_through_the_plugin(
                |p| {
                    p.extra.space_mode = mode;
                    set(p, 0.2);
                },
                |p| {
                    p.extra.space_mode = mode;
                    set(p, 0.8);
                },
            );
            let reference = before.max(settled);
            assert!(
                transient <= 2.5 * reference,
                "{name} through the plugin: step {transient:.4} after, steady {before:.4} / {settled:.4} ({:.1}×)",
                transient / reference
            );
        }
    }
}

/// Switching Limiter Mode (`fix-internals-wiki-findings`): the Lookahead
/// path never replays old audio, and the switch leaves no gap.
#[cfg(test)]
mod limiter_switch_tests {
    use super::{BlockSetup, Corrosion, LIMITER_THRESHOLD};

    const BLOCK: usize = 512;

    fn block(mode: i32) -> BlockSetup {
        BlockSetup {
            sample_rate: 48_000,
            width: 1.0,
            limiter_mode: mode,
            limiter_threshold: LIMITER_THRESHOLD,
        }
    }

    /// Runs `blocks` blocks in `mode` through the plugin's limiter, the
    /// input sample `i` given by `input(i)`, as `process_block` does (the
    /// mode followed at each block's start).
    fn run(
        plugin: &mut Corrosion,
        mode: i32,
        start: usize,
        blocks: usize,
        input: impl Fn(usize) -> f32,
    ) -> Vec<f32> {
        let mut out = Vec::new();
        for b in 0..blocks {
            plugin.follow_limiter_mode(mode);
            for i in 0..BLOCK {
                let x = input(start + b * BLOCK + i);
                out.push(plugin.limit_frame(x, x, &block(mode)).0);
            }
        }
        out
    }

    fn sine(i: usize) -> f32 {
        0.5 * (std::f32::consts::TAU * 440.0 * i as f32 / 48_000.0).sin()
    }

    /// Spec "Hard to Lookahead after a pause": after a second of silence in
    /// Hard, switching back to Lookahead plays none of the tone the
    /// Lookahead line held when it was last used.
    #[test]
    fn switching_back_to_lookahead_replays_no_old_audio() {
        let mut plugin = Corrosion::default();
        run(&mut plugin, 1, 0, 20, sine);
        run(&mut plugin, 0, 0, 94, |_| 0.0);
        let back = run(&mut plugin, 1, 0, 1, |_| 0.0);
        let worst = back[..48].iter().fold(0.0f32, |m, x| m.max(x.abs()));
        assert_eq!(worst, 0.0, "the first 48 samples replayed audio at {worst}");
    }

    fn rms(xs: &[f32]) -> f32 {
        (xs.iter().map(|x| x * x).sum::<f32>() / xs.len() as f32).sqrt()
    }

    /// Spec "No dropout on the switch": a held tone keeps its level across
    /// a Hard → Lookahead switch (2 ms before against 2 ms after, within
    /// 3 dB), and the switch steps no further than the tone does.
    #[test]
    fn switching_to_lookahead_leaves_no_gap() {
        let mut plugin = Corrosion::default();
        let before = run(&mut plugin, 0, 0, 20, sine);
        let after = run(&mut plugin, 1, 20 * BLOCK, 4, sine);
        let db = 20.0 * (rms(&after[..96]) / rms(&before[before.len() - 96..])).log10();
        assert!(
            db.abs() <= 3.0,
            "the level moved {db:.2} dB over the switch"
        );
        let step = |xs: &[f32]| {
            xs.windows(2)
                .map(|w| (w[1] - w[0]).abs())
                .fold(0.0f32, f32::max)
        };
        let steady = step(&before[before.len() - 960..]);
        let mut joined = vec![before[before.len() - 1]];
        joined.extend_from_slice(&after[..960]);
        let switch = step(&joined);
        assert!(
            switch <= 1.5 * steady,
            "largest step {switch:.4} over the switch, {steady:.4} steady"
        );
    }
}

/// Position Wander's whole range acts (`fix-internals-wiki-findings`,
/// rescaled: depth = half the value; old values doubled on load).
#[cfg(test)]
mod position_wander_rescale_tests {
    use crate::offline::{OfflineNote, PresetRenderer};
    use crate::presets::Preset;
    use nih_plug::prelude::Plugin;
    use nih_plug::wrapper::state::{ParamValue, PluginState};

    fn bowed_plate(wander: f32) -> Preset {
        let mut preset = Preset::from_params("Wander", &crate::CorrosionParams::default());
        preset.exciter = 1;
        preset.object = crate::params::Object::Plate;
        preset.extra.position_wander = wander;
        preset.extra.position_wander_rate = 3.0;
        preset
    }

    fn render(preset: &Preset) -> Vec<(u32, u32)> {
        PresetRenderer::new(preset)
            .render(&[OfflineNote::on(0, 48, 0.8)], 48_000, 48_000)
            .output
            .iter()
            .map(|&(l, r)| (l.to_bits(), r.to_bits()))
            .collect()
    }

    /// Spec "The top of the range acts".
    #[test]
    fn the_top_of_the_wander_range_acts() {
        assert_ne!(render(&bowed_plate(0.9)), render(&bowed_plate(1.0)));
    }

    /// A preset as written before this change: no marker.
    fn old_preset_json(wander: f32) -> String {
        let mut json = serde_json::to_value(bowed_plate(wander)).unwrap();
        json["extra"]
            .as_object_mut()
            .unwrap()
            .remove("position_wander_full_range");
        json.to_string()
    }

    /// Spec "An old preset keeps its sound": its value is doubled (capped at
    /// 1), which is the depth it had; new presets round-trip unchanged.
    #[test]
    fn an_old_preset_is_doubled_and_a_new_one_round_trips() {
        for (old, expected) in [(0.3, 0.6), (0.8, 1.0), (0.0, 0.0)] {
            let loaded = Preset::from_json_str(&old_preset_json(old)).unwrap();
            assert_eq!(loaded.extra.position_wander, expected, "old {old}");
            assert!(loaded.extra.position_wander_full_range);
        }
        let new = serde_json::to_string(&bowed_plate(0.3)).unwrap();
        assert!(new.contains("position_wander_full_range"), "{new}");
        let loaded = Preset::from_json_str(&new).unwrap();
        assert_eq!(loaded.extra.position_wander, 0.3);
    }

    /// An old preset's kit pads are doubled too.
    #[test]
    fn an_old_presets_pads_are_doubled() {
        let mut json: serde_json::Value = serde_json::from_str(&old_preset_json(0.2)).unwrap();
        json["kit"] = serde_json::json!({"pads": [
            {"key": 36, "tune": 0, "level_db": 0.0, "values": {"position_wander": 0.8, "size": 1.0}}
        ]});
        let loaded = Preset::from_json_str(&json.to_string()).unwrap();
        let pad = loaded.kit.unwrap().pads[0].clone();
        assert_eq!(pad.values["position_wander"], 1.0);
        assert_eq!(pad.values["size"], 1.0);
    }

    /// Spec "An old project keeps its sound" and "New presets round-trip"
    /// for host state.
    #[test]
    fn an_old_project_is_doubled_and_a_new_one_is_left_alone() {
        let kit =
            r#"{"pads":[{"key":36,"tune":0,"level_db":0.0,"values":{"position_wander":0.8}}]}"#;
        let state = |marker: bool| PluginState {
            version: String::new(),
            params: [
                ("position_wander".to_string(), ParamValue::F32(0.3)),
                ("diode_asymmetry".to_string(), ParamValue::F32(0.25)),
            ]
            .into_iter()
            .collect(),
            fields: {
                let mut fields = std::collections::BTreeMap::new();
                fields.insert("kit".to_string(), kit.to_string());
                // Only the wander migration is under test here.
                fields.insert(
                    "gesture-modifiers-all-families".to_string(),
                    "true".to_string(),
                );
                if marker {
                    fields.insert("position-wander-full-range".to_string(), "true".to_string());
                }
                fields
            },
        };
        let mut old = state(false);
        crate::Corrosion::filter_state(&mut old);
        assert!(matches!(old.params["position_wander"], ParamValue::F32(v) if v == 0.6));
        let pads: crate::kit::KitState = serde_json::from_str(&old.fields["kit"]).unwrap();
        assert_eq!(pads.pads[0].values["position_wander"], 1.0);
        assert_eq!(old.fields["position-wander-full-range"], "true");

        let mut new = state(true);
        crate::Corrosion::filter_state(&mut new);
        assert!(matches!(new.params["position_wander"], ParamValue::F32(v) if v == 0.3));
        assert_eq!(new.fields["kit"], kit);
    }
}

/// `scope-gesture-modifiers`: state from before the Gesture Modifiers acted
/// on the Hit and Specialty envelopes loads with them at their neutral
/// values, so it keeps its sound; friction state is left alone.
#[cfg(test)]
mod gesture_modifier_migration_tests {
    use crate::presets::Preset;
    use nih_plug::prelude::Plugin;
    use nih_plug::wrapper::state::{ParamValue, PluginState};

    /// The six modifiers off their neutral values.
    fn with_exciter(exciter: i32) -> Preset {
        let mut preset = Preset::from_params("Gestures", &crate::CorrosionParams::default());
        preset.exciter = exciter;
        preset.extra.env_amount = 0.4;
        preset.extra.velocity_to_peak = 0.5;
        preset.extra.global_time_scale = 2.0;
        preset.extra.velocity_to_level = 1.0;
        preset.extra.velocity_to_time = 0.15;
        preset.extra.curve_tension = 0.6;
        preset
    }

    /// A preset as written before this change: no marker.
    fn old_json(preset: &Preset) -> serde_json::Value {
        let mut json = serde_json::to_value(preset).unwrap();
        json["extra"]
            .as_object_mut()
            .unwrap()
            .remove("gesture_modifiers_all_families");
        json
    }

    fn modifiers(p: &Preset) -> [f32; 6] {
        let e = &p.extra;
        [
            e.env_amount,
            e.velocity_to_peak,
            e.global_time_scale,
            e.velocity_to_level,
            e.velocity_to_time,
            e.curve_tension,
        ]
    }

    const NEUTRAL: [f32; 6] = [1.0, 1.0, 1.0, 0.0, 0.0, 0.0];
    const SET: [f32; 6] = [0.4, 0.5, 2.0, 1.0, 0.15, 0.6];

    /// Spec "Old Hit preset": Hit and Specialty presets get the neutral
    /// values and the marker.
    #[test]
    fn an_old_hit_or_specialty_preset_loads_neutral() {
        for exciter in [2, 5, 8, 13, 16] {
            let json = old_json(&with_exciter(exciter)).to_string();
            let loaded = Preset::from_json_str(&json).unwrap();
            assert_eq!(modifiers(&loaded), NEUTRAL, "exciter {exciter}");
            assert!(loaded.extra.gesture_modifiers_all_families);
        }
    }

    /// Spec "Old friction preset", and new presets round-trip unchanged.
    #[test]
    fn an_old_friction_preset_and_a_new_preset_keep_their_values() {
        for exciter in [1, 9, 12] {
            let json = old_json(&with_exciter(exciter)).to_string();
            let loaded = Preset::from_json_str(&json).unwrap();
            assert_eq!(modifiers(&loaded), SET, "exciter {exciter}");
        }
        let new = serde_json::to_string(&with_exciter(2)).unwrap();
        assert!(new.contains("gesture_modifiers_all_families"), "{new}");
        assert_eq!(modifiers(&Preset::from_json_str(&new).unwrap()), SET);
    }

    /// An old preset's kit pads are migrated by their own exciter (a pad
    /// without one plays the default, Hand Strike).
    #[test]
    fn an_old_presets_pads_follow_their_own_exciter() {
        let mut json = old_json(&with_exciter(1));
        json["kit"] = serde_json::json!({"pads": [
            {"key": 36, "tune": 0, "level_db": 0.0, "values": {"velocity_to_level": 1.0}},
            {"key": 38, "tune": 0, "level_db": 0.0, "values": {"exciter": 13.0, "curve_tension": 0.6}},
            {"key": 40, "tune": 0, "level_db": 0.0, "values": {"exciter": 1.0, "curve_tension": 0.6}}
        ]});
        let loaded = Preset::from_json_str(&json.to_string()).unwrap();
        let pads = loaded.kit.unwrap().pads;
        assert_eq!(pads[0].values["velocity_to_level"], 0.0);
        assert_eq!(pads[0].values["velocity_to_peak"], 1.0);
        assert_eq!(pads[1].values["curve_tension"], 0.0);
        assert_eq!(pads[2].values["curve_tension"], 0.6);
        assert!(!pads[2].values.contains_key("velocity_to_level"));
    }

    fn state(exciter: i32, marker: bool) -> PluginState {
        PluginState {
            version: String::new(),
            params: [
                ("exciter".to_string(), ParamValue::I32(exciter)),
                ("curve_tension".to_string(), ParamValue::F32(0.6)),
                ("velocity_to_level".to_string(), ParamValue::F32(1.0)),
            ]
            .into_iter()
            .collect(),
            fields: {
                let mut fields = std::collections::BTreeMap::new();
                fields.insert("kit".to_string(), r#"{"pads":[]}"#.to_string());
                fields.insert("position-wander-full-range".to_string(), "true".to_string());
                if marker {
                    fields.insert(
                        "gesture-modifiers-all-families".to_string(),
                        "true".to_string(),
                    );
                }
                fields
            },
        }
    }

    fn f32_param(state: &PluginState, id: &str) -> f32 {
        match state.params[id] {
            ParamValue::F32(v) => v,
            ref other => panic!("{id}: {other:?}"),
        }
    }

    /// Spec "Old project restored by the host".
    #[test]
    fn an_old_specialty_project_loads_neutral() {
        let mut old = state(13, false);
        crate::Corrosion::filter_state(&mut old);
        assert_eq!(f32_param(&old, "curve_tension"), 0.0);
        assert_eq!(f32_param(&old, "velocity_to_level"), 0.0);
        assert_eq!(f32_param(&old, "velocity_to_peak"), 1.0);
        assert_eq!(old.fields["gesture-modifiers-all-families"], "true");
    }

    #[test]
    fn an_old_friction_project_and_a_new_project_keep_their_values() {
        for (exciter, marker) in [(1, false), (13, true)] {
            let mut s = state(exciter, marker);
            crate::Corrosion::filter_state(&mut s);
            assert_eq!(f32_param(&s, "curve_tension"), 0.6, "exciter {exciter}");
            assert_eq!(f32_param(&s, "velocity_to_level"), 1.0, "exciter {exciter}");
        }
    }
}

/// `m14-quality-reaches-held-notes`: Quality's mode count is a note-on
/// choice. A sounding note keeps its bank when the quality changes, either
/// way, and the next note gets the new count (the maintainer chose to keep
/// this, 2026-12-04).
#[cfg(test)]
mod quality_and_held_notes_tests {
    use crate::offline::{OfflineNote, PresetRenderer};
    use crate::params::{quality_mode_param, CorrosionParams};
    use std::sync::Arc;

    const SR: u32 = 48_000;

    fn params_at(quality: i32) -> CorrosionParams {
        CorrosionParams {
            quality_mode: quality_mode_param(quality),
            ..CorrosionParams::default()
        }
    }

    fn mode_count_of(renderer: &mut PresetRenderer, note: u8) -> usize {
        renderer
            .plugin_mut()
            .voice_manager
            .voices_for_test()
            .iter()
            .find(|v| v.is_rendering() && v.note() == note)
            .map(|v| v.resonator_for_test().modes.len())
            .expect("the note is sounding")
    }

    /// A fresh note's mode count at `quality`.
    fn fresh_count(quality: i32, note: u8) -> usize {
        let mut renderer = PresetRenderer::from_params(params_at(quality));
        renderer.render(&[OfflineNote::on(0, note, 0.8)], SR, 512);
        mode_count_of(&mut renderer, note)
    }

    #[test]
    fn held_notes_keep_their_mode_count_on_a_quality_change() {
        let (eco, render) = (0, 3);
        assert!(fresh_count(eco, 48) < fresh_count(render, 48));
        for (from, to) in [(render, eco), (eco, render)] {
            let mut renderer = PresetRenderer::from_params(params_at(from));
            renderer.render(&[OfflineNote::on(0, 48, 0.8)], SR, 4_800);
            let held = mode_count_of(&mut renderer, 48);
            Arc::get_mut(&mut renderer.plugin_mut().params)
                .expect("unique params")
                .quality_mode = quality_mode_param(to);
            renderer.render(&[OfflineNote::on(0, 60, 0.8)], SR, 9_600);
            assert_eq!(
                mode_count_of(&mut renderer, 48),
                held,
                "quality {from} -> {to} changed the held note's bank"
            );
            assert_eq!(
                mode_count_of(&mut renderer, 60),
                fresh_count(to, 60),
                "the note after the switch doesn't have quality {to}'s count"
            );
        }
    }
}

/// `default-patch` (`default-patch-decay`): the patch a new instance starts
/// with decays from its strike, and state saved under the old defaults
/// (BODY 2.62, Output 0 dB) keeps them.
#[cfg(test)]
mod default_patch_tests {
    use crate::offline::{OfflineNote, PresetRenderer};
    use crate::presets::Preset;
    use nih_plug::prelude::Plugin;
    use nih_plug::wrapper::state::{ParamValue, PluginState};

    const RATE: u32 = 48_000;

    /// 100 ms RMS levels (dB) of a new instance's note held 4 s.
    fn default_note_envelope(note: u8) -> Vec<f32> {
        let notes = [
            OfflineNote::on(0, note, 100.0 / 127.0),
            OfflineNote::off(4 * RATE as usize, note),
        ];
        let out = PresetRenderer::from_params(crate::CorrosionParams::default())
            .render(&notes, RATE, 4 * RATE as usize)
            .output;
        out.chunks(RATE as usize / 10)
            .map(|c| {
                let p = c
                    .iter()
                    .map(|(l, r)| (0.5 * (l + r)) as f64)
                    .map(|m| m * m)
                    .sum::<f64>()
                    / c.len() as f64;
                (10.0 * p.max(1e-24).log10()) as f32
            })
            .collect()
    }

    /// Spec "Default patch held" and "across the keyboard": at 1 s the note
    /// is at least 6 dB under its loudest 100 ms, and no 1 s span of the
    /// first 3 s stays within 1 dB.
    #[test]
    fn the_default_note_decays_from_its_strike() {
        let mut failures = Vec::new();
        for note in [36u8, 48, 60, 72] {
            let env = default_note_envelope(note);
            let loudest = env.iter().copied().fold(f32::MIN, f32::max);
            let drop = loudest - env[10];
            let flattest = (0..=20)
                .map(|s| {
                    let w = &env[s..s + 10];
                    w.iter().copied().fold(f32::MIN, f32::max)
                        - w.iter().copied().fold(f32::MAX, f32::min)
                })
                .fold(f32::MAX, f32::min);
            if drop < 6.0 || flattest <= 1.0 {
                failures.push(format!(
                    "note {note}: {drop:.1} dB down at 1 s, flattest 1 s span {flattest:.1} dB"
                ));
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }

    /// Spec "Old preset without the field": a preset file missing BODY and
    /// Output loads with the old defaults and renders as one that stores
    /// them.
    #[test]
    fn a_preset_without_body_or_output_keeps_the_old_defaults() {
        let mut stored = Preset::from_params("Old", &crate::CorrosionParams::default());
        stored.body = 2.62;
        stored.output = 1.0;
        let mut json = serde_json::to_value(&stored).unwrap();
        let object = json.as_object_mut().unwrap();
        object.remove("body");
        object.remove("output");
        let loaded = Preset::from_json_str(&json.to_string()).expect("loads");
        assert_eq!((loaded.body, loaded.output), (2.62, 1.0));
        let notes = [
            OfflineNote::on(0, 60, 0.8),
            OfflineNote::off(RATE as usize, 60),
        ];
        let render = |p: &Preset| crate::offline::render_preset(p, &notes, RATE, 1.5);
        assert_eq!(render(&loaded), render(&stored));
    }

    fn state(params: &[(&str, ParamValue)]) -> PluginState {
        PluginState {
            version: String::new(),
            params: params
                .iter()
                .map(|(id, v)| (id.to_string(), v.clone()))
                .collect(),
            fields: Default::default(),
        }
    }

    /// Spec "Old project": host state without BODY or Output gets the old
    /// defaults; stored values and an empty state are left alone.
    #[test]
    fn a_project_without_body_or_output_keeps_the_old_defaults() {
        let mut old = state(&[("exciter", ParamValue::I32(2))]);
        crate::Corrosion::filter_state(&mut old);
        assert!(matches!(old.params["body"], ParamValue::F32(v) if v == 2.62));
        assert!(matches!(old.params["output"], ParamValue::F32(v) if v == 1.0));
        let mut kept = state(&[
            ("body", ParamValue::F32(1.0)),
            ("output", ParamValue::F32(3.0)),
        ]);
        crate::Corrosion::filter_state(&mut kept);
        assert!(matches!(kept.params["body"], ParamValue::F32(v) if v == 1.0));
        assert!(matches!(kept.params["output"], ParamValue::F32(v) if v == 3.0));
        let mut empty = state(&[]);
        crate::Corrosion::filter_state(&mut empty);
        assert!(empty.params.is_empty());
    }
}
