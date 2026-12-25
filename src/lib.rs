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

/// Host state saved before the loaded preset's name was part of it has no
/// `loaded-preset` field. nih-plug leaves a field that isn't in the state as
/// it was, so an old project restored over a loaded preset would keep that
/// preset's name: say that none is known (`show-loaded-preset-name`).
fn forget_host_loaded_preset(state: &mut PluginState) {
    if state.params.is_empty() && state.fields.is_empty() {
        return;
    }
    state
        .fields
        .entry("loaded-preset".into())
        .or_insert_with(|| "null".into());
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
    /// The output level, published once per block for the editor's meter
    /// (`output-meter-and-fader-taper`).
    output_meter: Arc<dsp::OutputMeter>,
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
            output_meter: Arc::new(dsp::OutputMeter::new()),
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
        let mut peaks = dsp::OutputPeaks::default();
        for sample_id in 0..block_len {
            // Handle any MIDI events scheduled for this sample
            process_pending_events(self, sample_id as u32, next_event, &mut fetch_next);
            let (left, right) = self.render_frame_unlimited(&block);
            let limited = self.limit_frame(left, right, &block);
            peaks.add(limited, (left, right));
            write(sample_id, limited, (left, right));
        }
        self.editor_notes
            .publish_held(self.voice_manager.active_notes());
        // The diode stage's reduction for the editor's dot and the output
        // level for its meter, published here so every host of this block path (the plugin, the web app, the
        // offline renderer) feeds it.
        self.diode_meter
            .publish(self.post_chain.take_clipper_reduction_db());
        self.output_meter
            .publish(peaks.levels(block.limiter_threshold));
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
        forget_host_loaded_preset(state);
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
                self.output_meter.clone(),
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
#[path = "tests/mod.rs"]
mod tests;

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
#[path = "tests/vendor_metadata_tests.rs"]
mod vendor_metadata_tests;

/// Offline measurement harness for the C5 post-chain re-routing
/// (OpenSpec change `fix-post-chain-body-routing`). Ignored by default; run
/// with `cargo test --release --no-default-features --lib c5_preset_measurements -- --ignored --nocapture`.
#[cfg(test)]
#[path = "tests/c5_measurements.rs"]
mod c5_measurements;

/// The output meter's data (`output-meter-and-fader-taper`).
#[cfg(test)]
#[path = "tests/output_meter_tests.rs"]
mod output_meter_tests;

/// The output ceiling in both limiter modes (`h07-hard-limiter-honors-analog-ceiling`).
#[cfg(test)]
#[path = "tests/output_ceiling_tests.rs"]
mod output_ceiling_tests;

/// Host-state migration (`h09-route-envelope-to-strike-position`).
#[cfg(test)]
#[path = "tests/host_state_tests.rs"]
mod host_state_tests;

/// `m03-m20-start-at-host-rate-and-report-latency`: latency reported at
/// initialization, and voices rated before they play.
#[cfg(test)]
#[path = "tests/host_rate_and_latency_tests.rs"]
pub(crate) mod host_rate_and_latency_tests;

/// `m13-sustain-pedal-and-panic`: the sustain pedal and the channel-mode
/// messages (All Notes Off, All Sound Off, Reset All Controllers).
#[cfg(test)]
#[path = "tests/midi_control_tests.rs"]
mod midi_control_tests;

/// `block-voice-mix-dc`: the voice mix reaches the master drive without DC,
/// keeps its audible low end, and behaves the same at every host rate.
#[cfg(test)]
#[path = "tests/voice_mix_dc_tests.rs"]
mod voice_mix_dc_tests;

/// `m12-per-note-expression`: notes addressed by voice ID, per-note tuning,
/// per-note pressure and chokes.
#[cfg(test)]
#[path = "tests/note_expression_tests.rs"]
mod note_expression_tests;

/// The editor keyboard's path into the engine (`add-editor-keyboard`).
#[cfg(test)]
#[path = "tests/editor_keyboard_tests.rs"]
mod editor_keyboard_tests;

/// When the post chain is configured (`trim-post-chain-per-sample-work`):
/// its sample-rate state follows the host rate, not every block.
#[cfg(test)]
#[path = "tests/post_chain_configuration_tests.rs"]
mod post_chain_configuration_tests;

/// Switching Limiter Mode (`fix-internals-wiki-findings`): the Lookahead
/// path never replays old audio, and the switch leaves no gap.
#[cfg(test)]
#[path = "tests/limiter_switch_tests.rs"]
mod limiter_switch_tests;

/// Position Wander's whole range acts (`fix-internals-wiki-findings`,
/// rescaled: depth = half the value; old values doubled on load).
#[cfg(test)]
#[path = "tests/position_wander_rescale_tests.rs"]
mod position_wander_rescale_tests;

/// `scope-gesture-modifiers`: state from before the Gesture Modifiers acted
/// on the Hit and Specialty envelopes loads with them at their neutral
/// values, so it keeps its sound; friction state is left alone.
#[cfg(test)]
#[path = "tests/gesture_modifier_migration_tests.rs"]
mod gesture_modifier_migration_tests;

/// `m14-quality-reaches-held-notes`: Quality's mode count is a note-on
/// choice. A sounding note keeps its bank when the quality changes, either
/// way, and the next note gets the new count (the maintainer chose to keep
/// this, 2026-12-04).
#[cfg(test)]
#[path = "tests/quality_and_held_notes_tests.rs"]
mod quality_and_held_notes_tests;

/// `default-patch` (`default-patch-decay`): the patch a new instance starts
/// with decays from its strike, and state saved under the old defaults
/// (BODY 2.62, Output 0 dB) keeps them.
#[cfg(test)]
#[path = "tests/default_patch_tests.rs"]
mod default_patch_tests;
