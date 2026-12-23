//! Real-time per-note voice execution for Corrosion.
//!
//! This module owns the note lifecycle, exciter dispatch, envelope
//! handling, and tail management for a single polyphonic voice.
//! `VoiceManager` (in `manager.rs`) schedules these voices, while
//! `src/lib.rs` forwards host MIDI events and audio-rate parameter
//! snapshots into the voice layer.
//!
//! Each voice pairs a `crate::dsp::ModalResonator` with one of the
//! exciter families exposed by `crate::dsp`, keeping the audio-thread
//! path allocation-free and deterministic.

use crate::dsp::utils::rate;
use crate::dsp::{
    BowExciter, CharacterParams, CorrugatedDrag, DamageAmount, Drumstick, ElectromagneticHum,
    FeltMallet, HandStrike, HardMallet, HeatAmount, HeavyGrinding, LoopMode, MetalChain, MetalPipe,
    ModalProfileId, ModalResonator, ParticleRain, PneumaticJet, ResonatorCore, RustAmount,
    SizeScale, SludgeAmount, StiffPointScrape, TensionRise, TensionSnap, ThicknessAmount,
    WireBrush, MSEG,
};
use crate::params::{ExciterFamily, ExciterType};

pub mod manager;

pub use manager::{VoiceManager, MAX_VOICES};

/// Convert a MIDI note number to frequency in hertz.
///
/// # Arguments
///
/// * `note` - MIDI note number, where 69 equals A4.
///
/// # Returns
///
/// The corresponding frequency in hertz.
///
/// # Examples
///
/// ```rust
/// assert!((corrosion::voice::midi_to_hz(69) - 440.0).abs() < 1e-3);
/// ```
pub fn midi_to_hz(note: u8) -> f32 {
    // MIDI standard defines notes 0..=127 (`u8` already caps the upper end).
    // Note 0 = 8.18 Hz, note 127 = 12_543.85 Hz — both well within the safe
    // range for our biquad coefficient generation, so no further clamp is
    // necessary at this layer. The clamp on `note as f32` happens implicitly
    // because `u8` cannot represent values outside `[0, 255]` and host MIDI
    // events already cap velocity/note at 127.
    let safe_note = note.min(127) as f32;
    440.0 * 2_f32.powf((safe_note - 69.0) / 12.0)
}

/// Convert a pitch-bend value in semitones into a frequency multiplier.
///
/// Clamps to ±24 semitones — a reasonable safety bound since classic
/// 14-bit pitch bend is typically ±2 semitones and MPE per-note tuning
/// rarely exceeds ±48 (we cap conservatively so a malformed event can't
/// drive the modal bank past Nyquist).
#[inline]
pub fn pitch_bend_semitones_to_factor(semitones: f32) -> f32 {
    let clamped = semitones.clamp(-24.0, 24.0);
    2.0_f32.powf(clamped / 12.0)
}

/// Default pitch-bend range applied to `MidiPitchBend` events, in semitones.
///
/// Standard MIDI uses ±2 semitones by default; we follow that. The host
/// can send a higher-resolution per-note tuning via `PolyTuning` to override
/// for MPE setups.
pub const PITCH_BEND_RANGE_SEMITONES: f32 = 2.0;

#[derive(Clone, Copy, Debug)]
/// Snapshot of per-note controls captured at note-on time.
///
/// These values are copied into the voice so the audio thread can
/// trigger and render without touching shared state.
pub struct VoiceControls {
    /// Attack time for hit and specialty envelopes, in seconds.
    pub env_attack: f32,
    /// Decay time for the specialty ADSR, in seconds.
    pub env_decay: f32,
    /// Sustain level for the specialty ADSR, normalized to 0.0..=1.0.
    pub env_sustain: f32,
    /// Release time for hit and specialty envelopes, in seconds.
    pub env_release: f32,
    /// Onset stage time for the friction MSEG, in seconds.
    pub mseg_onset: f32,
    /// Onset stage level for the friction MSEG (0–1).
    pub mseg_onset_level: f32,
    /// Attack stage time for the friction MSEG, in seconds.
    pub mseg_attack: f32,
    /// Hold stage time for the friction MSEG, in seconds.
    pub mseg_hold: f32,
    /// Decay stage time for the friction MSEG, in seconds.
    pub mseg_decay: f32,
    /// Sustain level for the friction MSEG, normalized to 0.0..=1.0.
    pub mseg_sustain: f32,
    /// Release stage time for the friction MSEG, in seconds.
    pub mseg_release: f32,
    /// How much of the object's spring a friction note keeps at note-off: 1
    /// all of it, 0 none (its static push eases out over 1.5 s).
    pub release_snap: f32,
    /// Env Amount: every force envelope's depth against a flat push held
    /// while the key is down (the MSEG, and the Hit and Specialty envelopes
    /// through `EnvShape`, `scope-gesture-modifiers`).
    pub env_amount: f32,
    /// Sets every force envelope's peak level: `0.5 + 0.5·velocity_to_peak`.
    /// Despite the name it does not read velocity; velocity scales the whole
    /// envelope through the velocity-to-level gain.
    pub velocity_to_peak: f32,
    /// Selects the MSEG loop mode: off, forward, or ping-pong.
    pub loop_mode: i32,
    /// Index of the first stage included in the MSEG loop.
    pub loop_start_stage: i32,
    /// Index of the last stage included in the MSEG loop.
    pub loop_end_stage: i32,
    /// Divides every force envelope stage's time (MSEG, AD and ADSR).
    pub global_time_scale: f32,
    /// Velocity-to-level response of every force envelope.
    pub velocity_to_level: f32,
    /// Velocity-to-time response of every force envelope.
    pub velocity_to_time: f32,
    /// Curvature applied to every force envelope's segments.
    pub curve_tension: f32,
    /// Exciter pressure amount used to shape force and contact intensity.
    pub exciter_pressure: f32,
    /// Exciter speed amount used to shape motion and friction rate.
    pub exciter_speed: f32,
    /// Exciter roughness amount used to shape texture and noise.
    pub exciter_roughness: f32,
    /// Hand-strike mass multiplier.
    pub hand_mass: f32,
    /// Hand-strike spring stiffness.
    pub flesh_stiffness: f32,
    /// Hand-strike damping term.
    pub flesh_damping: f32,
    /// Hand-strike return-to-rest decay.
    pub mute_decay: f32,
    /// Shared felt/hard mallet mass.
    pub mallet_mass: f32,
    /// Felt-mallet low-velocity softness.
    pub felt_softness: f32,
    /// Felt-mallet hard-core stiffness.
    pub core_hardness: f32,
    /// Felt-mallet compression exponent.
    pub compression_curve: f32,
    /// Hard-mallet contact stiffness.
    pub material_stiffness: f32,
    /// Hard-mallet damping term.
    pub impact_damping: f32,
    /// Drumstick effective mass.
    pub stick_mass: f32,
    /// Drumstick tip stiffness.
    pub tip_stiffness: f32,
    /// Drumstick rebound amount.
    pub restitution_bounciness: f32,
    /// Drumstick micro-bounce count cap.
    pub micro_bounce_limit: f32,
    /// Wire-brush impulse density.
    pub wire_density: f32,
    /// Wire-brush spread duration.
    pub spread_duration: f32,
    /// Wire-brush stiffness emphasis.
    pub brush_wire_stiffness: f32,
    /// Wire-brush amplitude variance.
    pub amplitude_randomization: f32,
    /// Metal-pipe exciter mass.
    pub pipe_mass: f32,
    /// Metal-pipe contact stiffness.
    pub metal_stiffness: f32,
    /// Metal-pipe internal pitch shift.
    pub pipe_pitch: f32,
    /// Metal-pipe ring decay.
    pub pipe_ring_decay: f32,
    /// Metal-chain link count.
    pub link_count: f32,
    /// Metal-chain link mass.
    pub chain_mass: f32,
    /// Metal-chain impact spread.
    pub drop_envelope_spread: f32,
    /// Metal-chain rattle amount.
    pub internal_rattle: f32,
    /// Metal-chain rattle filter color.
    pub rattle_color: f32,
    /// Bow pressure.
    pub bow_pressure: f32,
    /// Bow speed.
    pub bow_speed: f32,
    /// Bow rosin grip.
    pub rosin_grip: f32,
    /// Bow slip curve.
    pub slip_curve: f32,
    /// Stiff-point scrape speed.
    pub scrape_speed: f32,
    /// Stiff-point pressure.
    pub point_pressure: f32,
    /// Stiff-point chatter pitch.
    pub chatter_pitch: f32,
    /// Stiff-point chatter damping.
    pub chatter_damping: f32,
    /// Grinding speed.
    pub grind_speed: f32,
    /// Grinding pressure.
    pub grind_pressure: f32,
    /// Grinding surface grit.
    pub surface_grit: f32,
    /// Grinding noise color.
    pub grit_color: f32,
    /// Corrugated drag speed.
    pub drag_speed: f32,
    /// Corrugated ridge spacing.
    pub ridge_spacing: f32,
    /// Corrugated ridge depth.
    pub ridge_depth: f32,
    /// Corrugated drag effective mass.
    pub drag_exciter_mass: f32,
    /// Tension-rise pull speed.
    pub pull_speed: f32,
    /// Tension-rise break threshold.
    pub break_threshold: f32,
    /// Tension-rise threshold jitter.
    pub slip_stochasticity: f32,
    /// Tension-rise sharpness.
    pub creak_sharpness: f32,
    /// Pneumatic jet air pressure.
    pub air_pressure: f32,
    /// Pneumatic jet nozzle width.
    pub nozzle_width: f32,
    /// Pneumatic jet turbulence non-linearity.
    pub turbulence_chaos: f32,
    /// Electromagnetic-hum mains frequency.
    pub mains_frequency: f32,
    /// Electromagnetic-hum coupling strength.
    pub coil_proximity: f32,
    /// Electromagnetic-hum harmonic sag.
    pub voltage_sag: f32,
    /// Tension-snap pull distance.
    pub pull_distance: f32,
    /// Tension-snap hook stiffness.
    pub hook_stiffness: f32,
    /// Tension-snap force threshold.
    pub snap_force: f32,
    /// Particle-rain spawn density.
    pub flow_rate: f32,
    /// Particle-rain particle mass.
    pub particle_mass: f32,
    /// Particle-rain mass variance.
    pub mass_variance: f32,
    /// Contact point along the resonator used for interaction modeling.
    pub strike_position: f32,
    /// Strength of the exciter-to-resonator coupling.
    pub coupling_stiffness: f32,
    /// Randomized movement around the strike position.
    pub position_wander: f32,
    /// How far the note's force envelope moves the strike position:
    /// `position_envelope · envelope · 0.5` is added to it, every sample.
    pub position_envelope: f32,
    /// Rate of the position wander, in hertz (0.1–5).
    pub position_wander_rate: f32,
    /// Pulls the resonator toward its fundamental mode.
    pub fundamental_anchor: f32,
    /// Resonator damping control; higher values shorten decay.
    pub res_damping: f32,
    /// Resonator brightness control; higher values emphasize upper modes.
    pub res_brightness: f32,
    /// Material thickness control passed into the resonator model.
    pub thickness: f32,
    /// Thermal coloration control passed into the resonator model.
    pub heat: f32,
    /// Viscous/material damping control passed into the resonator model.
    pub sludge: f32,
    /// Per-object character controls; only the active object's fields are used.
    pub character: CharacterParams,
    /// Multiplier applied to the requested resonator mode count.
    ///
    /// Driven by the active QualityMode at note-on (Eco=0.5x, Normal=1.0x,
    /// High=1.5x, Render=2.0x). The mode count is rounded and clamped to at
    /// least one so quality affects modal density, not just oversampling.
    pub mode_count_scale: f32,
}

impl Default for VoiceControls {
    fn default() -> Self {
        Self {
            env_attack: 0.05,
            env_decay: 0.3,
            env_sustain: 0.7,
            env_release: 0.5,
            mseg_onset: 0.01,
            mseg_onset_level: crate::params::DEFAULT_MSEG_ONSET_LEVEL,
            mseg_attack: 0.05,
            mseg_hold: 0.02,
            mseg_decay: 0.3,
            mseg_sustain: 0.5,
            mseg_release: 0.1,
            release_snap: 1.0,
            env_amount: 1.0,
            velocity_to_peak: 0.5,
            loop_mode: 0,
            loop_start_stage: 3,
            loop_end_stage: 4,
            global_time_scale: 1.0,
            velocity_to_level: 1.0,
            velocity_to_time: 0.15,
            curve_tension: 0.0,
            exciter_pressure: 0.5,
            exciter_speed: 0.5,
            exciter_roughness: 0.3,
            hand_mass: 1.7,
            flesh_stiffness: 0.425,
            flesh_damping: 0.75,
            mute_decay: 0.9245,
            mallet_mass: 1.5,
            felt_softness: 0.94,
            core_hardness: 2.5,
            compression_curve: 2.9,
            material_stiffness: 2.75,
            impact_damping: 0.46,
            stick_mass: 0.65,
            tip_stiffness: 3.8,
            restitution_bounciness: 0.41,
            micro_bounce_limit: 4.0,
            wire_density: 46.0,
            spread_duration: 130.0,
            brush_wire_stiffness: 0.3,
            amplitude_randomization: 0.3,
            pipe_mass: 1.5,
            metal_stiffness: 3.0,
            pipe_pitch: 1.1,
            pipe_ring_decay: 0.9795,
            link_count: 9.0,
            chain_mass: 0.8,
            drop_envelope_spread: 220.0,
            internal_rattle: 0.3,
            rattle_color: 0.3,
            bow_pressure: 1.1,
            bow_speed: 1.05,
            rosin_grip: 0.485,
            slip_curve: 0.485,
            scrape_speed: 0.82,
            point_pressure: 0.8,
            chatter_pitch: 0.52,
            chatter_damping: 0.66,
            grind_speed: 0.82,
            grind_pressure: 1.0,
            surface_grit: 0.3,
            grit_color: 0.3,
            drag_speed: 0.82,
            ridge_spacing: 0.143,
            ridge_depth: 0.6,
            drag_exciter_mass: 1.1,
            pull_speed: 0.8,
            break_threshold: 0.85,
            slip_stochasticity: 0.3,
            creak_sharpness: 0.56,
            air_pressure: 1.1,
            nozzle_width: 0.85,
            turbulence_chaos: 0.6,
            mains_frequency: 80.0,
            coil_proximity: 1.0,
            voltage_sag: 0.6,
            pull_distance: 0.8,
            hook_stiffness: 1.2,
            snap_force: 0.67,
            flow_rate: 1.6,
            particle_mass: 0.525,
            mass_variance: 0.6,
            strike_position: 0.5,
            coupling_stiffness: 1.0,
            position_wander: 0.0,
            position_envelope: 0.0,
            position_wander_rate: 0.1,
            fundamental_anchor: 0.3,
            res_damping: 0.5,
            res_brightness: 0.5,
            thickness: 0.5,
            heat: 0.0,
            sludge: 0.0,
            character: CharacterParams::default(),
            mode_count_scale: 1.0,
        }
    }
}

/// Roughness's default, where its factor is exactly 1.
const ROUGHNESS_NEUTRAL: f32 = 0.3;

/// Pressure's force factor: `2^((p − 0.5)·4)`, from 0.25× (−12 dB) at 0
/// through exactly 1 at 0.5 to 4× (+12 dB) at 1
/// (`h06-wire-global-exciter-controls`, design Decision 1).
pub(crate) fn pressure_factor(pressure: f32) -> f32 {
    2.0_f32.powf((pressure.clamp(0.0, 1.0) - 0.5) * 4.0)
}

/// Speed's factor on motion-speed parameters: `2^((s − 0.5)·2)`, ×0.5 at 0,
/// exactly 1 at 0.5, ×2 at 1 (design Decision 2).
pub(crate) fn speed_factor(speed: f32) -> f32 {
    2.0_f32.powf((speed.clamp(0.0, 1.0) - 0.5) * 2.0)
}

/// Roughness's factor on grit and randomness parameters: `r / 0.3`, 0 at 0,
/// exactly 1 at 0.3, ×3.33 at 1 (design Decision 3).
pub(crate) fn roughness_factor(roughness: f32) -> f32 {
    roughness.clamp(0.0, 1.0) / ROUGHNESS_NEUTRAL
}

/// Host ranges (`src/params.rs`) of the dedicated parameters Speed and
/// Roughness scale. A scaled value is clamped to its parameter's range.
pub(crate) mod global_control_ranges {
    pub const BOW_SPEED: (f32, f32) = (0.1, 2.0);
    pub const SPREAD_DURATION: (f32, f32) = (10.0, 250.0);
    pub const DROP_ENVELOPE_SPREAD: (f32, f32) = (40.0, 400.0);
    pub const SCRAPE_SPEED: (f32, f32) = (0.1, 2.5);
    pub const GRIND_SPEED: (f32, f32) = (0.1, 2.5);
    pub const DRAG_SPEED: (f32, f32) = (0.1, 2.5);
    pub const PULL_SPEED: (f32, f32) = (0.05, 1.55);
    pub const FLOW_RATE: (f32, f32) = (0.1, 3.1);
    pub const ROSIN_GRIP: (f32, f32) = (0.05, 1.5);
    pub const AMPLITUDE_RANDOMIZATION: (f32, f32) = (0.0, 1.0);
    pub const INTERNAL_RATTLE: (f32, f32) = (0.0, 1.0);
    pub const SURFACE_GRIT: (f32, f32) = (0.0, 1.0);
    pub const SLIP_STOCHASTICITY: (f32, f32) = (0.0, 1.0);
    pub const TURBULENCE_CHAOS: (f32, f32) = (0.0, 2.0);
    pub const MASS_VARIANCE: (f32, f32) = (0.0, 2.0);
}

/// `value · factor`, clamped to `range`. A factor of exactly 1 leaves the
/// value untouched (no clamp), so the defaults stay bit-identical.
fn scale_in_range(value: f32, factor: f32, range: (f32, f32)) -> f32 {
    if factor == 1.0 {
        value
    } else {
        (value * factor).clamp(range.0, range.1)
    }
}

/// Apply the global Speed and Roughness to a note's dedicated exciter
/// controls (`h06-wire-global-exciter-controls`, design Decisions 2–4).
/// Speed multiplies each motion speed and divides each spread (faster motion,
/// shorter spread); Roughness multiplies each grit or randomness amount.
/// Exciters with no such parameter are left as they are.
pub(crate) fn apply_global_exciter_controls(controls: VoiceControls) -> VoiceControls {
    use global_control_ranges as r;
    let speed = speed_factor(controls.exciter_speed);
    let spread = 1.0 / speed;
    let rough = roughness_factor(controls.exciter_roughness);
    VoiceControls {
        bow_speed: scale_in_range(controls.bow_speed, speed, r::BOW_SPEED),
        spread_duration: scale_in_range(controls.spread_duration, spread, r::SPREAD_DURATION),
        drop_envelope_spread: scale_in_range(
            controls.drop_envelope_spread,
            spread,
            r::DROP_ENVELOPE_SPREAD,
        ),
        scrape_speed: scale_in_range(controls.scrape_speed, speed, r::SCRAPE_SPEED),
        grind_speed: scale_in_range(controls.grind_speed, speed, r::GRIND_SPEED),
        drag_speed: scale_in_range(controls.drag_speed, speed, r::DRAG_SPEED),
        pull_speed: scale_in_range(controls.pull_speed, speed, r::PULL_SPEED),
        flow_rate: scale_in_range(controls.flow_rate, speed, r::FLOW_RATE),
        rosin_grip: scale_in_range(controls.rosin_grip, rough, r::ROSIN_GRIP),
        amplitude_randomization: scale_in_range(
            controls.amplitude_randomization,
            rough,
            r::AMPLITUDE_RANDOMIZATION,
        ),
        internal_rattle: scale_in_range(controls.internal_rattle, rough, r::INTERNAL_RATTLE),
        surface_grit: scale_in_range(controls.surface_grit, rough, r::SURFACE_GRIT),
        slip_stochasticity: scale_in_range(
            controls.slip_stochasticity,
            rough,
            r::SLIP_STOCHASTICITY,
        ),
        turbulence_chaos: scale_in_range(controls.turbulence_chaos, rough, r::TURBULENCE_CHAOS),
        mass_variance: scale_in_range(controls.mass_variance, rough, r::MASS_VARIANCE),
        ..controls
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// Simplified envelope used for hit-style exciter families.
enum OneShotEnvelopePhase {
    /// Envelope is silent and inactive.
    Idle,
    /// Envelope is rising toward its peak.
    Attack,
    /// Envelope is falling from its peak by itself, key held or not.
    Fall,
    /// The fall is over and the key is still held: below Env Amount 1 the
    /// flat push holds the note here until note-off.
    Rest,
    /// Envelope is falling back to silence after note-off.
    Release,
}

/// The Gesture Modifiers as the Hit and Specialty envelopes read them, fixed
/// at note-on with the MSEG's laws (`scope-gesture-modifiers`). At the
/// neutral values (`NEUTRAL`) every use below is an exact identity, so the
/// envelopes are bit-identical to the ones before the modifiers reached
/// them.
#[derive(Clone, Copy, Debug, PartialEq)]
struct EnvShape {
    /// The level the AD's Attack reaches, `0.5 + 0.5 · Vel To Peak`.
    peak: f32,
    /// Vel To Peak itself: how far the ADSR's Attack overshoots Sustain
    /// ([`EnvShape::adsr_peak`]).
    overshoot: f32,
    /// Every stage's time step multiplier, `Global Time · (1 − Vel To Time ·
    /// (1 − vs))` with `vs = 0.5 + 0.5 · velocity`.
    time_scale: f32,
    /// The level's velocity gain, `(1 − Vel To Level) + Vel To Level · vs`.
    gain: f32,
    /// Env Amount: the envelope's share against a flat push.
    amount: f32,
    /// Curve, bending every segment as `MSEG::apply_curve` does.
    curve: f32,
}

impl EnvShape {
    const NEUTRAL: Self = Self {
        peak: 1.0,
        overshoot: 1.0,
        time_scale: 1.0,
        gain: 1.0,
        amount: 1.0,
        curve: 0.0,
    };

    /// The MSEG's laws (`configure_envelope`'s Friction arm and `MSEG`),
    /// with the same clamps.
    fn new(controls: &VoiceControls, velocity_norm: f32) -> Self {
        let vs = 0.5 + velocity_norm * 0.5;
        let vtl = controls.velocity_to_level.clamp(0.0, 1.0);
        let vtt = controls.velocity_to_time.clamp(0.0, 1.0);
        Self {
            peak: (0.5 + controls.velocity_to_peak.clamp(0.0, 1.0) * 0.5).clamp(0.0, 1.0),
            overshoot: controls.velocity_to_peak.clamp(0.0, 1.0),
            time_scale: controls.global_time_scale.clamp(0.1, 10.0) * (1.0 - vtt * (1.0 - vs)),
            gain: (1.0 - vtl) + vtl * vs,
            amount: controls.env_amount.clamp(0.0, 1.0),
            curve: controls.curve_tension.clamp(-1.0, 1.0),
        }
    }

    /// The level the ADSR's Attack reaches over `sustain`:
    /// `1 − (1 − S)·(1 − Vel To Peak)`, Sustain at 0 (no overshoot) and 1.0
    /// at 1 (exactly, so the neutral ADSR is unchanged). Relative to
    /// Sustain, not the AD's `0.5 + 0.5·v`, so the default 0.5 keeps a Decay
    /// to fall: with the AD's law the peak (0.75) sat on the default Sustain
    /// (0.7) and Decay did nothing (maintainer, 2026-12-06).
    fn adsr_peak(&self, sustain: f32) -> f32 {
        1.0 - (1.0 - sustain) * (1.0 - self.overshoot)
    }

    /// A linear segment's level from `start` to `end`, bent by Curve on its
    /// progress. Straight (Curve 0) it is `level` itself, untouched.
    fn bend(&self, level: f32, start: f32, end: f32) -> f32 {
        if self.curve.abs() < 0.001 || start == end {
            return level;
        }
        let progress = ((level - start) / (end - start)).clamp(0.0, 1.0);
        start + (end - start) * MSEG::apply_curve(progress, self.curve)
    }

    /// An attack's level from 0 to `peak`. Curve bends it only when above 0
    /// (a fast start): the attack scales the contact force of strikes that
    /// land in its first milliseconds, and a slow-starting bend all but
    /// silenced them (Hand Strike −60 dB, Tension Snap −16 dB at Curve −1;
    /// maintainer, 2026-12-06). Below 0, Curve bends the falls only.
    fn bend_attack(&self, level: f32, peak: f32) -> f32 {
        if self.curve > 0.0 {
            self.bend(level, 0.0, peak)
        } else {
            level
        }
    }

    /// Env Amount's blend of the envelope with the flat gate.
    fn shaped(&self, envelope: f32, gate: f32) -> f32 {
        self.amount * envelope + (1.0 - self.amount) * gate
    }

    /// The force level: the shaped level times velocity's gain.
    fn output(&self, shaped: f32) -> f32 {
        (shaped * self.gain).clamp(0.0, 1.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// ADSR envelope used for specialty exciter families.
enum AdsrPhase {
    /// Envelope is silent and inactive.
    Idle,
    /// Envelope is rising toward full level.
    Attack,
    /// Envelope is falling toward the sustain level.
    Decay,
    /// Envelope is holding its sustain level until note-off.
    Sustain,
    /// Envelope is falling back to silence after note-off.
    Release,
}

/// Test-only: the stereo path's rattle, independent per channel (the
/// default) or shared (the old mono rattle) (`m17-decorrelate-damage-rattle`).
#[cfg(test)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RattleMode {
    Independent,
    Shared,
}

#[cfg(test)]
thread_local! {
    /// The rattle mode voices created on this thread start with.
    pub(crate) static RATTLE_MODE_DEFAULT: std::cell::Cell<RattleMode> =
        const { std::cell::Cell::new(RattleMode::Independent) };
}

/// One polyphonic voice containing a resonator, envelope state, and
/// every exciter implementation used by the instrument.
pub struct Voice {
    active: bool,
    /// The key is up but the sustain pedal holds the note: the voice stays
    /// `active` until the pedal lifts (`m13-sustain-pedal-and-panic`).
    pedal_held: bool,
    rendering: bool,
    note: u8,
    velocity: f32,
    exciter_type: i32,
    excitation_sent: bool,
    resonator: ModalResonator,

    // One slot per exciter family so dispatch stays allocation-free.
    bow_exciter: BowExciter,
    hand_strike: HandStrike,
    felt_mallet: FeltMallet,
    hard_mallet: HardMallet,
    drumstick: Drumstick,
    wire_brush: WireBrush,
    metal_pipe: MetalPipe,
    metal_chain: MetalChain,
    stiff_point: StiffPointScrape,
    heavy_grinding: HeavyGrinding,
    corrugated_drag: CorrugatedDrag,
    tension_rise: TensionRise,
    pneumatic_jet: PneumaticJet,
    electromagnetic_hum: ElectromagneticHum,
    tension_snap: TensionSnap,
    particle_rain: ParticleRain,

    peak_hold: f32,
    /// Largest |sample| fed to the output clamp since note-on. Lets tests
    /// check that default notes don't overdrive (`normalize-object-loudness`).
    pre_clamp_peak: f32,
    /// Extra multiplier on the exciter force, 1.0 in use. Tests raise it to
    /// probe contact stability far above the default drive
    /// (`stabilize-mallet-and-grinding-contact`).
    pub(crate) drive_scale: f32,
    /// Whether the drive governor may turn the exciter force down. Always
    /// on in use; tests turn it off to probe the contact's own stability
    /// (`resolve-exciter-tradeoffs`).
    pub(crate) governor_enabled: bool,
    /// The governor's follower of the ring bound.
    governor_level: f32,
    /// The governor's gain on the exciter force.
    governor_gain: f32,
    /// Whether the global Pressure, Speed and Roughness controls apply.
    /// Always on in use; tests turn it off to render a note as it was before
    /// the controls were connected (`h06-wire-global-exciter-controls`).
    pub(crate) global_controls_enabled: bool,
    /// The voice plays a kit pad (`per-key-kits`): live control updates
    /// skip it, and `pad_gain` scales its output.
    pad_voice: bool,
    pad_gain: f32,
    /// The force factor Pressure asks for (see `pressure_factor`).
    pressure_target: f32,
    /// The smoothed Pressure force factor, following `pressure_target`.
    pressure_gain: f32,
    /// How far the force envelope moves the strike position (Position
    /// Envelope, 0..1; `h09-route-envelope-to-strike-position`).
    position_envelope_amount: f32,
    /// Whether the resonator tracks its ring bound this sample.
    ring_tracking: bool,
    frames_below_threshold: u32,
    start_frame: u64,
    excitation_value: f32,
    excitation_state: f32,
    excitation_decay: f32,
    highpass_state: f32,
    damage_amount: f32,
    /// Noise for the damage rattle (`resolve-exciter-tradeoffs`): the mono
    /// path's and the stereo path's left channel.
    rattle_noise: crate::dsp::utils::noise::Noise,
    /// The stereo path's right-channel rattle noise, an independent stream
    /// so the rattle spreads with the image (`m17-decorrelate-damage-rattle`).
    rattle_noise_right: crate::dsp::utils::noise::Noise,
    /// Test-only: which rattle the stereo path adds.
    #[cfg(test)]
    rattle_mode: RattleMode,
    /// Test-only: the last stereo sample's rattle, left and right.
    #[cfg(test)]
    rattle_tap: (f32, f32),
    sample_rate: f32,
    /// Per-sample constants converted for `sample_rate` (see `set_rate`).
    rate: VoiceRateConstants,
    exciter_family: ExciterFamily,
    one_shot_phase: OneShotEnvelopePhase,
    /// Whether the next attack step is the first of the note.
    one_shot_first_step: bool,
    one_shot_level: f32,
    one_shot_attack: f32,
    one_shot_release: f32,
    adsr_phase: AdsrPhase,
    adsr_level: f32,
    adsr_attack: f32,
    adsr_decay: f32,
    adsr_sustain: f32,
    adsr_release: f32,
    /// The ADSR's level when the note was released: Release ramps from it
    /// to 0 over `adsr_release`, whatever the Sustain level
    /// (`fix-specialty-adsr-release`).
    adsr_release_from: f32,
    /// The Gesture Modifiers for the Hit and Specialty envelopes.
    env_shape: EnvShape,
    /// The Hit or Specialty envelope's last shaped level (before velocity's
    /// gain): a note-off releases from it.
    env_last_shaped: f32,
    /// The one-shot's shaped level at note-off; Release falls from it.
    one_shot_release_from: f32,
    mseg: MSEG,
    /// The friction exciter's static push (`SnapEase`).
    snap: SnapEase,
    /// Release Snap of this note: 1 lets go with the envelope, below it `snap`
    /// eases.
    release_snap: f32,

    // MIDI expression state. The voice combines per-channel and per-note
    // expression sources, so MPE, classic CC1+aftertouch, and poly pressure
    // can all reach the same destinations without stepping on each other.
    /// Pitch bend in semitones. Channel-wide; updated by MidiPitchBend events.
    pitch_bend_semitones: f32,
    /// Channel pressure (aftertouch), `0.0..=1.0`. Updated by MidiChannelPressure.
    channel_pressure: f32,
    /// Per-note pressure (poly aftertouch), `0.0..=1.0`. Maxed with channel pressure.
    poly_pressure: f32,
    /// CC1 mod wheel, `0.0..=1.0`. Routed to brightness boost.
    mod_wheel: f32,

    // Note addressing (`m12-per-note-expression`).
    /// The host's voice ID for the note that started this voice, if any.
    voice_id: Option<i32>,
    /// The MIDI channel of the note that started this voice.
    channel: u8,
    /// Per-note tuning in semitones (`PolyTuning`), added to the channel
    /// bend.
    note_tuning_semitones: f32,
    /// Samples left in a choke fade; 0 when not choking.
    choke_remaining: u32,
}

const TAIL_ENERGY_THRESHOLD: f32 = 1e-4;
/// Frames of near-silence before a released tail deactivates, at 48 kHz.
const TAIL_DEACTIVATE_FRAMES: u32 = 4800;
/// Length of a host choke's fade to silence: 2 ms at 48 kHz
/// (`m12-per-note-expression`).
const CHOKE_FADE_FRAMES: u32 = 96;
/// Per-sample peak-hold decay, at 48 kHz.
const PEAK_DECAY: f32 = 0.999;
/// Drive level per exciter ID (index 0 unused): the force multiplier that
/// puts each exciter's median note, over every object at C2/C4/C6 (velocity
/// 127, default controls), at a pre-clamp peak of about 0.35
/// (`resolve-exciter-tradeoffs`). Banks are normalized to one strike level,
/// so what remains is each exciter's own drive. Louder notes are left to the
/// drive governor rather than turning the exciter down everywhere. The
/// levels come from `print_exciter_overdrive`; HandStrike, TensionSnap and
/// MetalPipe respond non-linearly to their drive (the contact solve), so
/// theirs were found by bracketing rather than in one step.
///
/// HandStrike's level is its `HAND_SCALE` by construction: the hand sees the
/// resonator in units of `HAND_SCALE` displacements, so with the two equal
/// it meets the surface it met at a drive of 1 (median 0.0063) while its
/// force, and so its output, is `HAND_SCALE` times larger (0.35).
const EXCITER_DRIVE_LEVEL: [f32; 17] = [
    1.0,
    2.1664e-02,
    crate::dsp::exciters::hand_strike::HAND_SCALE,
    8.1953e-01,
    5.7269e+00,
    9.2944e-01,
    5.3012e-01,
    5.4100e-01,
    4.4000e-01,
    2.1089e-02,
    2.6216e-03,
    1.9438e-02,
    9.0962e-02,
    5.9898e-03,
    3.2879e-03,
    6.2745e-01,
    4.4103e-02,
];

/// Pole and input gain of the voice's one-pole high-pass boost, at 48 kHz.
/// The resonator's ring bound weights each mode by this filter's response.
/// (The gain is kept as its own literal: `1.0 − 0.8` isn't exactly `0.2` in
/// f32.)
const HIGHPASS_POLE: f32 = crate::dsp::resonators::core::OUTPUT_HIGHPASS_POLE;
const HIGHPASS_GAIN: f32 = 0.2;
/// Boost of the high-passed signal per unit of normalized velocity.
const HIGHPASS_BOOST: f32 = 1.5;

/// Drive governor (`resolve-exciter-tradeoffs`, design Decision 1). Above
/// this level of the followed ring bound, the exciter force is scaled by
/// `(GOVERNOR_THRESHOLD / level)^GOVERNOR_ORDER`. A sustained note driven
/// `x` times over the threshold then settles at `x^(1/(order + 1))` of it:
/// +1.3 dB for 12 dB over.
const GOVERNOR_THRESHOLD: f32 = 0.7;
const GOVERNOR_ORDER: i32 = 8;
/// The bound no single sample's force may push the ring bound past, so a
/// strike that comes faster than the follower can react still stays under
/// full scale. 0.9 keeps the margin `stabilize-mallet-and-grinding-contact`
/// specifies for HardMallet and HeavyGrinding, for every exciter.
const GOVERNOR_CEILING: f32 = 0.9;
/// The follower's attack and release time constants, in seconds.
const GOVERNOR_ATTACK_S: f32 = 0.001;
const GOVERNOR_RELEASE_S: f32 = 0.2;
/// Time constant of the smoother on live Pressure changes, in seconds: short
/// enough to follow automation, long enough to avoid zipper noise.
const PRESSURE_SMOOTHING_S: f32 = 0.010;
/// Time constant of the low-pass that finds a friction exciter's static push
/// (20 Hz), in seconds.
const SNAP_PUSH_S: f32 = 1.0 / (2.0 * std::f32::consts::PI * 20.0);
/// How long the eased share of the static push takes to let go, in seconds.
const SNAP_EASE_S: f32 = 1.5;

/// The voice's per-sample constants for one sample rate. Each is exactly its
/// 48 kHz value at 48 kHz (`fix-sample-rate-time-constants`).
#[derive(Clone, Copy, Debug)]
struct VoiceRateConstants {
    sample_rate: f32,
    highpass_pole: f32,
    highpass_gain: f32,
    peak_decay: f32,
    tail_frames: u32,
    governor_attack: f32,
    governor_release: f32,
    pressure_smoothing: f32,
    snap_smoothing: f32,
    choke_frames: u32,
}

/// One-pole follower coefficient for time constant `seconds`, at 48 kHz.
fn follower_coefficient(seconds: f32) -> f32 {
    1.0 - (-1.0 / (seconds * rate::REFERENCE_RATE)).exp()
}

impl VoiceRateConstants {
    fn for_rate(sample_rate: f32) -> Self {
        let r = rate::ratio(sample_rate);
        Self {
            sample_rate,
            highpass_pole: rate::decay(HIGHPASS_POLE, r),
            highpass_gain: if r == 1.0 {
                HIGHPASS_GAIN
            } else {
                1.0 - rate::decay(HIGHPASS_POLE, r)
            },
            peak_decay: rate::decay(PEAK_DECAY, r),
            tail_frames: rate::frames(TAIL_DEACTIVATE_FRAMES, r),
            governor_attack: rate::smoother(follower_coefficient(GOVERNOR_ATTACK_S), r),
            governor_release: rate::smoother(follower_coefficient(GOVERNOR_RELEASE_S), r),
            pressure_smoothing: rate::smoother(follower_coefficient(PRESSURE_SMOOTHING_S), r),
            snap_smoothing: rate::smoother(follower_coefficient(SNAP_PUSH_S), r),
            choke_frames: rate::frames(CHOKE_FADE_FRAMES, r).max(1),
        }
    }
}

/// Eases a friction exciter's static push out after note-off, so the object
/// settles back instead of springing (`add-release-snap`).
///
/// While the note is held it tracks the slow part of the force. After
/// note-off a share of that part, `1 − snap²`, falls as a raised cosine over
/// [`SNAP_EASE_S`]; where the force envelope drops it sooner,
/// [`push`](Self::push) makes up the difference. The rest leaves with the
/// envelope, so the spring keeps `snap²` of its size. At Release Snap 1 the
/// voice never calls it.
#[derive(Clone, Debug, Default)]
struct SnapEase {
    /// The force's slow part while held.
    slow: f32,
    /// The force envelope at the last held sample.
    held_envelope: f32,
    /// Samples since note-off, and the ease's length (0 = not easing).
    elapsed: u32,
    length: u32,
}

impl SnapEase {
    fn track(&mut self, force: f32, envelope: f32, smoothing: f32) {
        self.slow += smoothing * (force - self.slow);
        self.held_envelope = envelope;
    }

    /// Start easing `1 − snap²` of the push.
    fn release(&mut self, snap: f32, sample_rate: f32) {
        self.slow *= 1.0 - snap * snap;
        self.elapsed = 0;
        self.length = if self.held_envelope > 0.0 {
            (SNAP_EASE_S * sample_rate) as u32
        } else {
            0
        };
    }

    fn is_easing(&self) -> bool {
        self.elapsed < self.length
    }

    /// The push to add to a force whose own static part follows `envelope`.
    fn push(&mut self, envelope: f32) -> f32 {
        self.elapsed += 1;
        let t = self.elapsed as f32 / self.length as f32;
        let ramp = 0.5 + 0.5 * (std::f32::consts::PI * t).cos();
        self.slow * (ramp - envelope / self.held_envelope).max(0.0)
    }
}

impl Voice {
    /// Create an inactive voice with default resonator and exciter state.
    ///
    /// The voice starts muted and is only activated by `note_on`.
    ///
    /// # Returns
    ///
    /// A ready-to-use voice instance.
    pub fn new() -> Self {
        Self {
            active: false,
            pedal_held: false,
            rendering: false,
            note: 60,
            velocity: 0.0,
            exciter_type: 0,
            excitation_sent: false,
            resonator: ModalResonator::with_profile(ModalProfileId::Pipe),

            bow_exciter: BowExciter::new(),
            hand_strike: HandStrike::new(),
            felt_mallet: FeltMallet::new(),
            hard_mallet: HardMallet::new(),
            drumstick: Drumstick::new(),
            wire_brush: WireBrush::new(),
            metal_pipe: MetalPipe::new(),
            metal_chain: MetalChain::new(),
            stiff_point: StiffPointScrape::new(),
            heavy_grinding: HeavyGrinding::new(),
            corrugated_drag: CorrugatedDrag::new(),
            tension_rise: TensionRise::new(),
            pneumatic_jet: PneumaticJet::new(),
            electromagnetic_hum: ElectromagneticHum::new(),
            tension_snap: TensionSnap::new(),
            particle_rain: ParticleRain::new(),

            peak_hold: 0.0,
            pre_clamp_peak: 0.0,
            drive_scale: 1.0,
            governor_enabled: true,
            governor_level: 0.0,
            governor_gain: 1.0,
            global_controls_enabled: true,
            pad_voice: false,
            pad_gain: 1.0,
            pressure_target: 1.0,
            pressure_gain: 1.0,
            position_envelope_amount: 0.0,
            ring_tracking: false,
            frames_below_threshold: 0,
            start_frame: 0,
            excitation_value: 0.0,
            excitation_state: 0.0,
            excitation_decay: 0.5,
            highpass_state: 0.0,
            damage_amount: 0.0,
            rattle_noise: crate::dsp::utils::noise::Noise::default(),
            rattle_noise_right: crate::dsp::utils::noise::Noise::default(),
            #[cfg(test)]
            rattle_mode: RATTLE_MODE_DEFAULT.with(|m| m.get()),
            #[cfg(test)]
            rattle_tap: (0.0, 0.0),
            sample_rate: 48000.0,
            rate: VoiceRateConstants::for_rate(48_000.0),
            exciter_family: ExciterFamily::Hit,
            one_shot_phase: OneShotEnvelopePhase::Idle,
            one_shot_first_step: false,
            one_shot_level: 0.0,
            one_shot_attack: 0.05,
            one_shot_release: 0.5,
            adsr_phase: AdsrPhase::Idle,
            adsr_level: 0.0,
            adsr_attack: 0.05,
            adsr_decay: 0.3,
            adsr_sustain: 0.7,
            adsr_release: 0.5,
            adsr_release_from: 0.0,
            env_shape: EnvShape::NEUTRAL,
            env_last_shaped: 0.0,
            one_shot_release_from: 0.0,
            snap: SnapEase::default(),
            release_snap: 1.0,
            mseg: MSEG::new(),

            pitch_bend_semitones: 0.0,
            channel_pressure: 0.0,
            poly_pressure: 0.0,
            mod_wheel: 0.0,

            voice_id: None,
            channel: 0,
            note_tuning_semitones: 0.0,
            choke_remaining: 0,
        }
    }

    fn configure_envelope(
        &mut self,
        exciter_type: i32,
        velocity_norm: f32,
        controls: VoiceControls,
    ) {
        self.snap = SnapEase::default();
        self.release_snap = controls.release_snap.clamp(0.0, 1.0);
        self.exciter_family = ExciterType::from_int(exciter_type).family();
        self.env_shape = EnvShape::new(&controls, velocity_norm);
        self.env_last_shaped = 0.0;

        // Each family gets a different envelope model so the voice can
        // remain allocation-free while still matching the exciter behavior.
        match self.exciter_family {
            ExciterFamily::Hit => {
                self.one_shot_phase = OneShotEnvelopePhase::Attack;
                self.one_shot_level = 0.0;
                self.one_shot_first_step = true;
                self.one_shot_attack = controls.env_attack.max(0.001);
                self.one_shot_release = controls.env_release.max(0.001);
                self.mseg = MSEG::new();
                self.adsr_phase = AdsrPhase::Idle;
            }
            ExciterFamily::Specialty => {
                self.adsr_phase = AdsrPhase::Attack;
                self.adsr_level = 0.0;
                self.adsr_attack = controls.env_attack.max(0.001);
                self.adsr_decay = controls.env_decay.max(0.001);
                self.adsr_sustain = controls.env_sustain.clamp(0.0, 1.0);
                self.adsr_release = controls.env_release.max(0.001);
                self.adsr_release_from = 0.0;
                self.one_shot_phase = OneShotEnvelopePhase::Idle;
                self.mseg = MSEG::new();
            }
            ExciterFamily::Friction => {
                let mut mseg = MSEG::new();
                mseg.set_sample_rate(self.sample_rate);
                mseg.set_stage_times(
                    controls.mseg_onset,
                    controls.mseg_attack,
                    controls.mseg_hold,
                    controls.mseg_decay,
                    controls.mseg_release,
                );
                let peak_level =
                    (0.5 + controls.velocity_to_peak.clamp(0.0, 1.0) * 0.5).clamp(0.0, 1.0);
                mseg.set_stage_levels(
                    controls.mseg_onset_level,
                    peak_level,
                    controls.mseg_sustain,
                    0.0,
                );
                mseg.set_curves(
                    controls.curve_tension,
                    controls.curve_tension,
                    controls.curve_tension,
                    controls.curve_tension,
                );
                let loop_mode = match controls.loop_mode {
                    1 => LoopMode::Forward,
                    2 => LoopMode::PingPong,
                    _ => LoopMode::Off,
                };
                mseg.set_loop(
                    loop_mode,
                    controls.loop_start_stage as u8,
                    controls.loop_end_stage as u8,
                );
                mseg.set_velocity_response(controls.velocity_to_level, controls.velocity_to_time);
                mseg.set_env_amount(controls.env_amount);
                mseg.set_global_time_scale(controls.global_time_scale);
                mseg.trigger(velocity_norm);
                self.mseg = mseg;
                self.one_shot_phase = OneShotEnvelopePhase::Idle;
                self.one_shot_level = 0.0;
            }
        }
    }

    fn process_force_envelope(&mut self) -> f32 {
        // Each family gets a different envelope model so the voice can
        // remain allocation-free while still matching the exciter behavior.
        // The Hit and Specialty envelopes follow the Gesture Modifiers with
        // the MSEG's laws (`scope-gesture-modifiers`, `EnvShape`).
        let shape = self.env_shape;
        match self.exciter_family {
            ExciterFamily::Hit => {
                let dt = 1.0 / self.sample_rate.max(1.0);
                // Stage times run from the peak to 0, as before, at every
                // peak; Global Time and Vel To Time scale the step.
                let peak = shape.peak;
                let step_dt = peak * (dt * shape.time_scale);
                let (envelope, gate) = match self.one_shot_phase {
                    OneShotEnvelopePhase::Idle => return 0.0,
                    OneShotEnvelopePhase::Attack => {
                        // Sampled at sample centres: the first step is half
                        // a step, so a short strike on the ramp has the same
                        // area at every rate (`resolve-exciter-tradeoffs`).
                        let step = if std::mem::take(&mut self.one_shot_first_step) {
                            0.5
                        } else {
                            1.0
                        };
                        self.one_shot_level =
                            (self.one_shot_level + step * step_dt / self.one_shot_attack).min(peak);
                        if self.one_shot_level >= peak {
                            self.one_shot_phase = OneShotEnvelopePhase::Fall;
                        }
                        // The flat gate rises with the attack.
                        (
                            shape.bend_attack(self.one_shot_level, peak),
                            self.one_shot_level / peak,
                        )
                    }
                    OneShotEnvelopePhase::Fall => {
                        self.one_shot_level =
                            (self.one_shot_level - step_dt / self.one_shot_release).max(0.0);
                        if self.one_shot_level <= 0.0 {
                            self.one_shot_phase = if shape.amount < 1.0 {
                                OneShotEnvelopePhase::Rest
                            } else {
                                OneShotEnvelopePhase::Idle
                            };
                        }
                        (shape.bend(self.one_shot_level, peak, 0.0), 1.0)
                    }
                    OneShotEnvelopePhase::Rest => (0.0, 1.0),
                    OneShotEnvelopePhase::Release => {
                        // From the shaped level at note-off, at the fall's
                        // slope; the flat push fades with it.
                        self.one_shot_level =
                            (self.one_shot_level - step_dt / self.one_shot_release).max(0.0);
                        if self.one_shot_level <= 0.0 {
                            self.one_shot_phase = OneShotEnvelopePhase::Idle;
                        }
                        let from = self.one_shot_release_from;
                        return shape.output(shape.bend(self.one_shot_level, from, 0.0));
                    }
                };
                let shaped = shape.shaped(envelope, gate);
                self.env_last_shaped = shaped;
                shape.output(shaped)
            }
            ExciterFamily::Specialty => {
                let dt = 1.0 / self.sample_rate.max(1.0);
                let step_dt = dt * shape.time_scale;
                let sustain = self.adsr_sustain;
                // At Sustain 0 with no overshoot the peak is 0; keep the
                // Attack's division and gate finite.
                let peak = shape.adsr_peak(sustain).max(1e-6);
                let (envelope, gate) = match self.adsr_phase {
                    AdsrPhase::Idle => return 0.0,
                    AdsrPhase::Attack => {
                        self.adsr_level =
                            (self.adsr_level + peak * step_dt / self.adsr_attack).min(peak);
                        if self.adsr_level >= peak {
                            self.adsr_phase = AdsrPhase::Decay;
                        }
                        (
                            shape.bend_attack(self.adsr_level, peak),
                            self.adsr_level / peak,
                        )
                    }
                    AdsrPhase::Decay => {
                        // From the peak toward Sustain, down (or up, when
                        // Sustain is above a low peak).
                        let decay_rate = (peak - sustain) / self.adsr_decay.max(dt);
                        let next = self.adsr_level - decay_rate * step_dt;
                        let reached = if peak >= sustain {
                            self.adsr_level = next.max(sustain);
                            self.adsr_level <= sustain
                        } else {
                            self.adsr_level = next.min(sustain);
                            self.adsr_level >= sustain
                        };
                        if reached {
                            self.adsr_phase = AdsrPhase::Sustain;
                        }
                        (shape.bend(self.adsr_level, peak, sustain), 1.0)
                    }
                    // `note_off` moves Sustain to Release itself.
                    AdsrPhase::Sustain => (sustain, 1.0),
                    AdsrPhase::Release => {
                        // From the shaped level at note-off, so every
                        // released note reaches 0 in Release. Released in
                        // Sustain at neutral modifiers, that level is the
                        // Sustain level: the slope is unchanged.
                        let from = self.adsr_release_from;
                        let release_rate = from / self.adsr_release.max(dt);
                        self.adsr_level = (self.adsr_level - release_rate * step_dt).max(0.0);
                        if self.adsr_level <= 0.0 {
                            self.adsr_phase = AdsrPhase::Idle;
                        }
                        return shape.output(shape.bend(self.adsr_level, from, 0.0));
                    }
                };
                let shaped = shape.shaped(envelope, gate);
                self.env_last_shaped = shaped;
                shape.output(shaped)
            }
            ExciterFamily::Friction => self.mseg.process_sample(),
        }
    }

    fn release_force_envelope(&mut self) {
        // Each family gets a different envelope model so the voice can
        // remain allocation-free while still matching the exciter behavior.
        // Hit and Specialty release from their shaped level, so Env Amount's
        // flat push fades with the envelope.
        match self.exciter_family {
            ExciterFamily::Hit => {
                if !matches!(
                    self.one_shot_phase,
                    OneShotEnvelopePhase::Idle | OneShotEnvelopePhase::Release
                ) {
                    self.one_shot_phase = OneShotEnvelopePhase::Release;
                    self.one_shot_release_from = self.env_last_shaped;
                    self.one_shot_level = self.env_last_shaped;
                }
            }
            ExciterFamily::Specialty => {
                if self.adsr_phase != AdsrPhase::Idle && self.adsr_phase != AdsrPhase::Release {
                    self.adsr_phase = AdsrPhase::Release;
                    self.adsr_release_from = self.env_last_shaped;
                    self.adsr_level = self.env_last_shaped;
                }
            }
            ExciterFamily::Friction => {
                self.mseg.release();
                if self.release_snap < 1.0 {
                    self.snap.release(self.release_snap, self.sample_rate);
                }
            }
        }
    }

    /// Trigger the voice with default envelope controls.
    ///
    /// This is the simple entry point used when the caller does not need
    /// per-note control overrides.
    ///
    /// # Arguments
    ///
    /// * `note` - MIDI note number for the new voice.
    /// * `velocity` - MIDI velocity used to scale excitation energy.
    /// * `profile_id` - Resonator profile to load for the voice.
    /// * `start_frame` - Audio frame when the note began.
    /// * `size` - Material size parameter passed into the resonator.
    /// * `rust` - Material rust parameter passed into the resonator.
    /// * `damage` - Material damage parameter passed into the resonator.
    /// * `exciter_type` - Integer selector for the exciter model.
    ///
    /// # Returns
    ///
    /// This method mutates the voice in place and returns nothing.
    // Kept as positional API to avoid widening the voice/manager call graph for a Clippy-only cleanup.
    #[allow(clippy::too_many_arguments)]
    pub fn note_on(
        &mut self,
        note: u8,
        velocity: f32,
        profile_id: ModalProfileId,
        start_frame: u64,
        size: f32,
        rust: f32,
        damage: f32,
        exciter_type: i32,
    ) {
        self.note_on_with_controls(
            note,
            velocity,
            profile_id,
            start_frame,
            size,
            rust,
            damage,
            exciter_type,
            VoiceControls::default(),
        );
    }

    /// Trigger the voice with explicit envelope and exciter controls.
    ///
    /// Used by the host path in `src/lib.rs` when parameter snapshots need
    /// to be applied at note-on time.
    ///
    /// # Arguments
    ///
    /// * `note` - MIDI note number for the new voice.
    /// * `velocity` - MIDI velocity used to scale excitation energy.
    /// * `profile_id` - Resonator profile to load for the voice.
    /// * `start_frame` - Audio frame when the note began.
    /// * `size` - Material size parameter passed into the resonator.
    /// * `rust` - Material rust parameter passed into the resonator.
    /// * `damage` - Material damage parameter passed into the resonator.
    /// * `exciter_type` - Integer selector for the exciter model.
    /// * `controls` - Complete per-voice control snapshot.
    ///
    /// # Returns
    ///
    /// This method mutates the voice in place and returns nothing.
    // Mirrors the host parameter snapshot shape; grouping would be a broader API refactor.
    #[allow(clippy::too_many_arguments)]
    pub fn note_on_with_controls(
        &mut self,
        note: u8,
        velocity: f32,
        profile_id: ModalProfileId,
        start_frame: u64,
        size: f32,
        rust: f32,
        damage: f32,
        exciter_type: i32,
        controls: VoiceControls,
    ) {
        self.active = true;
        self.pedal_held = false;
        self.rendering = true;
        self.note = note;
        self.pad_voice = false;
        self.pad_gain = 1.0;
        self.velocity = velocity;
        let exciter_type = ExciterType::from_int(exciter_type).to_int();
        self.exciter_type = exciter_type;
        self.excitation_sent = false;
        self.peak_hold = 0.0;
        self.pre_clamp_peak = 0.0;
        self.governor_level = 0.0;
        self.governor_gain = 1.0;
        // Pressure starts each note at its target, unsmoothed.
        self.pressure_target = if self.global_controls_enabled {
            pressure_factor(controls.exciter_pressure)
        } else {
            1.0
        };
        self.pressure_gain = self.pressure_target;
        self.frames_below_threshold = 0;
        self.start_frame = start_frame;
        // One seed per note (and so per voice), a separate stream for each
        // noise consumer.
        {
            use crate::dsp::utils::noise::{note_seed, salted};
            let seed = note_seed(note, velocity, start_frame);
            self.rattle_noise.reseed(salted(seed, 0));
            self.rattle_noise_right.reseed(salted(seed, 1));
            self.wire_brush.reseed(salted(seed, 6));
            self.metal_chain.reseed(salted(seed, 8));
            self.heavy_grinding.reseed(salted(seed, 10));
            self.tension_rise.reseed(salted(seed, 12));
            self.pneumatic_jet.reseed(salted(seed, 13));
            self.particle_rain.reseed(salted(seed, 16));
        }
        let velocity_norm = (velocity / 127.0).clamp(0.0, 1.0);
        let clamped_damage = damage.clamp(0.0, 10.0);
        self.damage_amount = clamped_damage;
        // The algorithmic per-object generator is the only resonator path; the
        // profile tables now contribute only mode counts (see core.rs). The
        // bank is rebuilt in the voice's preallocated buffers so note-on never
        // allocates on the audio thread.
        self.resonator.rebuild_in_place(
            profile_id,
            SizeScale::new(size),
            RustAmount::new(rust),
            DamageAmount::new(clamped_damage),
            ThicknessAmount::new(controls.thickness),
            HeatAmount::new(controls.heat),
            SludgeAmount::new(controls.sludge),
            midi_to_hz(note),
            controls.res_damping,
            controls.res_brightness,
            controls.character,
            controls.mode_count_scale,
            self.sample_rate as u32,
        );
        self.resonator.set_interaction_params(
            controls.strike_position,
            controls.coupling_stiffness,
            controls.position_wander,
            controls.position_wander_rate,
            controls.fundamental_anchor,
            self.sample_rate,
        );
        self.set_position_envelope_amount(controls.position_envelope);
        // Carry the current channel pitch bend into the new note so a held
        // bend doesn't reset every time a fresh key is pressed. Channel
        // pressure and mod wheel persist for the same reason; poly pressure
        // is per-note and must reset.
        self.poly_pressure = 0.0;
        // A new note starts untuned, unaddressed and not choking; the manager
        // sets the address right after (`set_address`).
        self.note_tuning_semitones = 0.0;
        self.voice_id = None;
        self.channel = 0;
        self.choke_remaining = 0;
        self.apply_pitch();
        self.configure_envelope(exciter_type, velocity_norm, controls);

        // The global Speed and Roughness scale the dedicated exciter controls
        // the dispatch below reads.
        let controls = if self.global_controls_enabled {
            apply_global_exciter_controls(controls)
        } else {
            controls
        };
        let v_norm = velocity_norm;
        // Dispatch the requested exciter family in place; each branch
        // configures the model and triggers it with the current velocity.
        match exciter_type {
            1 => {
                self.bow_exciter.set_parameters(
                    controls.bow_pressure,
                    controls.bow_speed,
                    controls.rosin_grip,
                    controls.slip_curve,
                );
                self.bow_exciter.trigger(v_norm);
            }
            2 => {
                self.hand_strike.set_parameters(
                    controls.hand_mass,
                    controls.flesh_stiffness,
                    controls.flesh_damping,
                    controls.mute_decay,
                );
                self.hand_strike.trigger(v_norm);
            }
            3 => {
                self.felt_mallet.set_parameters(
                    controls.mallet_mass,
                    controls.felt_softness,
                    controls.core_hardness,
                    controls.compression_curve,
                );
                self.felt_mallet.trigger(v_norm);
            }
            4 => {
                self.hard_mallet.set_parameters(
                    controls.mallet_mass,
                    controls.material_stiffness,
                    controls.impact_damping,
                );
                self.hard_mallet.trigger(v_norm);
            }
            5 => {
                self.drumstick.set_parameters(
                    controls.stick_mass,
                    controls.tip_stiffness,
                    controls.restitution_bounciness,
                    controls.micro_bounce_limit.round() as u32,
                );
                self.drumstick.trigger(v_norm);
            }
            6 => {
                self.wire_brush.set_parameters(
                    controls.wire_density.round() as u32,
                    controls.spread_duration,
                    controls.brush_wire_stiffness,
                    controls.amplitude_randomization,
                );
                self.wire_brush.trigger(v_norm);
            }
            7 => {
                self.metal_pipe.set_parameters(
                    controls.pipe_mass,
                    controls.metal_stiffness,
                    controls.pipe_pitch,
                    controls.pipe_ring_decay,
                );
                self.metal_pipe.trigger(v_norm);
            }
            8 => {
                self.metal_chain.set_parameters(
                    controls.link_count.round() as u32,
                    controls.chain_mass,
                    controls.drop_envelope_spread,
                    controls.internal_rattle,
                    controls.rattle_color,
                );
                self.metal_chain.trigger(v_norm);
            }
            9 => {
                self.stiff_point.set_parameters(
                    controls.scrape_speed,
                    controls.point_pressure,
                    controls.chatter_pitch,
                    controls.chatter_damping,
                );
                self.stiff_point.trigger(v_norm);
            }
            10 => {
                self.heavy_grinding.set_parameters(
                    controls.grind_speed,
                    controls.grind_pressure,
                    controls.surface_grit,
                    controls.grit_color,
                );
                self.heavy_grinding.trigger(v_norm);
            }
            11 => {
                self.corrugated_drag.set_parameters(
                    controls.drag_speed,
                    controls.ridge_spacing,
                    controls.ridge_depth,
                    controls.drag_exciter_mass,
                );
                self.corrugated_drag.trigger(v_norm);
            }
            12 => {
                self.tension_rise.set_parameters(
                    controls.pull_speed,
                    controls.break_threshold,
                    controls.slip_stochasticity,
                    controls.creak_sharpness,
                );
                self.tension_rise.trigger(v_norm);
            }
            13 => {
                self.pneumatic_jet.set_parameters(
                    controls.air_pressure,
                    controls.nozzle_width,
                    controls.turbulence_chaos,
                );
                self.pneumatic_jet.trigger(v_norm);
            }
            14 => {
                self.electromagnetic_hum.set_parameters(
                    controls.mains_frequency,
                    controls.coil_proximity,
                    controls.voltage_sag,
                );
                self.electromagnetic_hum.trigger(v_norm);
            }
            15 => {
                self.tension_snap.set_parameters(
                    controls.pull_distance,
                    controls.hook_stiffness,
                    controls.snap_force,
                );
                self.tension_snap.trigger(v_norm);
            }
            16 => {
                self.particle_rain.set_parameters(
                    controls.flow_rate,
                    controls.particle_mass,
                    controls.mass_variance,
                );
                self.particle_rain.trigger(v_norm);
            }
            _ => {}
        }

        self.excitation_value = velocity_norm;
        self.excitation_state = 0.0;
        self.excitation_decay = (0.985 - (velocity_norm * 0.35)).clamp(0.6, 0.985);
        self.highpass_state = 0.0;
    }

    /// Apply held-note automation: damping, brightness, and strike position
    /// for an already-rendering voice.
    ///
    /// Only the active (held) voices receive updates so tails decay with the
    /// timbre they had at note-on. Allocation-free; recomputes resonator mode
    /// coefficients and interaction-bus state in place.
    // Mirrors `VoiceManager::update_live_controls` so the per-buffer host
    // parameter shape stays positional. Grouping into a struct would force
    // a wider refactor across the lib.rs → manager → voice call chain.
    #[allow(clippy::too_many_arguments)]
    pub fn update_live_controls(
        &mut self,
        damping: f32,
        brightness: f32,
        strike_position: f32,
        coupling_stiffness: f32,
        position_wander: f32,
        position_envelope: f32,
        position_wander_rate: f32,
        fundamental_anchor: f32,
        exciter_pressure: f32,
        sample_rate: u32,
    ) {
        if !self.active || self.pad_voice {
            return;
        }
        self.set_position_envelope_amount(position_envelope);
        if self.global_controls_enabled {
            self.pressure_target = pressure_factor(exciter_pressure);
        }
        self.resonator
            .set_live_resonator_controls(damping, brightness, sample_rate);
        self.resonator.set_interaction_params(
            strike_position,
            coupling_stiffness,
            position_wander,
            position_wander_rate,
            fundamental_anchor,
            self.sample_rate,
        );
    }

    /// Set how far the force envelope moves the strike position. Turning it
    /// to 0 clears the offset, so a voice at 0 never touches it per sample.
    fn set_position_envelope_amount(&mut self, amount: f32) {
        let amount = amount.clamp(0.0, 1.0);
        if amount <= 0.0 {
            self.resonator.set_envelope_offset(0.0, 0.0);
        }
        self.position_envelope_amount = amount;
    }

    /// Apply a channel pitch bend in semitones to this voice.
    ///
    /// Rebuilds the resonator mode coefficients in place via
    /// `ModalResonator::set_pitch_bend_factor`. Allocation-free.
    pub fn set_pitch_bend_semitones(&mut self, semitones: f32) {
        self.pitch_bend_semitones = semitones;
        self.apply_pitch();
    }

    /// Apply a per-note tuning (`PolyTuning`) in semitones to this voice, on
    /// top of the channel bend. Allocation-free.
    pub fn set_note_tuning_semitones(&mut self, semitones: f32) {
        if semitones.is_finite() {
            self.note_tuning_semitones = semitones;
            self.apply_pitch();
        }
    }

    /// Retune the bank for the channel bend plus the per-note tuning
    /// (clamped to ±24 semitones together). A factor that hasn't changed is
    /// skipped by `set_pitch_bend_factor`.
    fn apply_pitch(&mut self) {
        let factor =
            pitch_bend_semitones_to_factor(self.pitch_bend_semitones + self.note_tuning_semitones);
        self.resonator
            .set_pitch_bend_factor(factor, self.sample_rate as u32);
    }

    /// Record the host's address of the note that started this voice.
    pub fn set_address(&mut self, voice_id: Option<i32>, channel: u8) {
        self.voice_id = voice_id;
        self.channel = channel;
    }

    /// The host's voice ID of this voice's note, if it gave one.
    pub fn voice_id(&self) -> Option<i32> {
        self.voice_id
    }

    /// The MIDI channel of this voice's note.
    pub fn channel(&self) -> u8 {
        self.channel
    }

    /// Host choke: release the note and fade the voice to silence over
    /// `CHOKE_FADE_FRAMES` (2 ms), then return it to idle. No-op on an idle
    /// or already-choking voice.
    pub fn choke(&mut self) {
        if !self.rendering || self.choke_remaining != 0 {
            return;
        }
        self.note_off();
        self.choke_remaining = self.rate.choke_frames;
    }

    /// Whether the voice is fading out after a choke.
    pub fn is_choking(&self) -> bool {
        self.choke_remaining != 0
    }

    /// One sample of the choke fade: the gain for this sample, linear from
    /// just under 1 down to 0 on the last sample, after which the voice is
    /// idle. Out of line: it only runs for 2 ms after a choke.
    #[cold]
    #[inline(never)]
    fn choke_gain(&mut self) -> f32 {
        self.choke_remaining -= 1;
        let gain = self.choke_remaining as f32 / self.rate.choke_frames as f32;
        if self.choke_remaining == 0 {
            self.reset();
        }
        gain
    }

    /// Update channel pressure (`MidiChannelPressure`) for this voice.
    #[inline]
    pub fn set_channel_pressure(&mut self, value: f32) {
        self.channel_pressure = value.clamp(0.0, 1.0);
    }

    /// Update per-note (poly) pressure (`PolyPressure`) for this voice.
    #[inline]
    pub fn set_poly_pressure(&mut self, value: f32) {
        self.poly_pressure = value.clamp(0.0, 1.0);
    }

    /// Test-only: the voice's per-note (poly) pressure.
    #[cfg(test)]
    pub(crate) fn poly_pressure_for_test(&self) -> f32 {
        self.poly_pressure
    }

    /// Update CC1 mod wheel for this voice (channel-wide expression source).
    #[inline]
    pub fn set_mod_wheel(&mut self, value: f32) {
        self.mod_wheel = value.clamp(0.0, 1.0);
    }

    /// Effective pressure used by the expression scaler: max of channel and
    /// poly pressure so MPE (poly) and classic (channel) aftertouch both reach
    /// the same destination.
    #[inline]
    fn effective_pressure(&self) -> f32 {
        self.channel_pressure.max(self.poly_pressure)
    }

    /// Per-sample output gain shaped by expression. Pressure raises gain up
    /// to ~+3.5 dB; mod wheel adds ~+2 dB so CC1 sweeps stay distinct from
    /// pressure on hosts that only send one of the two. The cap keeps a
    /// single voice's expressioned output ≲ 1.8; the voice sum is not
    /// normalized, so the output limiter absorbs dense 16-voice peaks.
    #[inline]
    fn expression_gain(&self) -> f32 {
        1.0 + self.effective_pressure() * 0.5 + self.mod_wheel * 0.3
    }

    /// Release the voice and begin its tail phase.
    ///
    /// The resonator is allowed to decay naturally; only the excitation
    /// source is told to release immediately.
    pub fn note_off(&mut self) {
        self.active = false;
        self.pedal_held = false;
        self.release_force_envelope();
        // The friction and specialty exciters keep running: the MSEG's or
        // the ADSR's release fades them out (`fix-inert-controls`; stopping
        // them here cut the release off, so MSEG Release and Release did
        // nothing). A short release still lets go at once.
    }

    /// Make the voice just started a kit pad on `key` (`per-key-kits`): it
    /// answers note-offs and expression on `key` while sounding at the
    /// note it was started with, keeps its stored controls, and plays at
    /// `gain`.
    pub(crate) fn mark_pad(&mut self, key: u8, gain: f32) {
        self.note = key;
        self.pad_voice = true;
        self.pad_gain = gain;
    }

    /// Whether the voice plays a kit pad.
    pub fn is_pad_voice(&self) -> bool {
        self.pad_voice
    }

    /// Test-only access to the voice's resonator.
    #[cfg(test)]
    pub(crate) fn resonator_for_test(&self) -> &ModalResonator {
        &self.resonator
    }

    /// Whether the sustain pedal is holding this note after its key was
    /// released (the voice is still `active`).
    pub fn is_pedal_held(&self) -> bool {
        self.pedal_held
    }

    /// Mark a held note as kept by the sustain pedal after its key-up.
    pub(crate) fn hold_by_pedal(&mut self) {
        if self.active {
            self.pedal_held = true;
        }
    }

    /// Report whether the voice's note is held (not yet released).
    ///
    /// `note_off` clears this at once; the voice can keep sounding afterwards
    /// while its tail decays (see `is_rendering`). Voice stealing relies on
    /// this held-only meaning to tell held notes from released tails.
    ///
    /// # Returns
    ///
    /// `true` while the note is held; `false` once released or idle.
    pub fn is_active(&self) -> bool {
        self.active
    }

    /// Silence the voice and return it to idle without allocating, as if its
    /// tail had finished. The next note-on rebuilds the resonator and
    /// re-triggers its exciter, so only the state that could leak sound or
    /// expression into that note is cleared here.
    pub fn reset(&mut self) {
        self.active = false;
        self.pedal_held = false;
        self.rendering = false;
        self.excitation_sent = false;
        self.resonator.clear_state();
        self.peak_hold = 0.0;
        self.frames_below_threshold = 0;
        self.excitation_value = 0.0;
        self.excitation_state = 0.0;
        self.highpass_state = 0.0;
        self.rattle_noise.reseed(0);
        self.rattle_noise_right.reseed(0);
        self.one_shot_phase = OneShotEnvelopePhase::Idle;
        self.one_shot_level = 0.0;
        self.adsr_phase = AdsrPhase::Idle;
        self.adsr_level = 0.0;
        self.adsr_release_from = 0.0;
        self.env_last_shaped = 0.0;
        self.one_shot_release_from = 0.0;
        self.mseg = MSEG::new();
        self.snap = SnapEase::default();
        self.pitch_bend_semitones = 0.0;
        self.channel_pressure = 0.0;
        self.poly_pressure = 0.0;
        self.mod_wheel = 0.0;
        self.note_tuning_semitones = 0.0;
        self.voice_id = None;
        self.choke_remaining = 0;
    }

    pub fn is_rendering(&self) -> bool {
        self.rendering
    }

    /// Return the MIDI note currently assigned to the voice.
    ///
    /// # Returns
    ///
    /// The active MIDI note number.
    pub fn note(&self) -> u8 {
        self.note
    }

    /// Return the decaying peak used by the stealing algorithm.
    ///
    /// # Returns
    ///
    /// The current peak-hold value.
    pub fn peak_hold(&self) -> f32 {
        self.peak_hold
    }

    /// Return the audio frame when the voice was started.
    ///
    /// # Returns
    ///
    /// The frame counter snapshot captured at note-on time.
    pub fn start_frame(&self) -> u64 {
        self.start_frame
    }

    /// Test-only accessor for whether the MSEG loop is engaged on this voice.
    /// Used to verify Drone-mode wiring.
    #[cfg(test)]
    pub(crate) fn mseg_loop_enabled_for_test(&self) -> bool {
        self.mseg.is_loop_enabled()
    }

    /// The voice's force envelope, as note-on configured it.
    #[cfg(test)]
    pub(crate) fn mseg_for_test(&self) -> &crate::dsp::envelopes::MSEG {
        &self.mseg
    }

    /// Track the host sample rate, re-deriving per-sample constants when it
    /// changes. Cheap when unchanged (one comparison). Called every sample
    /// while the voice renders, and by `VoiceManager::set_sample_rate` for
    /// every voice, idle ones included, so a voice that has never played
    /// starts its first note at the host's rate.
    pub(crate) fn set_rate(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate;
        if self.rate.sample_rate != sample_rate {
            self.rate = VoiceRateConstants::for_rate(sample_rate);
            self.bow_exciter.set_sample_rate(sample_rate);
            self.hand_strike.set_sample_rate(sample_rate);
            self.felt_mallet.set_sample_rate(sample_rate);
            self.hard_mallet.set_sample_rate(sample_rate);
            self.drumstick.set_sample_rate(sample_rate);
            self.wire_brush.set_sample_rate(sample_rate);
            self.metal_pipe.set_sample_rate(sample_rate);
            self.metal_chain.set_sample_rate(sample_rate);
            self.stiff_point.set_sample_rate(sample_rate);
            self.heavy_grinding.set_sample_rate(sample_rate);
            self.corrugated_drag.set_sample_rate(sample_rate);
            self.tension_rise.set_sample_rate(sample_rate);
            self.pneumatic_jet.set_sample_rate(sample_rate);
            self.electromagnetic_hum.set_sample_rate(sample_rate);
            self.tension_snap.set_sample_rate(sample_rate);
            self.particle_rain.set_sample_rate(sample_rate);
            // A note-on gives each new friction MSEG the voice's rate; a
            // rate change while one plays reaches it here.
            self.mseg.set_sample_rate(sample_rate);
        }
    }

    /// The damage rattle's gain for this sample: 0 at Damage 0 or while
    /// the resonator's level is under a damage-dependent threshold, else
    /// louder with Damage and with the level above the threshold.
    fn rattle_gain(&self, signal_level: f32) -> f32 {
        if self.damage_amount <= 0.0 {
            return 0.0;
        }
        let threshold = 0.02 + (1.0 - self.damage_amount.min(1.0)) * 0.15;
        if signal_level < threshold {
            return 0.0;
        }
        // Plain white noise at half level (it was called `highpass_noise`,
        // but nothing high-passes it).
        0.5 * self.damage_amount.min(1.0) * (signal_level - threshold) * 0.08
    }

    /// The mono path's damage rattle: white noise gated by the resonator's
    /// level, louder with Damage.
    fn rattle_noise(&mut self, signal_level: f32) -> f32 {
        let gain = self.rattle_gain(signal_level);
        if gain == 0.0 {
            return 0.0;
        }
        // Per-sample white noise added to the output: hold its audible-band
        // level at any rate.
        let ratio = crate::dsp::utils::rate::ratio(self.sample_rate);
        crate::dsp::utils::rate::white_noise(self.rattle_noise.bipolar(), ratio) * gain
    }

    /// The stereo path's damage rattle, `(left, right)`: one gate from the
    /// mono level, an independent noise stream per channel at the same
    /// level, so the rattle spreads with the image instead of sitting in
    /// the centre (`m17-decorrelate-damage-rattle`). The left channel draws
    /// the mono path's stream.
    fn rattle_noise_stereo(&mut self, signal_level: f32) -> (f32, f32) {
        #[cfg(test)]
        match self.rattle_mode {
            RattleMode::Independent => {}
            RattleMode::Shared => {
                let rattle = self.rattle_noise(signal_level);
                return (rattle, rattle);
            }
        }
        let gain = self.rattle_gain(signal_level);
        if gain == 0.0 {
            return (0.0, 0.0);
        }
        let ratio = crate::dsp::utils::rate::ratio(self.sample_rate);
        let left = crate::dsp::utils::rate::white_noise(self.rattle_noise.bipolar(), ratio);
        let right = crate::dsp::utils::rate::white_noise(self.rattle_noise_right.bipolar(), ratio);
        (left * gain, right * gain)
    }

    /// The resonator's response to this sample's exciter force, as the
    /// exciter sees it: scaled by everything the voice multiplies the force
    /// by (`stabilize-mallet-and-grinding-contact`).
    fn contact_prediction(&mut self, envelope: f32) -> crate::dsp::ContactPrediction {
        let scale = envelope * self.force_scale();
        let prediction = self
            .resonator
            .contact_prediction(self.sample_rate as u32)
            .scaled(scale);
        match self.governor_force_limit() {
            Some(limit) => prediction.limited(limit / scale.abs().max(f32::MIN_POSITIVE)),
            None => prediction,
        }
    }

    /// Everything the voice multiplies the exciter's force by, after the
    /// envelope: drive level, test drive, the governor's smooth gain and the
    /// global Pressure.
    fn force_scale(&self) -> f32 {
        let governor = if self.governor_enabled {
            self.governor_gain
        } else {
            1.0
        };
        EXCITER_DRIVE_LEVEL[self.exciter_type.clamp(0, 16) as usize]
            * self.drive_scale
            * governor
            * self.pressure_gain
    }

    /// The governor's per-sample ceiling: cap `force` so it can't push the
    /// ring bound past `GOVERNOR_CEILING`. Contact exciters see the same cap
    /// in their prediction (`ContactPrediction::limit`). The modes only decay
    /// without force, so the bound after the last sample is an upper bound
    /// on where this sample starts.
    fn apply_governor_ceiling(&mut self, force: f32) -> f32 {
        match self.governor_force_limit() {
            Some(limit) => force.clamp(-limit, limit),
            None => force,
        }
    }

    /// The largest force this sample may apply, if the governor limits it.
    fn governor_force_limit(&mut self) -> Option<f32> {
        if !self.governor_enabled {
            return None;
        }
        let bound = self.resonator.ring_bound(self.sample_rate as u32);
        (bound.per_force > 0.0).then(|| (GOVERNOR_CEILING - bound.level).max(0.0) / bound.per_force)
    }

    /// The governor's follower, after the resonator has processed this
    /// sample's force: it follows the ring bound, and above
    /// `GOVERNOR_THRESHOLD` the gain is `(threshold / level)^GOVERNOR_ORDER`.
    /// The gain depends only on the current level, so a long ring that
    /// keeps the bound up after the force has dropped can't wind it down.
    fn update_governor(&mut self) {
        if !self.governor_enabled || !self.ring_tracking {
            return;
        }
        let level = self.resonator.ring_bound(self.sample_rate as u32).level;
        let k = if level > self.governor_level {
            self.rate.governor_attack
        } else {
            self.rate.governor_release
        };
        self.governor_level += k * (level - self.governor_level);
        self.governor_gain = if self.governor_level > GOVERNOR_THRESHOLD {
            (GOVERNOR_THRESHOLD / self.governor_level).powi(GOVERNOR_ORDER)
        } else {
            1.0
        };
    }

    fn process_exciter(&mut self) -> f32 {
        // Follow live Pressure changes. At rest (gain == target) this adds
        // exactly zero, so a constant Pressure stays bit-exact.
        self.pressure_gain +=
            self.rate.pressure_smoothing * (self.pressure_target - self.pressure_gain);

        // If there is no active envelope, there is nothing left to excite.
        // The specialty ADSR counts too: its release runs after the note
        // ends (`fix-inert-controls`; it used to be cut off here).
        if !self.active
            && !self.mseg.is_active()
            && !self.snap.is_easing()
            && self.one_shot_phase == OneShotEnvelopePhase::Idle
            && matches!(self.adsr_phase, AdsrPhase::Idle)
        {
            if self.position_envelope_amount > 0.0 {
                self.resonator
                    .set_envelope_offset(self.position_envelope_amount, 0.0);
            }
            return 0.0;
        }

        let res_disp = self.resonator.get_displacement();
        let res_vel = self.resonator.get_velocity();

        let envelope = self.process_force_envelope();
        // The force envelope moves the strike position, before this sample
        // is prepared (`h09-route-envelope-to-strike-position`). At amount 0
        // the offset stays at the 0 `set_position_envelope_amount` left.
        if self.position_envelope_amount > 0.0 {
            self.resonator
                .set_envelope_offset(self.position_envelope_amount, envelope);
        }
        self.ring_tracking = self.governor_enabled && envelope > 0.0;
        self.resonator
            .set_ring_tracking(self.ring_tracking, HIGHPASS_BOOST * self.velocity / 127.0);
        if envelope <= 0.0 {
            if self.snap.is_easing() {
                let push = self.snap.push(0.0);
                return self.apply_governor_ceiling(push);
            }
            return 0.0;
        }

        let excitation = match self.exciter_type {
            1 => self.bow_exciter.process_sample(res_vel),
            2 => {
                let prediction = self.contact_prediction(envelope);
                self.hand_strike.process_sample(prediction)
            }
            3 => {
                let prediction = self.contact_prediction(envelope);
                self.felt_mallet.process_sample(prediction)
            }
            4 => {
                let prediction = self.contact_prediction(envelope);
                self.hard_mallet.process_sample(prediction)
            }
            5 => {
                let prediction = self.contact_prediction(envelope);
                self.drumstick.process_sample(prediction)
            }
            6 => self.wire_brush.process_sample(res_disp, 0.0),
            7 => {
                let prediction = self.contact_prediction(envelope);
                self.metal_pipe.process_sample(prediction)
            }
            8 => {
                let prediction = self.contact_prediction(envelope);
                self.metal_chain.process_sample(prediction)
            }
            9 => self.stiff_point.process_sample(res_disp, res_vel),
            10 => {
                let prediction = self.contact_prediction(envelope);
                self.heavy_grinding.process_sample(prediction)
            }
            11 => self.corrugated_drag.process_sample(res_disp, res_vel),
            12 => self.tension_rise.process_sample(res_disp, res_vel),
            13 => self.pneumatic_jet.process_sample(res_disp, res_vel),
            14 => self.electromagnetic_hum.process_sample(res_disp, 0.0),
            15 => {
                let prediction = self.contact_prediction(envelope);
                self.tension_snap.process_sample(prediction)
            }
            16 => {
                let prediction = self.contact_prediction(envelope);
                self.particle_rain.process_sample(prediction)
            }
            _ => 0.0,
        };

        let mut force = excitation * envelope * self.force_scale();
        if self.release_snap < 1.0 && self.exciter_family == ExciterFamily::Friction {
            if self.active {
                self.snap.track(force, envelope, self.rate.snap_smoothing);
            } else if self.snap.is_easing() {
                force += self.snap.push(envelope);
            }
        }
        self.apply_governor_ceiling(force)
    }

    /// Render one mono sample from the voice, without allocating.
    ///
    /// # Arguments
    ///
    /// * `sample_rate` - Current host sample rate in hertz.
    ///
    /// # Returns
    ///
    /// The rendered mono sample.
    pub fn process_sample(&mut self, sample_rate: u32) -> f32 {
        self.render_frame(sample_rate, 0.0)
    }

    /// Render one stereo sample pair from the voice, without allocating. The
    /// exciter is mono; the resonator and the damage rattle spread it.
    ///
    /// # Arguments
    ///
    /// * `sample_rate` - Current host sample rate in hertz.
    /// * `width` - Stereo width control forwarded to the resonator.
    ///
    /// # Returns
    ///
    /// The rendered `(left, right)` sample pair.
    pub fn process_sample_stereo(&mut self, sample_rate: u32, width: f32) -> (f32, f32) {
        self.render_frame(sample_rate, width)
    }

    /// The voice's one per-sample pipeline, compiled once per [`Frame`]:
    /// exciter, resonator, rattle, high-pass boost, clamp, gains, and the
    /// tail tracking that ends the voice.
    #[inline(always)]
    fn render_frame<F: Frame>(&mut self, sample_rate: u32, width: f32) -> F {
        if !self.rendering {
            return F::SILENT;
        }

        self.set_rate(sample_rate as f32);
        let velocity_norm = self.velocity / 127.0;

        let excitation = self.process_exciter();
        let dry = F::resonate(&mut self.resonator, excitation, sample_rate, width);
        self.update_governor();

        // Guard the audio output against NaNs or infinities before it
        // leaves the voice boundary.
        let dry = dry.map(|x| {
            if !x.is_finite() || x.abs() < 1e-30 {
                0.0
            } else {
                x
            }
        });

        let mid = dry.mid();
        let rattle = F::rattle(self, mid.abs());
        let rattled = dry.plus(rattle);

        // The velocity-scaled high-pass boost is a mono path: it takes the
        // mid and the rattles' mean, and adds the same to each channel.
        let rattled_mid = mid + rattle.mid();
        self.highpass_state =
            self.rate.highpass_pole * self.highpass_state + self.rate.highpass_gain * rattled_mid;
        let highpass = rattled_mid - self.highpass_state;
        let boost_amount = velocity_norm * HIGHPASS_BOOST;
        let boosted = rattled.map(|x| x + (highpass * boost_amount));

        self.pre_clamp_peak = self.pre_clamp_peak.max(boosted.peak());
        let clamped = boosted.map(|x| x.clamp(-1.0, 1.0));
        // Expression (pressure + mod wheel) scales the post-clamp signal so
        // it can swell past unity without distorting the resonator path. The
        // global limiter at the plugin boundary handles any per-voice over-1.0
        // peaks the expression curve produces. A kit pad's level applies here
        // too (`per-key-kits`); 1.0 for every other voice, which leaves the
        // samples bit-identical.
        let gained = clamped.gain(self.expression_gain(), self.pad_gain);
        const DENORMAL_FLUSH: f32 = 1e-20;
        let flushed = gained.map(|x| x + DENORMAL_FLUSH - DENORMAL_FLUSH);

        // Track decaying peak energy so the manager can steal the quietest
        // voice and so inactive tails eventually self-disable.
        self.peak_hold = self.peak_hold.max(clamped.peak());
        self.peak_hold *= self.rate.peak_decay;
        if !self.active && self.peak_hold < TAIL_ENERGY_THRESHOLD {
            self.frames_below_threshold += 1;
            if self.frames_below_threshold >= self.rate.tail_frames {
                // `active` is already false here (the branch requires it).
                self.rendering = false;
            }
        } else {
            self.frames_below_threshold = 0;
        }

        if self.choke_remaining != 0 {
            let gain = self.choke_gain();
            return flushed.map(|x| x * gain);
        }
        flushed
    }
}

/// One output frame of a voice: a mono sample or a `(left, right)` pair.
/// Holds everything that differs between the voice's two entry points, so
/// [`Voice::render_frame`] is written once.
trait Frame: Copy {
    const SILENT: Self;
    fn resonate(
        resonator: &mut ModalResonator,
        excitation: f32,
        sample_rate: u32,
        width: f32,
    ) -> Self;
    /// The damage rattle at the resonator's `level`.
    fn rattle(voice: &mut Voice, level: f32) -> Self;
    fn mid(self) -> f32;
    /// The largest magnitude of any channel.
    fn peak(self) -> f32;
    fn plus(self, other: Self) -> Self;
    fn map(self, f: impl Fn(f32) -> f32) -> Self;
    /// Scale by both gains. Mono and stereo multiply in a different order,
    /// kept because it decides the last bit.
    fn gain(self, expression: f32, pad: f32) -> Self;
}

impl Frame for f32 {
    const SILENT: Self = 0.0;

    #[inline(always)]
    fn resonate(
        resonator: &mut ModalResonator,
        excitation: f32,
        sample_rate: u32,
        _width: f32,
    ) -> Self {
        resonator.process_sample(excitation, sample_rate)
    }

    #[inline(always)]
    fn rattle(voice: &mut Voice, level: f32) -> Self {
        voice.rattle_noise(level)
    }

    #[inline(always)]
    fn mid(self) -> f32 {
        self
    }

    #[inline(always)]
    fn peak(self) -> f32 {
        self.abs()
    }

    #[inline(always)]
    fn plus(self, other: Self) -> Self {
        self + other
    }

    #[inline(always)]
    fn map(self, f: impl Fn(f32) -> f32) -> Self {
        f(self)
    }

    #[inline(always)]
    fn gain(self, expression: f32, pad: f32) -> Self {
        self * expression * pad
    }
}

impl Frame for (f32, f32) {
    const SILENT: Self = (0.0, 0.0);

    #[inline(always)]
    fn resonate(
        resonator: &mut ModalResonator,
        excitation: f32,
        sample_rate: u32,
        width: f32,
    ) -> Self {
        resonator.process_sample_stereo(excitation, sample_rate, width)
    }

    #[inline(always)]
    fn rattle(voice: &mut Voice, level: f32) -> Self {
        let rattle = voice.rattle_noise_stereo(level);
        #[cfg(test)]
        {
            voice.rattle_tap = rattle;
        }
        rattle
    }

    #[inline(always)]
    fn mid(self) -> f32 {
        (self.0 + self.1) * 0.5
    }

    #[inline(always)]
    fn peak(self) -> f32 {
        self.0.abs().max(self.1.abs())
    }

    #[inline(always)]
    fn plus(self, other: Self) -> Self {
        (self.0 + other.0, self.1 + other.1)
    }

    #[inline(always)]
    fn map(self, f: impl Fn(f32) -> f32) -> Self {
        (f(self.0), f(self.1))
    }

    #[inline(always)]
    fn gain(self, expression: f32, pad: f32) -> Self {
        let gain = expression * pad;
        (self.0 * gain, self.1 * gain)
    }
}

impl Default for Voice {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::{midi_to_hz, Voice, VoiceControls};
    use crate::dsp::ModalProfileId;

    #[test]
    fn midi_69_is_a440() {
        assert!((midi_to_hz(69) - 440.0).abs() < 1e-3);
    }

    #[test]
    fn midi_57_is_a220() {
        assert!((midi_to_hz(57) - 220.0).abs() < 1e-3);
    }

    #[test]
    fn midi_60_is_c4() {
        let hz = midi_to_hz(60);
        assert!((hz - 261.626).abs() < 0.1);
    }

    #[test]
    fn hit_attack_has_the_same_area_at_every_rate() {
        // A short strike on the attack ramp: the envelope's area over its
        // first millisecond matches the continuous ramp `t / attack` at every
        // rate, because the ramp is sampled at sample centres
        // (`resolve-exciter-tradeoffs`, design Decision 5).
        let attack = 0.005;
        let window = 0.001;
        let exact = 0.5 * window * window / attack;
        for sample_rate in [44_100.0f32, 48_000.0, 96_000.0] {
            let mut voice = Voice::new();
            voice.set_rate(sample_rate);
            // The Gesture Modifiers at their neutral values: the ramp itself
            // (`scope-gesture-modifiers` scales its time and peak).
            let controls = VoiceControls {
                env_attack: attack,
                env_amount: 1.0,
                velocity_to_peak: 1.0,
                global_time_scale: 1.0,
                velocity_to_level: 0.0,
                velocity_to_time: 0.0,
                curve_tension: 0.0,
                ..VoiceControls::default()
            };
            voice.configure_envelope(0, 0.8, controls);
            let samples = (window * sample_rate).round() as usize;
            let area: f32 = (0..samples)
                .map(|_| voice.process_force_envelope())
                .sum::<f32>()
                / sample_rate;
            let duration = samples as f32 / sample_rate;
            let expected = exact * (duration / window).powi(2);
            assert!(
                (area / expected - 1.0).abs() < 0.005,
                "{sample_rate}: area {area:.4e}, continuous {expected:.4e}"
            );
        }
        // At the default Gesture Modifiers (a lower peak, velocity's gain
        // and time scale) the area is the same at every rate too.
        let area_at = |sample_rate: f32| {
            let mut voice = Voice::new();
            voice.set_rate(sample_rate);
            let controls = VoiceControls {
                env_attack: attack,
                ..VoiceControls::default()
            };
            voice.configure_envelope(0, 0.8, controls);
            let samples = (window * sample_rate).round() as usize;
            let area: f32 = (0..samples)
                .map(|_| voice.process_force_envelope())
                .sum::<f32>()
                / sample_rate;
            let duration = samples as f32 / sample_rate;
            area / (duration / window).powi(2)
        };
        let reference = area_at(48_000.0);
        for sample_rate in [44_100.0f32, 96_000.0] {
            let area = area_at(sample_rate);
            assert!(
                (area / reference - 1.0).abs() < 0.005,
                "default modifiers, {sample_rate}: area {area:.4e}, 48 kHz {reference:.4e}"
            );
        }
    }

    /// Triggers a Bow note's friction MSEG at 48 kHz with `controls` and
    /// returns the Onset stage's length in samples and the level it reached.
    fn friction_onset(controls: VoiceControls) -> (usize, f32) {
        use crate::dsp::Stage;
        let mut voice = Voice::new();
        voice.set_rate(48_000.0);
        // No velocity-to-time scaling, so the stage lasts exactly its time.
        let controls = VoiceControls {
            velocity_to_time: 0.0,
            ..controls
        };
        voice.configure_envelope(1, 0.8, controls);
        let mut samples = 0;
        let mut level = 0.0f32;
        while samples < 200_000 {
            let _ = voice.process_force_envelope();
            if voice.mseg.stage() != Stage::Onset {
                break;
            }
            level = voice.mseg.current_level();
            samples += 1;
        }
        (samples, level)
    }

    #[test]
    fn onset_time_and_level_are_separate() {
        // `m01-m04-m05-clarify-parameters` (M1): Onset Time sets only the
        // stage's length, Onset Level only its level.
        let with_time = |time: f32| {
            friction_onset(VoiceControls {
                mseg_onset: time,
                mseg_onset_level: 0.2,
                ..VoiceControls::default()
            })
        };
        let (short_len, short_level) = with_time(0.01);
        let (long_len, long_level) = with_time(0.5);
        assert!(
            (short_level - 0.2).abs() < 1e-3 && (long_level - 0.2).abs() < 1e-3,
            "onset levels {short_level} and {long_level}, want 0.2"
        );
        assert!(
            (short_len as i64 - 480).abs() <= 1 && (long_len as i64 - 24_000).abs() <= 1,
            "onset lengths {short_len} and {long_len} samples"
        );
    }

    #[test]
    fn default_onset_level_is_the_old_shared_level() {
        // The old code took the onset level from Onset (time) clamped to
        // 0–1. The new default keeps that level, so the default patch is
        // bit-identical (verified by render hash, see the change's design).
        let controls = VoiceControls::default();
        assert_eq!(
            controls.mseg_onset_level,
            controls.mseg_onset.clamp(0.0, 1.0)
        );
        let params = crate::params::CorrosionParams::default();
        assert_eq!(
            params.mseg_onset_level.value(),
            params.mseg_onset.value().clamp(0.0, 1.0)
        );
        assert_eq!(params.mseg_onset.value(), controls.mseg_onset);
    }

    #[test]
    fn voice_starts_inactive() {
        let voice = Voice::new();
        assert!(!voice.is_active());
    }

    #[test]
    fn note_on_activates_voice() {
        let mut voice = Voice::new();
        voice.note_on(60, 100.0, ModalProfileId::Pipe, 0, 1.0, 0.0, 0.0, 2);
        assert!(voice.is_active());
    }

    #[test]
    fn note_off_deactivates_voice() {
        let mut voice = Voice::new();
        voice.note_on(60, 100.0, ModalProfileId::Pipe, 0, 1.0, 0.0, 0.0, 2);
        voice.note_off();
        assert!(!voice.is_active());
    }

    #[test]
    fn note_off_natural_decay() {
        let mut voice = Voice::new();
        voice.note_on(60, 100.0, ModalProfileId::Pipe, 0, 1.0, 0.0, 0.0, 2);

        let sample_rate = 48_000u32;
        let note_off_frame = 4800;
        let total_frames = 48_000;

        let mut output = Vec::with_capacity(total_frames);
        for frame in 0..total_frames {
            if frame == note_off_frame {
                voice.note_off();
            }
            output.push(voice.process_sample(sample_rate));
        }

        let pre_rms: f32 = output[..note_off_frame]
            .iter()
            .map(|s| s * s)
            .sum::<f32>()
            .sqrt()
            / note_off_frame as f32;
        let post_rms: f32 = output[note_off_frame..]
            .iter()
            .map(|s| s * s)
            .sum::<f32>()
            .sqrt()
            / (total_frames - note_off_frame) as f32;

        assert!(pre_rms > 0.0, "pre-off should be audible");
        assert!(
            post_rms > pre_rms * 0.10,
            "post-off RMS ({post_rms}) should be > 10% of pre-off RMS ({pre_rms}) — natural decay, not cut"
        );
    }

    #[test]
    fn output_clamped_to_unit_range() {
        let mut voice = Voice::new();
        voice.note_on(60, 127.0, ModalProfileId::Pipe, 0, 1.0, 0.0, 0.0, 2);

        let sample_rate = 48_000u32;
        for _ in 0..48_000 {
            let sample = voice.process_sample(sample_rate);
            assert!(
                (-1.0..=1.0).contains(&sample),
                "output sample {sample} outside [-1, 1]"
            );
        }
    }

    #[test]
    fn output_finite_over_long_render() {
        let mut voice = Voice::new();
        voice.note_on(36, 127.0, ModalProfileId::Pipe, 0, 1.0, 0.0, 0.0, 2);

        let sample_rate = 48_000u32;
        for _ in 0..96_000 {
            let sample = voice.process_sample(sample_rate);
            assert!(sample.is_finite(), "non-finite output: {sample}");
        }
    }

    #[test]
    fn active_voice_not_falsely_deactivated() {
        let mut voice = Voice::new();
        voice.note_on(60, 100.0, ModalProfileId::Tank, 0, 1.0, 0.0, 0.0, 2);

        let sample_rate = 48_000u32;
        let half_second = 48_000 / 2;

        for _ in 0..half_second {
            voice.process_sample(sample_rate);
        }

        assert!(
            voice.is_active(),
            "voice should still be active at t=0.5s for tank profile"
        );
    }

    #[test]
    fn note_pitch_retargets_modal_bank() {
        let mut low_voice = Voice::new();
        let mut high_voice = Voice::new();

        low_voice.note_on(57, 100.0, ModalProfileId::Pipe, 0, 1.0, 0.0, 0.0, 2);
        high_voice.note_on(69, 100.0, ModalProfileId::Pipe, 0, 1.0, 0.0, 0.0, 2);

        let low_frequency = low_voice.resonator.modes[0].spec.frequency_hz;
        let high_frequency = high_voice.resonator.modes[0].spec.frequency_hz;

        assert!(
            high_frequency > low_frequency * 1.9,
            "expected higher note to retune modal bank: low={low_frequency}, high={high_frequency}"
        );
    }

    #[test]
    fn controls_change_resonator_specs() {
        let mut dark_voice = Voice::new();
        let mut bright_voice = Voice::new();

        dark_voice.note_on_with_controls(
            60,
            100.0,
            ModalProfileId::Pipe,
            0,
            1.0,
            0.0,
            0.0,
            1,
            VoiceControls {
                res_damping: 1.0,
                res_brightness: 0.0,
                ..VoiceControls::default()
            },
        );
        bright_voice.note_on_with_controls(
            60,
            100.0,
            ModalProfileId::Pipe,
            0,
            1.0,
            0.0,
            0.0,
            1,
            VoiceControls {
                res_damping: 0.0,
                res_brightness: 1.0,
                ..VoiceControls::default()
            },
        );

        assert!(
            dark_voice.resonator.modes[0].spec.decay_seconds
                < bright_voice.resonator.modes[0].spec.decay_seconds
        );
        assert!(
            dark_voice.resonator.modes.last().unwrap().spec.gain
                < bright_voice.resonator.modes.last().unwrap().spec.gain
        );
    }

    #[test]
    fn bow_controls_change_output() {
        let mut soft_voice = Voice::new();
        let mut aggressive_voice = Voice::new();

        soft_voice.note_on_with_controls(
            60,
            100.0,
            ModalProfileId::Pipe,
            0,
            1.0,
            0.0,
            0.0,
            1,
            VoiceControls {
                bow_pressure: 0.2,
                bow_speed: 0.2,
                rosin_grip: 0.1,
                slip_curve: 0.1,
                mseg_sustain: 0.2,
                ..VoiceControls::default()
            },
        );
        aggressive_voice.note_on_with_controls(
            60,
            100.0,
            ModalProfileId::Pipe,
            0,
            1.0,
            0.0,
            0.0,
            1,
            VoiceControls {
                bow_pressure: 2.0,
                bow_speed: 2.0,
                rosin_grip: 1.5,
                slip_curve: 1.5,
                mseg_sustain: 1.0,
                ..VoiceControls::default()
            },
        );

        let sample_rate = 48_000u32;
        let soft_energy: f32 = (0..1024)
            .map(|_| soft_voice.process_sample(sample_rate).abs())
            .sum();
        let aggressive_energy: f32 = (0..1024)
            .map(|_| aggressive_voice.process_sample(sample_rate).abs())
            .sum();

        assert!(aggressive_energy > soft_energy, "expected bow controls to change output: soft={soft_energy}, aggressive={aggressive_energy}");
    }

    #[test]
    fn character_param_changes_resonator_output() {
        // A curated per-object character control (Plate Aspect) must
        // measurably change the resonator output now that the algorithmic
        // path is the only path.
        let mut square_voice = Voice::new();
        let mut rect_voice = Voice::new();

        let mut square = VoiceControls::default();
        square.character.plate_aspect = 1.0;
        let mut rect = VoiceControls::default();
        rect.character.plate_aspect = 4.0;

        square_voice.note_on_with_controls(
            60,
            100.0,
            ModalProfileId::Plate,
            0,
            1.0,
            0.0,
            0.0,
            2,
            square,
        );
        rect_voice.note_on_with_controls(
            60,
            100.0,
            ModalProfileId::Plate,
            0,
            1.0,
            0.0,
            0.0,
            2,
            rect,
        );

        let sample_rate = 48_000u32;
        let mut square_energy = 0.0f32;
        let mut rect_energy = 0.0f32;
        for _ in 0..2048 {
            let s = square_voice.process_sample(sample_rate);
            let r = rect_voice.process_sample(sample_rate);
            assert!(s.is_finite());
            assert!(r.is_finite());
            square_energy += s.abs();
            rect_energy += r.abs();
        }

        assert!(
            (square_energy - rect_energy).abs() > 0.01,
            "plate aspect character param should measurably change resonator output"
        );
    }

    #[test]
    fn chain_resonator_tracks_pitch() {
        // Chain previously ignored the MIDI note; the fundamental must now
        // follow the note like the other objects.
        let mut low_voice = Voice::new();
        let mut high_voice = Voice::new();

        low_voice.note_on(45, 100.0, ModalProfileId::Chain, 0, 1.0, 0.0, 0.0, 2);
        high_voice.note_on(69, 100.0, ModalProfileId::Chain, 0, 1.0, 0.0, 0.0, 2);

        let low = low_voice.resonator.modes[0].spec.frequency_hz;
        let high = high_voice.resonator.modes[0].spec.frequency_hz;
        assert!(
            high > low * 1.5,
            "expected higher note to raise the chain cluster: low={low}, high={high}"
        );
    }

    #[test]
    fn mode_count_scale_changes_resonator_density() {
        // Eco should produce fewer modes than Render at note-on for the same
        // profile. The exact counts depend on the per-object generator, but
        // Render-scaled mode count must strictly exceed Eco-scaled mode count
        // for at least one profile we ship.
        let mut eco_voice = Voice::new();
        let mut render_voice = Voice::new();

        let eco = VoiceControls {
            mode_count_scale: 0.5,
            ..VoiceControls::default()
        };
        let render = VoiceControls {
            mode_count_scale: 2.0,
            ..VoiceControls::default()
        };

        eco_voice.note_on_with_controls(60, 100.0, ModalProfileId::Pipe, 0, 1.0, 0.0, 0.0, 2, eco);
        render_voice.note_on_with_controls(
            60,
            100.0,
            ModalProfileId::Pipe,
            0,
            1.0,
            0.0,
            0.0,
            2,
            render,
        );

        let eco_modes = eco_voice.resonator.modes.len();
        let render_modes = render_voice.resonator.modes.len();
        assert!(
            render_modes > eco_modes,
            "Render quality should produce more modes than Eco: eco={eco_modes}, render={render_modes}"
        );
    }

    #[test]
    fn held_note_damping_automation_shortens_decay() {
        // A long-sustaining specialty voice gets clobbered with maximum damping
        // mid-note. The resonator decay must collapse — proving held-note
        // automation actually retunes the modes after note-on.
        let mut voice = Voice::new();
        let bright = VoiceControls {
            res_damping: 0.0, // longest possible decay
            res_brightness: 0.5,
            ..VoiceControls::default()
        };
        // Pneumatic jet sustains as long as the note is held.
        voice.note_on_with_controls(
            60,
            127.0,
            ModalProfileId::Pipe,
            0,
            1.0,
            0.0,
            0.0,
            13,
            bright,
        );

        let sample_rate = 48_000u32;
        for _ in 0..4_096 {
            voice.process_sample(sample_rate);
        }

        let baseline_decay = voice.resonator.modes[0].spec.decay_seconds;

        voice.update_live_controls(
            1.0, // max damping → shortest decay
            0.5,
            0.5,
            1.0,
            0.0,
            0.0,
            0.1,
            0.3,
            0.5,
            sample_rate,
        );

        let damped_decay = voice.resonator.modes[0].spec.decay_seconds;
        assert!(
            damped_decay < baseline_decay * 0.5,
            "held-note damping automation should shorten decay: baseline={baseline_decay}, damped={damped_decay}"
        );
    }

    #[test]
    fn held_note_automation_skips_released_voices() {
        // Released (tail) voices keep their note-on snapshot so held-note
        // automation never reaches them.
        let mut voice = Voice::new();
        voice.note_on(60, 100.0, ModalProfileId::Pipe, 0, 1.0, 0.0, 0.0, 13);
        voice.note_off();

        let pre = voice.resonator.modes[0].spec.decay_seconds;
        voice.update_live_controls(1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.1, 0.3, 0.5, 48_000);
        let post = voice.resonator.modes[0].spec.decay_seconds;

        assert_eq!(pre, post, "tail voices should not receive live automation");
    }

    #[test]
    fn taut_cable_dynamic_hook_changes_output() {
        // With the tension-drop hook wired into the per-sample loop, a large
        // tension drop must measurably change the cable's output versus none.
        let mut stiff_voice = Voice::new();
        let mut boing_voice = Voice::new();

        let mut stiff = VoiceControls::default();
        stiff.character.cable_tension_drop = 0.0;
        let mut boing = VoiceControls::default();
        boing.character.cable_tension_drop = 1.0;

        stiff_voice.note_on_with_controls(
            48,
            127.0,
            ModalProfileId::TautCable,
            0,
            1.0,
            0.0,
            0.0,
            4,
            stiff,
        );
        boing_voice.note_on_with_controls(
            48,
            127.0,
            ModalProfileId::TautCable,
            0,
            1.0,
            0.0,
            0.0,
            4,
            boing,
        );

        let sample_rate = 48_000u32;
        let mut stiff_energy = 0.0f32;
        let mut boing_energy = 0.0f32;
        for _ in 0..4096 {
            let s = stiff_voice.process_sample(sample_rate);
            let b = boing_voice.process_sample(sample_rate);
            assert!(s.is_finite());
            assert!(b.is_finite());
            stiff_energy += s.abs();
            boing_energy += b.abs();
        }

        assert!(
            (stiff_energy - boing_energy).abs() > 0.01,
            "tension-drop dynamic hook should change output: stiff={stiff_energy}, boing={boing_energy}"
        );
    }

    #[test]
    fn pitch_bend_semitones_factor_round_trip() {
        // ±12 semitones → exactly an octave; 0 → unity.
        let neutral = super::pitch_bend_semitones_to_factor(0.0);
        let octave_up = super::pitch_bend_semitones_to_factor(12.0);
        let octave_down = super::pitch_bend_semitones_to_factor(-12.0);
        assert!((neutral - 1.0).abs() < 1e-6);
        assert!((octave_up - 2.0).abs() < 1e-5);
        assert!((octave_down - 0.5).abs() < 1e-5);
    }

    #[test]
    fn pitch_bend_retunes_held_resonator_modes() {
        // Bending up an octave must roughly double the resonator's first-mode
        // frequency without re-allocating the modal bank.
        let mut voice = Voice::new();
        voice.note_on(60, 100.0, ModalProfileId::Pipe, 0, 1.0, 0.0, 0.0, 2);
        let neutral = voice.resonator.modes[0].spec.frequency_hz;

        voice.set_pitch_bend_semitones(12.0);
        let bent = voice.resonator.modes[0].spec.frequency_hz;
        assert!(
            (bent - neutral * 2.0).abs() < neutral * 0.01,
            "octave bend should double mode frequency: neutral={neutral}, bent={bent}"
        );

        // Returning to neutral should restore the original frequency.
        voice.set_pitch_bend_semitones(0.0);
        let restored = voice.resonator.modes[0].spec.frequency_hz;
        assert!(
            (restored - neutral).abs() < neutral * 0.001,
            "bend back to 0 should restore the original frequency"
        );
    }

    #[test]
    fn channel_pressure_increases_voice_output() {
        // Aftertouch should raise the rendered amplitude. We compare a quiet
        // voice against the same voice with full channel pressure.
        let mut quiet = Voice::new();
        let mut pressed = Voice::new();
        quiet.note_on(60, 100.0, ModalProfileId::Pipe, 0, 1.0, 0.0, 0.0, 2);
        pressed.note_on(60, 100.0, ModalProfileId::Pipe, 0, 1.0, 0.0, 0.0, 2);
        pressed.set_channel_pressure(1.0);

        let sample_rate = 48_000u32;
        let quiet_energy: f32 = (0..2048)
            .map(|_| quiet.process_sample(sample_rate).abs())
            .sum();
        let pressed_energy: f32 = (0..2048)
            .map(|_| pressed.process_sample(sample_rate).abs())
            .sum();
        assert!(
            pressed_energy > quiet_energy * 1.1,
            "channel pressure should audibly boost output: quiet={quiet_energy}, pressed={pressed_energy}"
        );
    }

    #[test]
    fn mod_wheel_boosts_output_independently_of_pressure() {
        // Mod wheel uses a separate axis from pressure so hosts that send only
        // CC1 still get an audible response.
        let mut neutral = Voice::new();
        let mut wheeled = Voice::new();
        neutral.note_on(60, 100.0, ModalProfileId::Pipe, 0, 1.0, 0.0, 0.0, 2);
        wheeled.note_on(60, 100.0, ModalProfileId::Pipe, 0, 1.0, 0.0, 0.0, 2);
        wheeled.set_mod_wheel(1.0);

        let sample_rate = 48_000u32;
        let neutral_energy: f32 = (0..2048)
            .map(|_| neutral.process_sample(sample_rate).abs())
            .sum();
        let wheeled_energy: f32 = (0..2048)
            .map(|_| wheeled.process_sample(sample_rate).abs())
            .sum();
        assert!(
            wheeled_energy > neutral_energy * 1.05,
            "mod wheel should audibly boost output: neutral={neutral_energy}, wheeled={wheeled_energy}"
        );
    }

    #[test]
    fn poly_pressure_overrides_channel_pressure_when_higher() {
        // Per-note pressure must reach the expression scaler even if channel
        // pressure is lower (MPE / poly aftertouch path).
        let mut voice = Voice::new();
        voice.note_on(60, 100.0, ModalProfileId::Pipe, 0, 1.0, 0.0, 0.0, 2);

        voice.set_channel_pressure(0.0);
        voice.set_poly_pressure(1.0);
        let with_poly = voice.expression_gain();
        voice.set_poly_pressure(0.0);
        let baseline = voice.expression_gain();

        assert!(
            with_poly > baseline + 0.1,
            "poly pressure should raise expression gain: baseline={baseline}, with_poly={with_poly}"
        );
    }

    /// Measurement for `fix-resonator-sample-rate-gain` (task 2.1): a struck
    /// and a bowed C4 on Tank, Pipe and Plate through the full voice at 44.1,
    /// 48 and 96 kHz. Reports the raw resonator peak (before the voice's
    /// clamp) and the voice output RMS, each relative to 48 kHz.
    #[test]
    #[ignore]
    fn sample_rate_voice_level_measurements() {
        use crate::dsp::{ModalProfileId, ResonatorCore};
        println!("| note | rate | raw peak (dB vs 48k) | output RMS (dB vs 48k) |");
        println!("|---|---|---|---|");
        for (exciter, exciter_name) in [(2, "HandStrike"), (1, "Bow")] {
            for profile in [
                ModalProfileId::Tank,
                ModalProfileId::Pipe,
                ModalProfileId::Plate,
            ] {
                let measure = |sample_rate: u32| {
                    let mut voice = Voice::new();
                    voice.note_on_with_controls(
                        60,
                        100.0,
                        profile,
                        0,
                        1.0,
                        0.0,
                        0.0,
                        exciter,
                        VoiceControls::default(),
                    );
                    let (mut raw_peak, mut sum_sq) = (0.0_f32, 0.0_f64);
                    let n = sample_rate as usize * 2;
                    for i in 0..n {
                        if i == n / 2 {
                            voice.note_off();
                        }
                        let excitation = voice.process_exciter();
                        let raw = voice.resonator.process_sample(excitation, sample_rate);
                        raw_peak = raw_peak.max(raw.abs());
                        let out = raw.clamp(-1.0, 1.0);
                        sum_sq += (out * out) as f64;
                    }
                    (raw_peak, (sum_sq / n as f64).sqrt() as f32)
                };
                let (ref_peak, ref_rms) = measure(48_000);
                for sample_rate in [44_100, 96_000] {
                    let (peak, rms) = measure(sample_rate);
                    println!(
                        "| {exciter_name} {profile:?} | {sample_rate} | {:+.1} | {:+.1} |",
                        20.0 * (peak / ref_peak).log10(),
                        20.0 * (rms / ref_rms).log10()
                    );
                }
            }
        }
    }

    // --- Sample-rate independence (fix-sample-rate-time-constants) ---

    /// Render Pipe C4 at velocity 100 with `exciter`: `held` seconds held,
    /// then `released` seconds after note-off. Returns the voice output.
    fn render_pipe_note(exciter: i32, sample_rate: u32, held: f32, released: f32) -> Vec<f32> {
        render_pipe_note_with(
            exciter,
            sample_rate,
            held,
            released,
            VoiceControls::default(),
        )
    }

    /// `controls` with the Gesture Modifiers at their neutral values.
    fn neutral_gestures() -> VoiceControls {
        VoiceControls {
            env_amount: 1.0,
            velocity_to_peak: 1.0,
            global_time_scale: 1.0,
            velocity_to_level: 0.0,
            velocity_to_time: 0.0,
            curve_tension: 0.0,
            ..VoiceControls::default()
        }
    }

    fn render_pipe_note_with(
        exciter: i32,
        sample_rate: u32,
        held: f32,
        released: f32,
        controls: VoiceControls,
    ) -> Vec<f32> {
        let mut voice = Voice::new();
        voice.note_on_with_controls(
            60,
            100.0,
            crate::dsp::ModalProfileId::Pipe,
            0,
            1.0,
            0.0,
            0.0,
            exciter,
            controls,
        );
        let held_n = (held * sample_rate as f32) as usize;
        let total = held_n + (released * sample_rate as f32) as usize;
        (0..total)
            .map(|i| {
                if i == held_n {
                    voice.note_off();
                }
                voice.process_sample(sample_rate)
            })
            .collect()
    }

    fn rms(xs: &[f32]) -> f32 {
        (xs.iter().map(|&x| (x * x) as f64).sum::<f64>() / xs.len().max(1) as f64).sqrt() as f32
    }

    /// Pipe C4 level at 44.1, 96 and 192 kHz against 48 kHz, as mean power
    /// over 128 note seeds at velocity 100 (192 kHz is informational). Noise-driven exciters vary by several
    /// dB from seed to seed, so this is their expected level across rates.
    #[test]
    #[ignore]
    fn print_seed_averaged_rate_levels() {
        let rows: Vec<String> = std::thread::scope(|scope| {
            let handles: Vec<_> = (1..=16)
                .map(|exciter| {
                    scope.spawn(move || {
                        let mean_power = |sample_rate: u32| {
                            let mut total = 0.0f64;
                            for start in 0..128u64 {
                                let mut voice = Voice::new();
                                voice.note_on(
                                    60,
                                    100.0,
                                    crate::dsp::ModalProfileId::Pipe,
                                    start * 7919,
                                    1.0,
                                    0.0,
                                    0.0,
                                    exciter,
                                );
                                let n = sample_rate as usize;
                                let out: Vec<f32> = (0..2 * n)
                                    .map(|i| {
                                        if i == n {
                                            voice.note_off();
                                        }
                                        voice.process_sample(sample_rate)
                                    })
                                    .collect();
                                total += (rms(&out) as f64).powi(2);
                            }
                            total / 128.0
                        };
                        let reference = mean_power(48_000);
                        let db = |sample_rate| 10.0 * (mean_power(sample_rate) / reference).log10();
                        format!(
                            "exciter {exciter:2}: 44.1 kHz {:+.2} dB, 96 kHz {:+.2} dB, 192 kHz {:+.2} dB",
                            db(44_100),
                            db(96_000),
                            db(192_000)
                        )
                    })
                })
                .collect();
            handles.into_iter().map(|h| h.join().unwrap()).collect()
        });
        println!("{}", rows.join("\n"));
    }

    /// Mean power of Pipe C4 with `exciter` at `sample_rate`, over
    /// velocities 40/70/100/127 and 32 note seeds each: one second held,
    /// one released. (8 seeds left HeavyGrinding's mean scattered by up to
    /// 2.7 dB; 64 put every velocity within 1.1 dB.)
    fn expected_pipe_power(exciter: i32, sample_rate: u32) -> f64 {
        let mut total = 0.0f64;
        for velocity in [40.0f32, 70.0, 100.0, 127.0] {
            for seed in 0..32u64 {
                let mut voice = Voice::new();
                voice.note_on(
                    60,
                    velocity,
                    crate::dsp::ModalProfileId::Pipe,
                    seed * 7919,
                    1.0,
                    0.0,
                    0.0,
                    exciter,
                );
                let held = sample_rate as usize;
                let out: Vec<f32> = (0..2 * held)
                    .map(|i| {
                        if i == held {
                            voice.note_off();
                        }
                        voice.process_sample(sample_rate)
                    })
                    .collect();
                total += (rms(&out) as f64).powi(2);
            }
        }
        total / 128.0
    }

    /// A Pipe C4 at Release Snap `snap`, held 0.5 s and released for 1 s.
    fn render_with_snap(exciter: i32, snap: f32) -> (Voice, Vec<u32>) {
        let controls = VoiceControls {
            release_snap: snap,
            ..VoiceControls::default()
        };
        let mut voice = Voice::new();
        voice.note_on_with_controls(
            60,
            100.0,
            ModalProfileId::Pipe,
            0,
            1.0,
            0.0,
            0.0,
            exciter,
            controls,
        );
        let out = (0..72_000)
            .map(|i| {
                if i == 24_000 {
                    voice.note_off();
                }
                voice.process_sample(48_000).to_bits()
            })
            .collect();
        (voice, out)
    }

    /// Release Snap acts on the friction exciters alone, and at 1 its code
    /// never runs (`add-release-snap`).
    #[test]
    fn release_snap_acts_on_friction_notes_below_one() {
        for exciter in 1..=16 {
            let friction = crate::params::ExciterType::from_int(exciter).family()
                == crate::params::ExciterFamily::Friction;
            let (voice, at_one) = render_with_snap(exciter, 1.0);
            assert_eq!((voice.snap.slow, voice.snap.length), (0.0, 0), "{exciter}");
            let (_, at_zero) = render_with_snap(exciter, 0.0);
            assert_eq!(at_one != at_zero, friction, "exciter {exciter}");
            assert_eq!(
                at_one[..24_000],
                at_zero[..24_000],
                "exciter {exciter} held"
            );
        }
    }

    /// `bow-stick-slip` was declined: the shipped bow slides on held notes.
    #[test]
    fn the_default_bow_always_slides() {
        for profile in [
            ModalProfileId::TautCable,
            ModalProfileId::Pipe,
            ModalProfileId::IBeam,
            ModalProfileId::Plate,
        ] {
            for note in [36, 48, 60] {
                let mut voice = Voice::new();
                voice.note_on_with_controls(
                    note,
                    100.0,
                    profile,
                    0,
                    1.0,
                    0.0,
                    0.0,
                    crate::voice::ExciterType::Bow.to_int(),
                    VoiceControls::default(),
                );
                let peak = (0..96_000)
                    .map(|_| voice.process_sample(48_000).abs())
                    .fold(0.0, f32::max);
                assert!(peak > 1e-3, "{profile:?} {note}: silent");
                assert_eq!(
                    voice.bow_exciter.stuck_samples, 0,
                    "{profile:?} {note}: the bow stuck"
                );
            }
        }
    }

    #[test]
    fn every_exciter_has_the_same_level_at_any_sample_rate() {
        // The expected level, averaged over seeds and velocities: a single
        // note can't resolve 1.5 dB for a noise-driven exciter (its level
        // varies by several dB from the seed alone), and Bow's stick-slip
        // locks into a different regime at velocity 100 on 44.1 kHz only
        // (`resolve-exciter-tradeoffs` findings).
        let failures: Vec<String> = std::thread::scope(|scope| {
            let handles: Vec<_> = (1..=16)
                .map(|exciter| {
                    scope.spawn(move || {
                        let reference = expected_pipe_power(exciter, 48_000);
                        [44_100, 96_000]
                            .into_iter()
                            .filter_map(|sample_rate| {
                                let power = expected_pipe_power(exciter, sample_rate);
                                let diff = 10.0 * (power / reference).log10();
                                (diff.abs() > 1.5 || !diff.is_finite()).then(|| {
                                    format!("exciter {exciter} @ {sample_rate}: {diff:+.2} dB")
                                })
                            })
                            .collect::<Vec<_>>()
                    })
                })
                .collect();
            handles
                .into_iter()
                .flat_map(|h| h.join().unwrap())
                .collect()
        });
        assert!(
            failures.is_empty(),
            "level differs from 48 kHz:\n{}",
            failures.join("\n")
        );
    }

    #[test]
    fn struck_attack_timing_does_not_depend_on_sample_rate() {
        // The attack's peak, within the first 20 ms: Drumstick's re-strikes
        // (from 22 ms at the default Restitution Bounciness) can ring the
        // pipe as loud as the first contact did, and which one wins is a
        // near-tie that moves with the sample rate (`fix-inert-controls`).
        // At the default Gesture Modifiers the first contact's own maxima
        // tie too (Drumstick's around 6 and 11 ms differ by 0.3 %), so this
        // runs at their neutral values, where the envelope is the one the
        // test was written for; `hit_attack_has_the_same_area_at_every_rate`
        // covers the modifiers across rates (`scope-gesture-modifiers`).
        let time_to_peak = |exciter: i32, sample_rate: u32| {
            let out = render_pipe_note_with(exciter, sample_rate, 0.5, 0.0, neutral_gestures());
            let attack = sample_rate as usize / 50;
            let peak = out[..attack]
                .iter()
                .enumerate()
                .max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
                .map(|(i, _)| i)
                .unwrap();
            peak as f32 / sample_rate as f32
        };
        for exciter in [2, 3, 4, 5] {
            let reference = time_to_peak(exciter, 48_000);
            for sample_rate in [44_100, 96_000] {
                let t = time_to_peak(exciter, sample_rate);
                assert!(
                    (t / reference - 1.0).abs() <= 0.1,
                    "exciter {exciter} @ {sample_rate}: peak at {:.2} ms vs {:.2} ms",
                    t * 1e3,
                    reference * 1e3
                );
            }
        }
    }

    #[test]
    fn struck_tail_ends_at_the_same_time_at_any_sample_rate() {
        let seconds_to_idle = |sample_rate: u32| {
            let mut voice = Voice::new();
            voice.note_on_with_controls(
                60,
                100.0,
                crate::dsp::ModalProfileId::Pipe,
                0,
                1.0,
                0.0,
                0.0,
                2,
                VoiceControls::default(),
            );
            let held = sample_rate as usize / 10;
            for _ in 0..held {
                voice.process_sample(sample_rate);
            }
            voice.note_off();
            let mut n = 0usize;
            while voice.is_rendering() && n < sample_rate as usize * 60 {
                voice.process_sample(sample_rate);
                n += 1;
            }
            n as f32 / sample_rate as f32
        };
        let reference = seconds_to_idle(48_000);
        for sample_rate in [44_100, 96_000] {
            let t = seconds_to_idle(sample_rate);
            assert!(
                (t / reference - 1.0).abs() <= 0.1,
                "tail @ {sample_rate}: {t:.2} s vs {reference:.2} s at 48 kHz"
            );
        }
    }

    /// Prints a 48 kHz render hash per exciter, run before and after
    /// `fix-sample-rate-time-constants` to show 48 kHz output is unchanged.
    /// Not asserted: libm differs between CI targets, so the hashes are
    /// platform-specific.
    #[test]
    #[ignore]
    fn print_48k_exciter_render_hashes() {
        for exciter in 1..=16 {
            let mut hash = 0xcbf2_9ce4_8422_2325_u64;
            for x in render_pipe_note(exciter, 48_000, 1.0, 1.0) {
                for byte in x.to_bits().to_le_bytes() {
                    hash ^= byte as u64;
                    hash = hash.wrapping_mul(0x0100_0000_01b3);
                }
            }
            println!("HASH exciter {exciter:2}: {hash:#018x}");
        }
    }

    // --- Overdrive (normalize-object-loudness) ---

    const ALL_PROFILES: [ModalProfileId; 9] = [
        ModalProfileId::Pipe,
        ModalProfileId::Plate,
        ModalProfileId::Tank,
        ModalProfileId::Chain,
        ModalProfileId::IBeam,
        ModalProfileId::TautCable,
        ModalProfileId::CoilSpring,
        ModalProfileId::SheetMetal,
        ModalProfileId::IndustrialCog,
    ];

    /// The largest value fed to the voice clamp for one note at velocity 127
    /// with default controls: one second held, one second released, 48 kHz.
    fn pre_clamp_peak(profile: ModalProfileId, exciter: i32, note: u8) -> f32 {
        sweep_note(profile, exciter, note).0
    }

    /// `pre_clamp_peak`, and the lowest gain the drive governor applied.
    fn sweep_note(profile: ModalProfileId, exciter: i32, note: u8) -> (f32, f32) {
        let mut voice = Voice::new();
        voice.note_on_with_controls(
            note,
            127.0,
            profile,
            0,
            1.0,
            0.0,
            0.0,
            exciter,
            VoiceControls::default(),
        );
        let mut lowest_gain = 1.0f32;
        for i in 0..96_000 {
            if i == 48_000 {
                voice.note_off();
            }
            voice.process_sample(48_000);
            lowest_gain = lowest_gain.min(voice.governor_gain);
        }
        (voice.pre_clamp_peak, lowest_gain)
    }

    /// Pre-clamp peak of every exciter (index 1–16) on every object at
    /// C2/C4/C6, velocity 127, default controls, in `ALL_PROFILES` × note
    /// order. Computed once (one thread per exciter) and shared by the
    /// level and overdrive tests.
    fn sweep_table() -> &'static Vec<Vec<f32>> {
        static TABLE: std::sync::OnceLock<Vec<Vec<f32>>> = std::sync::OnceLock::new();
        TABLE.get_or_init(|| {
            std::thread::scope(|scope| {
                let handles: Vec<_> = (0..=16)
                    .map(|exciter| {
                        scope.spawn(move || {
                            if exciter == 0 {
                                return Vec::new();
                            }
                            ALL_PROFILES
                                .iter()
                                .flat_map(|&profile| {
                                    [36, 60, 84].map(|note| pre_clamp_peak(profile, exciter, note))
                                })
                                .collect()
                        })
                    })
                    .collect();
                handles.into_iter().map(|h| h.join().unwrap()).collect()
            })
        })
    }

    fn sweep_note_name(index: usize) -> String {
        format!("{:?} {}", ALL_PROFILES[index / 3], [36, 60, 84][index % 3])
    }

    #[test]
    fn default_notes_do_not_overdrive_the_voice() {
        let mut failures = Vec::new();
        for exciter in 1..=16 {
            for (index, &peak) in sweep_table()[exciter].iter().enumerate() {
                if peak > 1.0 || !peak.is_finite() {
                    failures.push(format!(
                        "exciter {exciter} {}: {peak:.2}",
                        sweep_note_name(index)
                    ));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "pre-clamp peak over 1.0:\n{}",
            failures.join("\n")
        );
    }

    fn median(values: &[f32]) -> f32 {
        let mut sorted = values.to_vec();
        sorted.sort_by(f32::total_cmp);
        sorted[sorted.len() / 2]
    }

    #[test]
    fn exciters_play_at_a_common_level() {
        let medians: Vec<f32> = (1..=16).map(|e| median(&sweep_table()[e])).collect();
        let common = median(&medians);
        let failures: Vec<String> = medians
            .iter()
            .enumerate()
            .filter_map(|(i, &m)| {
                let diff = 20.0 * (m / common).log10();
                (diff.abs() > 6.0 || !diff.is_finite())
                    .then(|| format!("exciter {}: median {m:.4} ({diff:+.1} dB)", i + 1))
            })
            .collect();
        assert!(
            failures.is_empty(),
            "exciter medians more than 6 dB from the common {common:.4}:\n{}",
            failures.join("\n")
        );
    }

    /// (pre-clamp peak, output RMS) of one note at `drive` times the default
    /// drive: velocity 127, 1 s held + 1 s released, 48 kHz.
    fn note_at_drive(profile: ModalProfileId, exciter: i32, note: u8, drive: f32) -> (f32, f32) {
        let mut voice = Voice::new();
        voice.note_on_with_controls(
            note,
            127.0,
            profile,
            0,
            1.0,
            0.0,
            0.0,
            exciter,
            VoiceControls::default(),
        );
        voice.drive_scale = drive;
        let mut sum = 0.0f64;
        for i in 0..96_000 {
            if i == 48_000 {
                voice.note_off();
            }
            let y = voice.process_sample(48_000);
            sum += (y * y) as f64;
        }
        (voice.pre_clamp_peak, (sum / 96_000.0).sqrt() as f32)
    }

    /// Output RMS (dB) of a held Pneumatic Jet note: 1 s at 48 kHz.
    fn jet_note_db(
        profile: ModalProfileId,
        velocity: f32,
        air_pressure: f32,
        turbulence_chaos: f32,
    ) -> f32 {
        let mut voice = Voice::new();
        let controls = VoiceControls {
            air_pressure,
            turbulence_chaos,
            ..VoiceControls::default()
        };
        voice.note_on_with_controls(60, velocity, profile, 0, 1.0, 0.0, 0.0, 13, controls);
        let mut sum = 0.0f64;
        for _ in 0..48_000 {
            let y = voice.process_sample(48_000);
            sum += (y * y) as f64;
        }
        10.0 * (sum / 48_000.0).max(1e-24).log10() as f32
    }

    /// Prints a hash and the RMS of each object's default Pneumatic Jet note
    /// at velocities 100 and 127 (`fix-pneumatic-jet-saturation`, to compare
    /// before and after).
    #[test]
    #[ignore]
    fn print_jet_default_notes() {
        for profile in ALL_PROFILES {
            for velocity in [100.0, 127.0] {
                let mut voice = Voice::new();
                voice.note_on_with_controls(
                    60,
                    velocity,
                    profile,
                    0,
                    1.0,
                    0.0,
                    0.0,
                    13,
                    VoiceControls::default(),
                );
                let (mut hash, mut sum) = (0xcbf2_9ce4_8422_2325_u64, 0.0f64);
                for _ in 0..48_000 {
                    let y = voice.process_sample(48_000);
                    hash = (hash ^ y.to_bits() as u64).wrapping_mul(0x0100_0000_01b3);
                    sum += (y * y) as f64;
                }
                let db = 10.0 * (sum / 48_000.0).max(1e-24).log10();
                println!("JET {profile:?} v{velocity}: {hash:016x} {db:.2} dB");
            }
        }
    }

    /// `fix-pneumatic-jet-saturation`: playing harder never silences the
    /// jet. Its saturation `v² − chaos·v³` turned over at `2/(3·chaos)` and
    /// was cut to zero past `1/chaos`, so high Air Pressure or velocity went
    /// silent. "Never silences": not below −120 dB and no more than 6 dB
    /// under the velocity-64 note (as built, the worst is Pipe at −3.3 dB,
    /// from the voice's dynamics, not the jet).
    #[test]
    fn harder_playing_never_silences_the_jet() {
        let mut failures = Vec::new();
        for profile in ALL_PROFILES {
            for air in [0.1, 1.1, 2.1] {
                for chaos in [0.0, 0.6, 2.0] {
                    let soft = jet_note_db(profile, 64.0, air, chaos);
                    let hard = jet_note_db(profile, 127.0, air, chaos);
                    if hard < -120.0 || hard < soft - 6.0 {
                        failures.push(format!(
                            "{profile:?} air {air} chaos {chaos}: v64 {soft:.1} dB, v127 {hard:.1} dB"
                        ));
                    }
                }
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }

    #[test]
    fn excess_drive_is_reduced_not_clipped() {
        let mut failures = Vec::new();
        for exciter in 1..=16 {
            let (loudest, _) = sweep_table()[exciter]
                .iter()
                .enumerate()
                .max_by(|a, b| a.1.total_cmp(b.1))
                .unwrap();
            let (profile, note) = (ALL_PROFILES[loudest / 3], [36u8, 60, 84][loudest % 3]);
            // Judged on the peak: a governor acting above a threshold can
            // only pull a driven note down to about that threshold, so a
            // note quieter than it at default drive ends up louder on
            // average while its peak stays bounded (`resolve-exciter-tradeoffs`).
            // The bound is 5 dB (was 3): since the Gesture Modifiers shape the
            // hit envelopes, a default hit sits further under the threshold
            // (Hand Strike on Chain +3.2 dB, Wire Brush on Coil Spring +4.9 dB;
            // maintainer, `scope-gesture-modifiers`).
            let (default_peak, _) = note_at_drive(profile, exciter as i32, note, 1.0);
            let (peak, _) = note_at_drive(profile, exciter as i32, note, 4.0);
            let diff = 20.0 * (peak / default_peak).log10();
            if peak > 1.0 || !peak.is_finite() || diff.abs() > 5.0 || !diff.is_finite() {
                failures.push(format!(
                    "exciter {exciter} {}: peak {peak:.2}, {diff:+.1} dB vs default drive",
                    sweep_note_name(loudest)
                ));
            }
        }
        assert!(
            failures.is_empty(),
            "12 dB of extra drive:\n{}",
            failures.join("\n")
        );
    }

    #[test]
    fn contact_is_stable_without_the_governor() {
        use crate::dsp::ResonatorCore;
        let failures: Vec<String> = std::thread::scope(|scope| {
            let handles: Vec<_> = (1..=16)
                .map(|exciter| {
                    scope.spawn(move || {
                        let mut failures = Vec::new();
                        for profile in ALL_PROFILES {
                            for note in [36u8, 60, 84] {
                                let mut voice = Voice::new();
                                voice.note_on_with_controls(
                                    note,
                                    127.0,
                                    profile,
                                    0,
                                    1.0,
                                    0.0,
                                    0.0,
                                    exciter,
                                    VoiceControls::default(),
                                );
                                voice.drive_scale = 4.0;
                                voice.governor_enabled = false;
                                voice.set_rate(48_000.0);
                                let mut peak = 0.0f32;
                                for i in 0..96_000 {
                                    if i == 48_000 {
                                        voice.note_off();
                                    }
                                    let excitation = voice.process_exciter();
                                    let y = voice.resonator.process_sample(excitation, 48_000);
                                    peak = if y.is_finite() {
                                        peak.max(y.abs())
                                    } else {
                                        f32::INFINITY
                                    };
                                }
                                if peak.is_nan() || peak >= 100.0 {
                                    failures.push(format!(
                                        "exciter {exciter} {profile:?} note {note}: {peak:.3e}"
                                    ));
                                }
                            }
                        }
                        failures
                    })
                })
                .collect();
            handles
                .into_iter()
                .flat_map(|h| h.join().unwrap())
                .collect()
        });
        assert!(
            failures.is_empty(),
            "diverged at 12 dB extra drive, governor off:\n{}",
            failures.join("\n")
        );
    }

    /// Median and worst pre-clamp peak per exciter over every object at
    /// C2/C4/C6 (velocity 127, default controls), how many of those notes
    /// engage the drive governor and by how much, and the drive level that
    /// would put the median at `DRIVE_LEVEL_TARGET`. Used to set
    /// `EXCITER_DRIVE_LEVEL` (`resolve-exciter-tradeoffs`).
    #[test]
    #[ignore]
    fn print_exciter_overdrive() {
        const DRIVE_LEVEL_TARGET: f32 = 0.35;
        let rows: Vec<String> = std::thread::scope(|scope| {
            let handles: Vec<_> = (1..=16)
                .map(|exciter| {
                    scope.spawn(move || {
                        let mut notes: Vec<(f32, f32, String)> = Vec::new();
                        for profile in ALL_PROFILES {
                            for note in [36u8, 60, 84] {
                                let (peak, gain) = sweep_note(profile, exciter, note);
                                notes.push((peak, gain, format!("{profile:?} {note}")));
                            }
                        }
                        notes.sort_by(|a, b| a.0.total_cmp(&b.0));
                        let median = notes[notes.len() / 2].0;
                        let (worst, _, at) = notes.last().unwrap();
                        let engaged: Vec<f32> = notes
                            .iter()
                            .filter(|n| n.1 < 0.999)
                            .map(|n| 20.0 * n.1.log10())
                            .collect();
                        let deepest = engaged.iter().copied().fold(0.0f32, f32::min);
                        format!(
                            "OVERDRIVE exciter {exciter:2}: median {median:8.4}, worst {worst:8.3} ({at}), \
                             governor on {} notes (deepest {deepest:+.1} dB), level {:.4e}",
                            engaged.len(),
                            super::EXCITER_DRIVE_LEVEL[exciter as usize] * DRIVE_LEVEL_TARGET / median
                        )
                    })
                })
                .collect();
            handles.into_iter().map(|h| h.join().unwrap()).collect()
        });
        println!("{}", rows.join("\n"));
    }

    // --- Mallet and grinder contact (stabilize-mallet-and-grinding-contact) ---

    /// Pre-clamp peaks of `exciter` over every object at C2/C4/C6
    /// (velocity 127, default controls), sorted.
    fn sweep_peaks(exciter: i32) -> Vec<f32> {
        let mut peaks = sweep_table()[exciter as usize].clone();
        peaks.sort_by(f32::total_cmp);
        peaks
    }

    #[test]
    fn mallet_and_grinder_play_at_a_struck_exciter_level() {
        let median = |peaks: &[f32]| peaks[peaks.len() / 2];
        let target = 0.5 * (median(&sweep_peaks(5)) + median(&sweep_peaks(6)));
        for exciter in [4, 10] {
            let peaks = sweep_peaks(exciter);
            let diff = 20.0 * (median(&peaks) / target).log10();
            let worst = *peaks.last().unwrap();
            assert!(
                worst <= 0.9,
                "exciter {exciter}: worst pre-clamp peak {worst:.3}"
            );
            // HeavyGrinding's steady, low-frequency force moves IndustrialCog
            // C2's low modes ~40x more than its median note, so a single
            // trim can't lift its median without overdriving that note. Its
            // level is left to the per-voice drive governor
            // (`resolve-exciter-tradeoffs`); only HardMallet is held to the
            // struck target here.
            if exciter == 10 {
                continue;
            }
            assert!(
                diff.abs() <= 6.0,
                "exciter {exciter}: median {:.4} is {diff:+.1} dB from the struck target {target:.4}",
                median(&peaks)
            );
        }
    }

    /// Largest |resonator output| for one note driven `drive` times harder
    /// than default (velocity 127, 1 s held + 1 s released, 48 kHz).
    fn resonator_peak_at_drive(profile: ModalProfileId, exciter: i32, note: u8, drive: f32) -> f32 {
        use crate::dsp::ResonatorCore;
        let mut voice = Voice::new();
        voice.note_on_with_controls(
            note,
            127.0,
            profile,
            0,
            1.0,
            0.0,
            0.0,
            exciter,
            VoiceControls::default(),
        );
        voice.drive_scale = drive;
        voice.set_rate(48_000.0);
        let mut peak = 0.0f32;
        for i in 0..96_000 {
            if i == 48_000 {
                voice.note_off();
            }
            let excitation = voice.process_exciter();
            let y = voice.resonator.process_sample(excitation, 48_000);
            if !y.is_finite() {
                return f32::INFINITY;
            }
            peak = peak.max(y.abs());
        }
        peak
    }

    #[test]
    fn mallet_and_grinder_contact_is_stable_far_above_default_drive() {
        let mut failures = Vec::new();
        for exciter in [4, 10] {
            for profile in ALL_PROFILES {
                for note in [36, 60, 84] {
                    let peak = resonator_peak_at_drive(profile, exciter, note, 16.0);
                    if peak.is_nan() || peak >= 100.0 {
                        failures.push(format!(
                            "exciter {exciter} {profile:?} note {note}: {peak:.3e}"
                        ));
                    }
                }
            }
        }
        assert!(
            failures.is_empty(),
            "diverged at 16x drive:\n{}",
            failures.join("\n")
        );
    }

    #[test]
    fn strikes_come_to_rest() {
        use crate::dsp::ResonatorCore;
        for exciter in [4, 5] {
            let mut voice = Voice::new();
            voice.note_on_with_controls(
                60,
                100.0,
                ModalProfileId::Pipe,
                0,
                1.0,
                0.0,
                0.0,
                exciter,
                VoiceControls::default(),
            );
            voice.set_rate(48_000.0);
            let mut last_force_at = 0;
            for i in 0..96_000 {
                let excitation = voice.process_exciter();
                voice.resonator.process_sample(excitation, 48_000);
                if excitation != 0.0 {
                    last_force_at = i;
                }
            }
            assert!(
                last_force_at < 24_000,
                "exciter {exciter} still applies force at {:.3} s",
                last_force_at as f32 / 48_000.0
            );
        }
    }

    // --- Global exciter controls (h06-wire-global-exciter-controls) ---

    fn with_globals(pressure: f32, speed: f32, roughness: f32) -> VoiceControls {
        VoiceControls {
            exciter_pressure: pressure,
            exciter_speed: speed,
            exciter_roughness: roughness,
            ..VoiceControls::default()
        }
    }

    /// A rendered note: its output, pre-clamp peak and the lowest gain the
    /// drive governor applied.
    struct GlobalsRender {
        output: Vec<f32>,
        peak: f32,
        lowest_governor_gain: f32,
    }

    /// Render `note` on `profile` with `exciter` at `velocity`: one second
    /// held, one released, 48 kHz. With `globals` off the voice ignores the
    /// global Pressure, Speed and Roughness, as it did before they were
    /// connected.
    fn render_globals(
        profile: ModalProfileId,
        exciter: i32,
        note: u8,
        velocity: f32,
        controls: VoiceControls,
        globals: bool,
    ) -> GlobalsRender {
        let mut voice = Voice::new();
        voice.global_controls_enabled = globals;
        voice.note_on_with_controls(note, velocity, profile, 0, 1.0, 0.0, 0.0, exciter, controls);
        let mut lowest_governor_gain = 1.0f32;
        let output = (0..96_000)
            .map(|i| {
                if i == 48_000 {
                    voice.note_off();
                }
                let y = voice.process_sample(48_000);
                lowest_governor_gain = lowest_governor_gain.min(voice.governor_gain);
                y
            })
            .collect();
        GlobalsRender {
            output,
            peak: voice.pre_clamp_peak,
            lowest_governor_gain,
        }
    }

    fn render_pipe_c4(exciter: i32, controls: VoiceControls) -> GlobalsRender {
        render_globals(ModalProfileId::Pipe, exciter, 60, 100.0, controls, true)
    }

    fn bits(xs: &[f32]) -> Vec<u32> {
        xs.iter().map(|x| x.to_bits()).collect()
    }

    #[test]
    fn default_global_controls_are_bit_identical() {
        for exciter in 1..=16 {
            let render = |globals| {
                render_globals(
                    ModalProfileId::Pipe,
                    exciter,
                    60,
                    100.0,
                    VoiceControls::default(),
                    globals,
                )
                .output
            };
            assert!(
                bits(&render(true)) == bits(&render(false)),
                "exciter {exciter}: the default controls change the output"
            );
        }
    }

    #[test]
    fn pressure_scales_the_exciter_force() {
        for exciter in [2, 1] {
            let renders: Vec<GlobalsRender> = [0.25, 0.5, 0.75]
                .iter()
                .map(|&p| render_pipe_c4(exciter, with_globals(p, 0.5, 0.3)))
                .collect();
            for pair in renders.windows(2) {
                let (lower, higher) = (&pair[0], &pair[1]);
                let rises = higher.peak > lower.peak * 1.1;
                let governed = higher.lowest_governor_gain < 1.0;
                assert!(
                    rises || governed,
                    "exciter {exciter}: peak {:.4} → {:.4} without the governor acting",
                    lower.peak,
                    higher.peak
                );
            }
        }
    }

    #[test]
    fn pressure_automation_reaches_a_held_note() {
        // A Bow note held at Pressure 0.5; at 0.5 s Pressure moves to 0.1 in
        // one voice and is re-sent unchanged in the other. 50 ms later the
        // first must be quieter.
        let render = |pressure_after: f32| {
            let mut voice = Voice::new();
            voice.note_on_with_controls(
                60,
                100.0,
                ModalProfileId::Pipe,
                0,
                1.0,
                0.0,
                0.0,
                1,
                VoiceControls::default(),
            );
            (0..48_000)
                .map(|i| {
                    if i == 24_000 {
                        voice.update_live_controls(
                            0.5,
                            0.5,
                            0.5,
                            1.0,
                            0.0,
                            0.0,
                            0.1,
                            0.3,
                            pressure_after,
                            48_000,
                        );
                    }
                    voice.process_sample(48_000)
                })
                .collect::<Vec<f32>>()
        };
        let unchanged = render(0.5);
        let lowered = render(0.1);
        // The 10 ms ending 50 ms after the change.
        let window = 24_000 + 1_920..24_000 + 2_400;
        let (before, after) = (rms(&unchanged[window.clone()]), rms(&lowered[window]));
        assert!(
            after < before * 0.9,
            "50 ms after Pressure 0.5 → 0.1: RMS {after:.4e}, unchanged {before:.4e}"
        );
    }

    #[test]
    fn speed_changes_a_friction_exciter() {
        let slow = render_pipe_c4(1, with_globals(0.5, 0.25, 0.3));
        let fast = render_pipe_c4(1, with_globals(0.5, 0.75, 0.3));
        assert!(
            bits(&slow.output) != bits(&fast.output),
            "Bow: Speed 0.25 and 0.75 render the same"
        );
    }

    #[test]
    fn roughness_changes_a_noisy_exciter() {
        let smooth = render_pipe_c4(10, with_globals(0.5, 0.5, 0.0));
        let rough = render_pipe_c4(10, with_globals(0.5, 0.5, 1.0));
        assert!(
            bits(&smooth.output) != bits(&rough.output),
            "HeavyGrinding: Roughness 0 and 1 render the same"
        );
    }

    #[test]
    fn scaled_exciter_controls_stay_in_range() {
        use super::{apply_global_exciter_controls, global_control_ranges as r};
        use nih_plug::prelude::Param;
        let params = crate::params::CorrosionParams::default();
        type Field = fn(&VoiceControls) -> f32;
        let fields: [(&str, Field, (f32, f32), &nih_plug::prelude::FloatParam); 15] = [
            (
                "bow_speed",
                |c| c.bow_speed,
                r::BOW_SPEED,
                &params.bow_speed,
            ),
            (
                "spread_duration",
                |c| c.spread_duration,
                r::SPREAD_DURATION,
                &params.spread_duration,
            ),
            (
                "drop_envelope_spread",
                |c| c.drop_envelope_spread,
                r::DROP_ENVELOPE_SPREAD,
                &params.drop_envelope_spread,
            ),
            (
                "scrape_speed",
                |c| c.scrape_speed,
                r::SCRAPE_SPEED,
                &params.scrape_speed,
            ),
            (
                "grind_speed",
                |c| c.grind_speed,
                r::GRIND_SPEED,
                &params.grind_speed,
            ),
            (
                "drag_speed",
                |c| c.drag_speed,
                r::DRAG_SPEED,
                &params.drag_speed,
            ),
            (
                "pull_speed",
                |c| c.pull_speed,
                r::PULL_SPEED,
                &params.pull_speed,
            ),
            (
                "flow_rate",
                |c| c.flow_rate,
                r::FLOW_RATE,
                &params.flow_rate,
            ),
            (
                "rosin_grip",
                |c| c.rosin_grip,
                r::ROSIN_GRIP,
                &params.rosin_grip,
            ),
            (
                "amplitude_randomization",
                |c| c.amplitude_randomization,
                r::AMPLITUDE_RANDOMIZATION,
                &params.amplitude_randomization,
            ),
            (
                "internal_rattle",
                |c| c.internal_rattle,
                r::INTERNAL_RATTLE,
                &params.internal_rattle,
            ),
            (
                "surface_grit",
                |c| c.surface_grit,
                r::SURFACE_GRIT,
                &params.surface_grit,
            ),
            (
                "slip_stochasticity",
                |c| c.slip_stochasticity,
                r::SLIP_STOCHASTICITY,
                &params.slip_stochasticity,
            ),
            (
                "turbulence_chaos",
                |c| c.turbulence_chaos,
                r::TURBULENCE_CHAOS,
                &params.turbulence_chaos,
            ),
            (
                "mass_variance",
                |c| c.mass_variance,
                r::MASS_VARIANCE,
                &params.mass_variance,
            ),
        ];
        for (name, _, range, param) in &fields {
            let host = (param.preview_plain(0.0), param.preview_plain(1.0));
            assert_eq!(
                *range, host,
                "{name}: range differs from its host parameter"
            );
        }
        // Each field at its minimum, default and maximum, under every corner
        // of Speed and Roughness.
        for (name, get, (min, max), _) in &fields {
            for start in [*min, get(&VoiceControls::default()), *max] {
                for speed in [0.0, 1.0] {
                    for roughness in [0.0, 1.0] {
                        let mut controls = with_globals(0.5, speed, roughness);
                        set_field(&mut controls, name, start);
                        let scaled = get(&apply_global_exciter_controls(controls));
                        assert!(
                            (*min..=*max).contains(&scaled),
                            "{name} from {start} at Speed {speed}, Roughness {roughness}: \
                             {scaled} outside {min}..={max}"
                        );
                    }
                }
            }
        }
    }

    fn set_field(controls: &mut VoiceControls, name: &str, value: f32) {
        let field = match name {
            "bow_speed" => &mut controls.bow_speed,
            "spread_duration" => &mut controls.spread_duration,
            "drop_envelope_spread" => &mut controls.drop_envelope_spread,
            "scrape_speed" => &mut controls.scrape_speed,
            "grind_speed" => &mut controls.grind_speed,
            "drag_speed" => &mut controls.drag_speed,
            "pull_speed" => &mut controls.pull_speed,
            "flow_rate" => &mut controls.flow_rate,
            "rosin_grip" => &mut controls.rosin_grip,
            "amplitude_randomization" => &mut controls.amplitude_randomization,
            "internal_rattle" => &mut controls.internal_rattle,
            "surface_grit" => &mut controls.surface_grit,
            "slip_stochasticity" => &mut controls.slip_stochasticity,
            "turbulence_chaos" => &mut controls.turbulence_chaos,
            "mass_variance" => &mut controls.mass_variance,
            _ => unreachable!("{name}"),
        };
        *field = value;
    }

    #[test]
    fn maximum_global_controls_do_not_overdrive_the_voice() {
        let failures: Vec<String> = std::thread::scope(|scope| {
            let handles: Vec<_> = (1..=16)
                .map(|exciter| {
                    scope.spawn(move || {
                        let mut failures = Vec::new();
                        for (index, &profile) in ALL_PROFILES.iter().enumerate() {
                            for (n, note) in [36u8, 60, 84].into_iter().enumerate() {
                                let peak = render_globals(
                                    profile,
                                    exciter,
                                    note,
                                    127.0,
                                    with_globals(1.0, 1.0, 1.0),
                                    true,
                                )
                                .peak;
                                if peak > 1.0 || !peak.is_finite() {
                                    failures.push(format!(
                                        "exciter {exciter} {}: {peak:.3}",
                                        sweep_note_name(index * 3 + n)
                                    ));
                                }
                            }
                        }
                        failures
                    })
                })
                .collect();
            handles
                .into_iter()
                .flat_map(|h| h.join().unwrap())
                .collect()
        });
        assert!(
            failures.is_empty(),
            "pre-clamp peak over 1.0 at Pressure, Speed and Roughness 1:\n{}",
            failures.join("\n")
        );
    }

    // --- Unsoundable modes (h11-prune-unsoundable-modes) ---

    /// RMS of a HandStrike note at velocity 100 (one second held, one
    /// released, 48 kHz), and how many modes its bank holds.
    fn strike_rms(
        profile: ModalProfileId,
        note: u8,
        size: f32,
        mode_count_scale: f32,
        prune: bool,
    ) -> (f32, usize) {
        let mut voice = Voice::new();
        voice.resonator.prune_enabled = prune;
        voice.note_on_with_controls(
            note,
            100.0,
            profile,
            0,
            size,
            0.0,
            0.0,
            2,
            VoiceControls {
                mode_count_scale,
                ..VoiceControls::default()
            },
        );
        let modes = voice.resonator.modes.len();
        let output: Vec<f32> = (0..96_000)
            .map(|i| {
                if i == 48_000 {
                    voice.note_off();
                }
                voice.process_sample(48_000)
            })
            .collect();
        (rms(&output), modes)
    }

    #[test]
    fn pruning_does_not_change_how_loud_notes_are() {
        let mut failures = Vec::new();
        let mut pruned_any = false;
        let mut largest = (0.0f32, String::new());
        for profile in ALL_PROFILES {
            for note in [36u8, 60, 84] {
                for size in [1.0, 0.05] {
                    let (full, full_modes) = strike_rms(profile, note, size, 2.0, false);
                    let (kept, kept_modes) = strike_rms(profile, note, size, 2.0, true);
                    pruned_any |= kept_modes < full_modes;
                    // A note pitched above the band (C6 at the smallest
                    // size is about 21 kHz) is silent with the full bank
                    // too; it must stay silent.
                    if full < 1e-7 {
                        if kept >= 1e-7 {
                            failures.push(format!(
                                "{profile:?} note {note} size {size}: silent bank now sounds"
                            ));
                        }
                        continue;
                    }
                    let diff = 20.0 * (kept / full).log10();
                    if diff.abs() > largest.0.abs() {
                        largest = (
                            diff,
                            format!("{profile:?} note {note} size {size}, {kept_modes} of {full_modes} kept"),
                        );
                    }
                    if diff.abs() > 0.5 || !diff.is_finite() {
                        failures.push(format!(
                            "{profile:?} note {note} size {size}: {diff:+.2} dB \
                             ({kept_modes} of {full_modes} modes kept)"
                        ));
                    }
                }
            }
        }
        println!(
            "PRUNE LEVEL largest change {:+.3} dB: {}",
            largest.0, largest.1
        );
        assert!(pruned_any, "no bank lost a mode, so nothing was compared");
        assert!(
            failures.is_empty(),
            "pruned vs full bank, HandStrike at velocity 100, Render:\n{}",
            failures.join("\n")
        );
    }

    // --- Strike position (h09-route-envelope-to-strike-position) ---

    /// A held Bow note on Pipe C4 at velocity 127, peak level 1: per sample,
    /// (effective strike position, envelope offset, output) over `seconds`.
    fn strike_track(controls: VoiceControls, seconds: f32) -> Vec<(f32, f32, f32)> {
        let mut voice = Voice::new();
        voice.note_on_with_controls(
            60,
            127.0,
            ModalProfileId::Pipe,
            0,
            1.0,
            0.0,
            0.0,
            1,
            VoiceControls {
                velocity_to_peak: 1.0,
                ..controls
            },
        );
        (0..(seconds * 48_000.0) as usize)
            .map(|_| {
                let y = voice.process_sample(48_000);
                (
                    voice.resonator.effective_strike_position(),
                    voice.resonator.strike_envelope_offset(),
                    y,
                )
            })
            .collect()
    }

    /// A held Bow note on Pipe C4 in Render quality (the largest bank)
    /// with `controls`, the weights' recurrence on or off.
    fn render_quality_voice(controls: VoiceControls, recurrence: bool) -> Voice {
        let mut voice = Voice::new();
        voice.note_on_with_controls(
            60,
            127.0,
            ModalProfileId::Pipe,
            0,
            1.0,
            0.0,
            0.0,
            1,
            VoiceControls {
                mode_count_scale: 2.0,
                ..controls
            },
        );
        voice.resonator.set_weight_recurrence(recurrence);
        voice
    }

    fn wandering() -> VoiceControls {
        VoiceControls {
            // The full range: a depth of 0.5.
            position_wander: 1.0,
            position_wander_rate: 5.0,
            ..VoiceControls::default()
        }
    }

    /// Spec "Wandering weights stay accurate": every mode's weight within
    /// 1e-5 of `sin(n·π·p)` in double precision, at every sample of two
    /// seconds of a 5 Hz wander over the whole string (the fundamental's
    /// lock minimum applied as the voice applies it).
    #[test]
    fn wandering_weights_stay_accurate() {
        let anchor = wandering().fundamental_anchor;
        let mut voice = render_quality_voice(wandering(), true);
        let modes = voice.resonator.strike_weights().len();
        // Pipe's bank is small (9 modes in Render); the bus test
        // `moving_weights_are_accurate_at_the_largest_bank` covers 96.
        assert!(modes >= 9, "Render Pipe holds {modes} modes");
        let (mut worst, mut low, mut high) = (0.0f64, 1.0f32, 0.0f32);
        for _ in 0..96_000 {
            voice.process_sample(48_000);
            let p = voice.resonator.effective_strike_position();
            (low, high) = (low.min(p), high.max(p));
            for (i, &w) in voice.resonator.strike_weights().iter().enumerate() {
                let mut expected = ((i + 1) as f64 * std::f64::consts::PI * f64::from(p)).sin();
                if i == 0 && anchor > 0.0 {
                    expected = expected.max(f64::from(anchor));
                }
                worst = worst.max((f64::from(w) - expected).abs());
            }
        }
        assert!(
            low < 0.05 && high > 0.95,
            "the wander covered {low}..{high}"
        );
        assert!(
            worst <= 1e-5,
            "worst weight error {worst:.2e} over {modes} modes"
        );
    }

    /// Spec "Still position is unchanged": with no wander and no Position
    /// Envelope the output is bit-identical to the old weights.
    #[test]
    fn still_position_weights_are_bit_identical() {
        let render = |recurrence: bool| {
            let mut voice = render_quality_voice(VoiceControls::default(), recurrence);
            (0..48_000)
                .map(|_| voice.process_sample(48_000).to_bits())
                .collect::<Vec<_>>()
        };
        assert_eq!(render(true), render(false));
    }

    /// Spec "Wandering output barely moves": against the old weights, the
    /// difference stays 80 dB under the note.
    #[test]
    fn wandering_output_barely_moves() {
        let render = |recurrence: bool| {
            let mut voice = render_quality_voice(wandering(), recurrence);
            (0..96_000)
                .map(|_| voice.process_sample(48_000))
                .collect::<Vec<_>>()
        };
        let (new, old) = (render(true), render(false));
        let rms = |xs: &mut dyn Iterator<Item = f32>| {
            let (sum, n) = xs.fold((0.0f64, 0usize), |(s, n), x| {
                (s + f64::from(x).powi(2), n + 1)
            });
            (sum / n as f64).sqrt()
        };
        let level = rms(&mut old.iter().copied());
        let diff = rms(&mut new.iter().zip(&old).map(|(a, b)| a - b));
        let db = 20.0 * (diff.max(1e-30) / level).log10();
        assert!(db <= -80.0, "difference {db:.1} dB under the note");
    }

    #[test]
    fn force_envelope_moves_the_strike_position() {
        let track = strike_track(
            VoiceControls {
                strike_position: 0.2,
                position_envelope: 1.0,
                position_wander: 0.0,
                ..VoiceControls::default()
            },
            1.0,
        );
        for (i, &(position, offset, _)) in track.iter().enumerate() {
            let expected = (0.2 + offset).clamp(0.0, 1.0);
            assert!(
                (position - expected).abs() < 1e-6,
                "sample {i}: position {position}, expected 0.2 + {offset}"
            );
        }
        let (low, high) = track.iter().fold((1.0f32, 0.0f32), |(lo, hi), &(p, _, _)| {
            (lo.min(p), hi.max(p))
        });
        assert!(low < 0.21, "the position starts at {low}, not 0.2");
        assert!(
            (high - 0.7).abs() < 0.01,
            "at the envelope's peak the position is {high}, not 0.7"
        );
    }

    #[test]
    fn position_envelope_is_audible_without_wander() {
        let render = |amount: f32| {
            strike_track(
                VoiceControls {
                    strike_position: 0.2,
                    position_envelope: amount,
                    position_wander: 0.0,
                    ..VoiceControls::default()
                },
                1.0,
            )
            .into_iter()
            .map(|(_, _, y)| y.to_bits())
            .collect::<Vec<u32>>()
        };
        assert!(
            render(0.0) != render(1.0),
            "Position Envelope 0 and 1 render the same at Wander 0"
        );
    }

    #[test]
    fn zero_position_envelope_leaves_the_position_alone() {
        // At Position Envelope 0 the envelope offset is exactly 0 on every
        // sample. The effective position is `clamp(base + offset + wander)`,
        // and `base + 0.0` is `base` bit for bit, so the position and the
        // output are what they were before the routing existed
        // (`h09-route-envelope-to-strike-position`, "Zero is neutral").
        // Checked for every envelope family, with and without wander, and
        // after Position Envelope is automated up and back to 0 on a held
        // note (the offset must be cleared, not left at its last value).
        for exciter in [1, 2, 13] {
            for wander in [0.0, 0.3] {
                let mut voice = Voice::new();
                voice.note_on_with_controls(
                    60,
                    127.0,
                    ModalProfileId::Pipe,
                    0,
                    1.0,
                    0.0,
                    0.0,
                    exciter,
                    VoiceControls {
                        strike_position: 0.3,
                        position_wander: wander,
                        position_envelope: 0.0,
                        ..VoiceControls::default()
                    },
                );
                let live = |voice: &mut Voice, amount: f32| {
                    voice.update_live_controls(
                        0.5, 0.5, 0.3, 1.0, wander, amount, 0.1, 0.3, 0.5, 48_000,
                    );
                };
                for i in 0..48_000 {
                    if i == 12_000 {
                        live(&mut voice, 1.0);
                        voice.process_sample(48_000);
                        assert!(voice.resonator.strike_envelope_offset() > 0.0);
                        live(&mut voice, 0.0);
                    }
                    voice.process_sample(48_000);
                    assert_eq!(
                        voice.resonator.strike_envelope_offset().to_bits(),
                        0.0f32.to_bits(),
                        "exciter {exciter}, wander {wander}, sample {i}"
                    );
                }
            }
        }
    }

    #[test]
    fn wander_period_follows_wander_rate() {
        // Wander 0.2 around 0.25 at 2 Hz: the wander component (position
        // minus base and envelope offset) crosses zero upward every 0.5 s,
        // with Position Envelope 0 and 1. The range stays inside 0..1, so no
        // clamp distorts it.
        for amount in [0.0, 1.0] {
            let track = strike_track(
                VoiceControls {
                    strike_position: 0.25,
                    position_wander: 0.2,
                    position_wander_rate: 2.0,
                    position_envelope: amount,
                    ..VoiceControls::default()
                },
                2.0,
            );
            let wander: Vec<f32> = track.iter().map(|&(p, o, _)| p - 0.25 - o).collect();
            let rises: Vec<usize> = (1..wander.len())
                .filter(|&i| wander[i - 1] < 0.0 && wander[i] >= 0.0)
                .collect();
            assert!(rises.len() >= 3, "amount {amount}: {} rises", rises.len());
            for pair in rises.windows(2) {
                let period = (pair[1] - pair[0]) as f32 / 48_000.0;
                assert!(
                    (period - 0.5).abs() < 0.002,
                    "Position Envelope {amount}: wander period {period:.4} s, expected 0.5 s"
                );
            }
        }
    }
}

/// `fix-rust-damage-heat-response`: Rust, Damage and Heat across their whole
/// ranges.
#[cfg(test)]
mod material_transform_tests {
    use super::*;

    const OBJECTS: [ModalProfileId; 9] = [
        ModalProfileId::Pipe,
        ModalProfileId::Plate,
        ModalProfileId::Tank,
        ModalProfileId::Chain,
        ModalProfileId::IBeam,
        ModalProfileId::TautCable,
        ModalProfileId::CoilSpring,
        ModalProfileId::SheetMetal,
        ModalProfileId::IndustrialCog,
    ];

    /// A HandStrike C4 at velocity 100 on `object`.
    fn struck(object: ModalProfileId, rust: f32, damage: f32, heat: f32) -> Voice {
        let mut voice = Voice::new();
        let controls = VoiceControls {
            heat,
            ..VoiceControls::default()
        };
        voice.note_on_with_controls(60, 100.0, object, 0, 1.0, rust, damage, 2, controls);
        voice
    }

    /// 2 s RMS in dB, and the lowest mode's frequency at note-on.
    fn level_and_fundamental(
        object: ModalProfileId,
        rust: f32,
        damage: f32,
        heat: f32,
    ) -> (f32, f32) {
        let mut voice = struck(object, rust, damage, heat);
        let lowest = voice
            .resonator_for_test()
            .mode_specs_for_test()
            .map(|m| m.frequency_hz)
            .fold(f32::INFINITY, f32::min);
        let mut sum = 0.0f64;
        let n = 96_000;
        for _ in 0..n {
            let (l, r) = voice.process_sample_stereo(48_000, 1.0);
            let x = 0.5 * (l + r);
            sum += (x * x) as f64;
        }
        let rms = (sum / n as f64).sqrt();
        (20.0 * rms.max(1e-15).log10() as f32, lowest)
    }

    fn semitones(a: f32, b: f32) -> f32 {
        12.0 * (a / b).log2()
    }

    /// Sweep one control on every object; collect any render that is silent,
    /// lost its fundamental or fell more than 6 dB below the control at 0.
    fn sweep(name: &str, values: &[f32], at: impl Fn(f32) -> (f32, f32, f32)) -> Vec<String> {
        let mut failures = Vec::new();
        for object in OBJECTS {
            let (r0, d0, h0) = at(0.0);
            let (level0, f0) = level_and_fundamental(object, r0, d0, h0);
            for &v in values {
                let (r, d, h) = at(v);
                let (level, f) = level_and_fundamental(object, r, d, h);
                let silent = !f.is_finite() || level < -150.0;
                let shift = if silent {
                    f32::INFINITY
                } else {
                    semitones(f, f0).abs()
                };
                if silent || shift > 1.0 || level < level0 - 6.0 {
                    failures.push(format!(
                        "{object:?} {name} {v}: {level:.1} dB (vs {level0:.1}), lowest {f:.0} Hz (vs {f0:.0})"
                    ));
                }
            }
        }
        failures
    }

    /// Spec "Rust sweep".
    #[test]
    fn rust_never_silences_or_loses_the_fundamental() {
        let failures = sweep("Rust", &[1.0, 2.0, 3.0, 4.0, 5.0], |v| (v, 0.0, 0.0));
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }

    /// Ratio of the top mode's decay to the fundamental's.
    fn top_to_fundamental(voice: &Voice, field: impl Fn(crate::dsp::ModalModeSpec) -> f32) -> f32 {
        let specs: Vec<_> = voice.resonator_for_test().mode_specs_for_test().collect();
        let low = specs
            .iter()
            .min_by(|a, b| a.frequency_hz.total_cmp(&b.frequency_hz))
            .unwrap();
        let high = specs
            .iter()
            .max_by(|a, b| a.frequency_hz.total_cmp(&b.frequency_hz))
            .unwrap();
        field(*high) / field(*low)
    }

    /// Spec "Rust eats the highs first".
    #[test]
    fn rust_shortens_high_modes_more() {
        for object in OBJECTS {
            let clean = top_to_fundamental(&struck(object, 0.0, 0.0, 0.0), |m| m.decay_seconds);
            let rusted = top_to_fundamental(&struck(object, 5.0, 0.0, 0.0), |m| m.decay_seconds);
            assert!(
                rusted < clean,
                "{object:?}: top/fundamental decay {clean} -> {rusted}"
            );
        }
    }

    /// Spec "Damage sweep".
    #[test]
    fn damage_keeps_the_note() {
        let failures = sweep("Damage", &[1.0, 2.0, 4.0, 6.0, 8.0, 10.0], |v| {
            (0.0, v, 0.0)
        });
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }

    /// Spec "Damage splits modes".
    #[test]
    fn damage_splits_modes() {
        for object in OBJECTS {
            let clean = struck(object, 0.0, 0.0, 0.0)
                .resonator_for_test()
                .mode_specs_for_test()
                .count();
            let damaged = struck(object, 0.0, 5.0, 0.0)
                .resonator_for_test()
                .mode_specs_for_test()
                .count();
            assert!(damaged > clean, "{object:?}: {clean} -> {damaged} modes");
        }
    }

    /// Spec "Darker": Heat tilts the spectrum, within 6 dB of Heat 0.
    #[test]
    fn heat_darkens_the_spectrum() {
        let mut failures = Vec::new();
        for object in OBJECTS {
            let tilt = |heat: f32| {
                20.0 * top_to_fundamental(&struck(object, 0.0, 0.0, heat), |m| m.gain).log10()
            };
            let (cold, hot) = (tilt(0.0), tilt(1.0));
            let (level0, _) = level_and_fundamental(object, 0.0, 0.0, 0.0);
            let (level1, _) = level_and_fundamental(object, 0.0, 0.0, 1.0);
            if hot > cold - 6.0 || level1 < level0 - 6.0 {
                failures.push(format!(
                    "{object:?}: top/fundamental gain {cold:.1} -> {hot:.1} dB, level {level0:.1} -> {level1:.1} dB"
                ));
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }

    /// Peak-to-peak cents of the fundamental over 3 s of a held note.
    fn fundamental_wander_cents(heat: f32) -> f32 {
        let mut voice = struck(ModalProfileId::Pipe, 0.0, 0.0, heat);
        let fundamental = |v: &Voice| {
            v.resonator_for_test()
                .mode_specs_for_test()
                .map(|m| m.frequency_hz)
                .fold(f32::INFINITY, f32::min)
        };
        let (mut lo, mut hi) = (f32::INFINITY, 0.0f32);
        for i in 0..144_000 {
            let _ = voice.process_sample_stereo(48_000, 1.0);
            if i % 480 == 0 {
                let f = fundamental(&voice);
                lo = lo.min(f);
                hi = hi.max(f);
            }
        }
        1200.0 * (hi / lo).log2()
    }

    /// Spec "Warble".
    #[test]
    fn heat_makes_the_pitch_wander() {
        let (cold, hot) = (fundamental_wander_cents(0.0), fundamental_wander_cents(1.0));
        println!("WARBLE heat 0: {cold:.3} cents, heat 1: {hot:.3} cents");
        assert_eq!(cold, 0.0, "the pitch wanders at Heat 0");
        assert!(hot >= 4.0, "Heat 1 wanders only {hot:.2} cents");
    }
}

/// `fix-inert-controls` 2.2: Metal Chain's links strike the object audibly,
/// so Chain Mass acts.
#[cfg(test)]
mod metal_chain_tests {
    use super::*;

    /// RMS in dB of a Metal Chain note on a pipe, C4 velocity 100: one
    /// second held, one released.
    fn chain_note_db(chain_mass: f32, internal_rattle: f32) -> f32 {
        let mut voice = Voice::new();
        let controls = VoiceControls {
            chain_mass,
            internal_rattle,
            ..VoiceControls::default()
        };
        voice.note_on_with_controls(
            60,
            100.0,
            ModalProfileId::Pipe,
            0,
            1.0,
            0.0,
            0.0,
            8,
            controls,
        );
        let mut energy = 0.0f64;
        for i in 0..96_000 {
            if i == 48_000 {
                voice.note_off();
            }
            energy += f64::from(voice.process_sample(48_000)).powi(2);
        }
        (10.0 * (energy / 96_000.0).log10()) as f32
    }

    #[test]
    fn the_links_are_heard_without_the_rattle() {
        let (full, bare) = (chain_note_db(0.8, 0.3), chain_note_db(0.8, 0.0));
        assert!(
            bare > full - 12.0,
            "links alone {bare:.1} dB, with the rattle {full:.1} dB"
        );
    }

    #[test]
    fn chain_mass_changes_the_strike() {
        let (light, heavy) = (chain_note_db(0.1, 0.3), chain_note_db(2.0, 0.3));
        assert!(
            heavy - light > 3.0,
            "Chain Mass 0.1: {light:.1} dB, 2.0: {heavy:.1} dB"
        );
    }
}

/// `fix-inert-controls` 2.4: the specialty exciters' ADSR release sounds
/// after the note ends.
#[cfg(test)]
mod adsr_release_tests {
    use super::*;

    /// Energy of the 0.5 s after note-off of a Pneumatic Jet note on a pipe,
    /// relative to the held second before it, in dB.
    fn release_db(env_release: f32) -> f32 {
        let mut voice = Voice::new();
        let controls = VoiceControls {
            env_release,
            ..VoiceControls::default()
        };
        voice.note_on_with_controls(
            60,
            100.0,
            ModalProfileId::Pipe,
            0,
            1.0,
            0.0,
            0.0,
            13,
            controls,
        );
        let (mut held, mut released) = (0.0f64, 0.0f64);
        for i in 0..72_000 {
            if i == 48_000 {
                voice.note_off();
            }
            let e = f64::from(voice.process_sample(48_000)).powi(2);
            if i < 48_000 {
                held += e;
            } else {
                released += e;
            }
        }
        (10.0 * (released / (held / 2.0)).log10()) as f32
    }

    /// The same for a Bow note and its MSEG Release.
    fn bow_release_db(mseg_release: f32) -> f32 {
        let mut voice = Voice::new();
        let controls = VoiceControls {
            mseg_release,
            ..VoiceControls::default()
        };
        voice.note_on_with_controls(
            60,
            100.0,
            ModalProfileId::Plate,
            0,
            1.0,
            0.0,
            0.0,
            1,
            controls,
        );
        let (mut held, mut released) = (0.0f64, 0.0f64);
        for i in 0..72_000 {
            if i == 48_000 {
                voice.note_off();
            }
            let e = f64::from(voice.process_sample(48_000)).powi(2);
            if i < 48_000 {
                held += e;
            } else {
                released += e;
            }
        }
        (10.0 * (released / (held / 2.0)).log10()) as f32
    }

    #[test]
    fn a_longer_mseg_release_keeps_the_bow_on() {
        let (short, long) = (bow_release_db(0.001), bow_release_db(1.0));
        assert!(
            long - short > 3.0,
            "MSEG release 0.001 s: {short:.1} dB, 1 s: {long:.1} dB"
        );
    }

    #[test]
    fn a_longer_release_keeps_the_jet_blowing() {
        let (short, long) = (release_db(0.01), release_db(2.0));
        assert!(
            long - short > 3.0,
            "release 0.01 s: {short:.1} dB, 2 s: {long:.1} dB"
        );
    }
}

/// `scope-gesture-modifiers`: the Gesture Modifiers shape the Hit (AD) and
/// Specialty (ADSR) force envelopes with the MSEG's laws, and leave them
/// bit-identical at the neutral values.
#[cfg(test)]
mod gesture_envelope_tests {
    use super::*;

    const RATE: f32 = 48_000.0;
    const HAND_STRIKE: i32 = 2;
    const PNEUMATIC_JET: i32 = 13;
    /// One model per Hit exciter and per Specialty exciter.
    const HIT: [i32; 7] = [2, 3, 4, 5, 6, 7, 8];
    const SPECIALTY: [i32; 4] = [13, 14, 15, 16];

    /// The six modifiers at their neutral values, with an envelope long
    /// enough to measure: Attack 0.05 s, Decay 0.3 s, Sustain 0.7, Release
    /// 0.5 s.
    fn neutral() -> VoiceControls {
        VoiceControls {
            env_attack: 0.05,
            env_decay: 0.3,
            env_sustain: 0.7,
            env_release: 0.5,
            env_amount: 1.0,
            velocity_to_peak: 1.0,
            global_time_scale: 1.0,
            velocity_to_level: 0.0,
            velocity_to_time: 0.0,
            curve_tension: 0.0,
            ..VoiceControls::default()
        }
    }

    fn triggered(exciter: i32, velocity: f32, controls: VoiceControls) -> Voice {
        let mut voice = Voice::new();
        voice.set_rate(RATE);
        voice.active = true;
        voice.configure_envelope(exciter, velocity, controls);
        voice
    }

    /// The envelope's samples over `seconds`, released after `hold_s`.
    fn run(mut voice: Voice, hold_s: f32, seconds: f32) -> Vec<f32> {
        let off = (hold_s * RATE).round() as usize;
        (0..(seconds * RATE) as usize)
            .map(|i| {
                if i == off {
                    voice.note_off();
                }
                voice.process_force_envelope()
            })
            .collect()
    }

    fn peak(samples: &[f32]) -> f32 {
        samples.iter().copied().fold(0.0, f32::max)
    }

    #[test]
    fn vel_to_peak_sets_the_hit_peak() {
        for (vtp, expected) in [(0.0, 0.5), (1.0, 1.0)] {
            let controls = VoiceControls {
                velocity_to_peak: vtp,
                ..neutral()
            };
            let top = peak(&run(triggered(HAND_STRIKE, 0.8, controls), 1.0, 1.0));
            assert!(
                (top - expected).abs() < 1e-3,
                "Vel To Peak {vtp}: peak {top}, expected {expected}"
            );
        }
    }

    /// On the ADSR, Vel To Peak sets how far Attack overshoots Sustain:
    /// the peak is `1 − (1 − S)·(1 − v)`, Sustain at 0 and 1.0 at 1, so the
    /// default (0.5) keeps a Decay to fall (maintainer, 2026-12-06).
    #[test]
    fn vel_to_peak_sets_the_adsr_overshoot() {
        for (vtp, expected) in [(0.0, 0.7), (0.5, 0.85), (1.0, 1.0)] {
            let controls = VoiceControls {
                velocity_to_peak: vtp,
                ..neutral()
            };
            let top = peak(&run(triggered(PNEUMATIC_JET, 0.8, controls), 1.0, 1.0));
            assert!(
                (top - expected).abs() < 1e-3,
                "Vel To Peak {vtp}: peak {top}, expected {expected}"
            );
        }
    }

    /// Below 0, Curve bends a hit's fall but not its attack, whose force
    /// sets the strike; above 0 it bends both (maintainer, 2026-12-06).
    #[test]
    fn curve_bends_the_attack_only_above_zero() {
        let render = |curve: f32| {
            let controls = VoiceControls {
                curve_tension: curve,
                ..neutral()
            };
            run(triggered(HAND_STRIKE, 0.8, controls), 1.0, 1.0)
        };
        let (straight, bent) = (render(0.0), render(-1.0));
        let attack_end = (0.05 * RATE) as usize - 1;
        assert_eq!(straight[..attack_end], bent[..attack_end], "attack");
        let fast = render(1.0);
        let mid_attack = (0.025 * RATE) as usize;
        assert!(
            fast[mid_attack] > straight[mid_attack] + 0.05,
            "attack at 25 ms: {} at Curve 1, {} straight",
            fast[mid_attack],
            straight[mid_attack]
        );
        let mid_fall = (0.3 * RATE) as usize;
        assert!(
            bent[mid_fall] > straight[mid_fall] + 0.05,
            "fall at 0.3 s: {} bent, {} straight",
            bent[mid_fall],
            straight[mid_fall]
        );
    }

    /// Samples until the ADSR first sits in Sustain.
    fn samples_to_sustain(controls: VoiceControls) -> usize {
        let mut voice = triggered(PNEUMATIC_JET, 0.8, controls);
        (1..(5.0 * RATE) as usize)
            .find(|_| {
                let _ = voice.process_force_envelope();
                voice.adsr_phase == AdsrPhase::Sustain
            })
            .expect("reaches Sustain")
    }

    #[test]
    fn global_time_halves_the_adsr_stages() {
        let normal = samples_to_sustain(neutral());
        let fast = samples_to_sustain(VoiceControls {
            global_time_scale: 2.0,
            ..neutral()
        });
        let ratio = fast as f32 / normal as f32;
        assert!(
            (ratio - 0.5).abs() < 0.01,
            "Attack + Decay: {normal} samples at Global Time 1, {fast} at 2 (ratio {ratio})"
        );
    }

    #[test]
    fn env_amount_zero_holds_a_hit_until_note_off() {
        let controls = VoiceControls {
            env_amount: 0.0,
            ..neutral()
        };
        let samples = run(triggered(HAND_STRIKE, 0.8, controls), 2.0, 3.0);
        let held = samples[(1.5 * RATE) as usize];
        assert!((held - 1.0).abs() < 1e-6, "held at 1.5 s: {held}");
        let silent_after = (0.5 + 0.01) * RATE;
        let end = samples[(2.0 * RATE) as usize..]
            .iter()
            .position(|&s| s <= 0.0)
            .expect("falls to silence");
        assert!(
            (end as f32) <= silent_after,
            "silent {end} samples after note-off, Release 0.5 s"
        );
    }

    /// The one-shot AD as it was before this change.
    struct OldAd {
        phase: OneShotEnvelopePhase,
        level: f32,
        first: bool,
    }

    impl OldAd {
        fn new() -> Self {
            Self {
                phase: OneShotEnvelopePhase::Attack,
                level: 0.0,
                first: true,
            }
        }

        fn note_off(&mut self) {
            if self.phase != OneShotEnvelopePhase::Idle {
                self.phase = OneShotEnvelopePhase::Release;
            }
        }

        fn step(&mut self, attack: f32, release: f32) -> f32 {
            let dt = 1.0 / RATE.max(1.0);
            match self.phase {
                OneShotEnvelopePhase::Idle => 0.0,
                OneShotEnvelopePhase::Attack => {
                    let step = if std::mem::take(&mut self.first) {
                        0.5
                    } else {
                        1.0
                    };
                    self.level = (self.level + step * dt / attack).min(1.0);
                    if self.level >= 1.0 {
                        self.phase = OneShotEnvelopePhase::Release;
                    }
                    self.level
                }
                _ => {
                    self.level = (self.level - dt / release).max(0.0);
                    if self.level <= 0.0 {
                        self.phase = OneShotEnvelopePhase::Idle;
                    }
                    self.level
                }
            }
        }
    }

    /// The specialty ADSR as it was before this change.
    struct OldAdsr {
        phase: AdsrPhase,
        level: f32,
        from: f32,
    }

    impl OldAdsr {
        fn new() -> Self {
            Self {
                phase: AdsrPhase::Attack,
                level: 0.0,
                from: 0.0,
            }
        }

        fn note_off(&mut self) {
            if self.phase != AdsrPhase::Idle && self.phase != AdsrPhase::Release {
                self.phase = AdsrPhase::Release;
                self.from = self.level;
            }
        }

        fn step(&mut self, c: &VoiceControls) -> f32 {
            let (attack, decay, sustain, release) = (
                c.env_attack.max(0.001),
                c.env_decay.max(0.001),
                c.env_sustain.clamp(0.0, 1.0),
                c.env_release.max(0.001),
            );
            let dt = 1.0 / RATE.max(1.0);
            match self.phase {
                AdsrPhase::Idle => 0.0,
                AdsrPhase::Attack => {
                    self.level = (self.level + dt / attack).min(1.0);
                    if self.level >= 1.0 {
                        self.phase = AdsrPhase::Decay;
                    }
                    self.level
                }
                AdsrPhase::Decay => {
                    let decay_rate = (1.0 - sustain) / decay.max(dt);
                    self.level = (self.level - decay_rate * dt).max(sustain);
                    if self.level <= sustain {
                        self.phase = AdsrPhase::Sustain;
                    }
                    self.level
                }
                AdsrPhase::Sustain => sustain,
                AdsrPhase::Release => {
                    let release_rate = self.from / release.max(dt);
                    self.level = (self.level - release_rate * dt).max(0.0);
                    if self.level <= 0.0 {
                        self.phase = AdsrPhase::Idle;
                    }
                    self.level
                }
            }
        }
    }

    /// Note-off times that land in each stage: Attack, Decay (Fall for the
    /// AD), Sustain (after the AD ended), and never.
    const HOLDS: [f32; 4] = [0.02, 0.2, 1.0, 10.0];

    #[test]
    fn neutral_modifiers_leave_the_ad_bit_identical() {
        for exciter in HIT {
            for velocity in [0.1, 0.8, 1.0] {
                for hold in HOLDS {
                    let c = neutral();
                    let mut voice = triggered(exciter, velocity, c);
                    let mut old = OldAd::new();
                    let off = (hold * RATE) as usize;
                    for i in 0..(2.0 * RATE) as usize {
                        if i == off {
                            voice.note_off();
                            old.note_off();
                        }
                        let (new, reference) = (
                            voice.process_force_envelope(),
                            old.step(c.env_attack, c.env_release),
                        );
                        assert_eq!(
                            new.to_bits(),
                            reference.to_bits(),
                            "exciter {exciter}, velocity {velocity}, hold {hold}, sample {i}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn neutral_modifiers_leave_the_adsr_bit_identical() {
        for exciter in SPECIALTY {
            for velocity in [0.1, 0.8, 1.0] {
                for sustain in [0.0, 0.7, 1.0] {
                    for hold in HOLDS {
                        let c = VoiceControls {
                            env_sustain: sustain,
                            ..neutral()
                        };
                        let mut voice = triggered(exciter, velocity, c);
                        let mut old = OldAdsr::new();
                        let off = (hold * RATE) as usize;
                        for i in 0..(2.0 * RATE) as usize {
                            if i == off {
                                voice.note_off();
                                old.note_off();
                            }
                            let (new, reference) = (voice.process_force_envelope(), old.step(&c));
                            assert_eq!(
                                new.to_bits(),
                                reference.to_bits(),
                                "exciter {exciter}, velocity {velocity}, sustain {sustain}, \
                                 hold {hold}, sample {i}"
                            );
                        }
                    }
                }
            }
        }
    }
}

/// `fix-specialty-adsr-release` (C1, N6): the specialty ADSR's Release ramps
/// from the level at note-off, so every released note ends.
#[cfg(test)]
mod specialty_envelope_tests {
    use super::*;

    const RATE: f32 = 48_000.0;
    /// The specialty exciters: Pneumatic Jet, Electromagnetic Hum, Tension
    /// Snap and Particle Rain.
    const SPECIALTY: [i32; 4] = [13, 14, 15, 16];

    /// The review's envelope: Attack 0.05 s, Decay 0.3 s, Release 0.5 s,
    /// with the Gesture Modifiers at their neutral values, where the ADSR is
    /// the one this change compared against (`scope-gesture-modifiers`).
    fn controls(env_sustain: f32) -> VoiceControls {
        VoiceControls {
            env_attack: 0.05,
            env_decay: 0.3,
            env_sustain,
            env_release: 0.5,
            env_amount: 1.0,
            velocity_to_peak: 1.0,
            global_time_scale: 1.0,
            velocity_to_level: 0.0,
            velocity_to_time: 0.0,
            curve_tension: 0.0,
            ..VoiceControls::default()
        }
    }

    /// A held voice whose specialty ADSR was just triggered at 48 kHz.
    fn triggered(exciter: i32, env_sustain: f32) -> Voice {
        let mut voice = Voice::new();
        voice.set_rate(RATE);
        voice.active = true;
        voice.configure_envelope(exciter, 0.8, controls(env_sustain));
        voice
    }

    /// Runs the envelope for `hold_s`, releases the note, and returns the
    /// samples from note-off until the envelope went Idle (`None` if it was
    /// still running after 30 s).
    fn release_samples(exciter: i32, env_sustain: f32, hold_s: f32) -> Option<usize> {
        let mut voice = triggered(exciter, env_sustain);
        for _ in 0..(hold_s * RATE).round() as usize {
            let _ = voice.process_force_envelope();
        }
        voice.note_off();
        (1..=(30.0 * RATE) as usize).find(|_| {
            let level = voice.process_force_envelope();
            level <= 0.0 && voice.adsr_phase == AdsrPhase::Idle
        })
    }

    #[test]
    fn sustain_zero_released_in_decay_reaches_silence_in_release() {
        let limit = ((0.5 + 0.010) * RATE) as usize;
        for exciter in SPECIALTY {
            let samples = release_samples(exciter, 0.0, 0.1);
            assert!(
                samples.is_some_and(|n| n <= limit),
                "exciter {exciter}: envelope silent after {samples:?} samples, limit {limit}"
            );
        }
    }

    #[test]
    fn release_from_above_a_low_sustain_lasts_the_release_time() {
        let samples = release_samples(13, 0.1, 0.1).map(|n| n as f32 / RATE);
        assert!(
            samples.is_some_and(|s| (0.45..=0.55).contains(&s)),
            "Sustain 0.1, released in Decay: silent after {samples:?} s, Release 0.5 s"
        );
    }

    /// The ADSR as it was before this change, for the bit-identity check:
    /// the release slope comes from the Sustain level.
    struct OldAdsr {
        phase: AdsrPhase,
        level: f32,
    }

    impl OldAdsr {
        fn step(&mut self, voice_active: bool) -> f32 {
            let (attack, decay, sustain, release) = (0.05f32, 0.3f32, 0.7f32, 0.5f32);
            let dt = 1.0 / RATE.max(1.0);
            match self.phase {
                AdsrPhase::Idle => 0.0,
                AdsrPhase::Attack => {
                    self.level = (self.level + dt / attack).min(1.0);
                    if self.level >= 1.0 {
                        self.phase = AdsrPhase::Decay;
                    }
                    self.level
                }
                AdsrPhase::Decay => {
                    let decay_rate = (1.0 - sustain) / decay.max(dt);
                    self.level = (self.level - decay_rate * dt).max(sustain);
                    if self.level <= sustain {
                        self.phase = AdsrPhase::Sustain;
                    }
                    self.level
                }
                AdsrPhase::Sustain => {
                    if !voice_active {
                        self.phase = AdsrPhase::Release;
                    }
                    sustain
                }
                AdsrPhase::Release => {
                    let release_rate = sustain / release.max(dt);
                    self.level = (self.level - release_rate * dt).max(0.0);
                    if self.level <= 0.0 {
                        self.phase = AdsrPhase::Idle;
                    }
                    self.level
                }
            }
        }
    }

    /// A note released in Sustain follows the old envelope bit for bit, so
    /// its render (which reads nothing else of the ADSR) is unchanged.
    #[test]
    fn a_note_released_in_sustain_is_bit_identical() {
        for exciter in SPECIALTY {
            let mut voice = triggered(exciter, 0.7);
            let mut old = OldAdsr {
                phase: AdsrPhase::Attack,
                level: 0.0,
            };
            let mut active = true;
            for i in 0..(3.0 * RATE) as usize {
                if i == RATE as usize {
                    assert_eq!(voice.adsr_phase, AdsrPhase::Sustain);
                    voice.note_off();
                    // The old note-off moved Sustain to Release too.
                    old.phase = AdsrPhase::Release;
                    active = false;
                }
                let (new, reference) = (voice.process_force_envelope(), old.step(active));
                assert_eq!(
                    new.to_bits(),
                    reference.to_bits(),
                    "exciter {exciter}, sample {i}: {new} vs {reference}"
                );
            }
            assert_eq!(voice.adsr_phase, AdsrPhase::Idle);
        }
    }

    #[test]
    fn a_note_released_in_sustain_is_in_release_on_the_next_sample() {
        let mut voice = triggered(13, 0.7);
        for _ in 0..RATE as usize {
            let _ = voice.process_force_envelope();
        }
        assert_eq!(voice.adsr_phase, AdsrPhase::Sustain);
        voice.note_off();
        let level = voice.process_force_envelope();
        assert_eq!(voice.adsr_phase, AdsrPhase::Release);
        assert!(level < 0.7, "level {level} on the sample after note-off");
    }

    /// Voice-manager output RMS between 19 and 20 s after note-off of a
    /// Pipe C4 note held for `hold_s` with Sustain 0, and how many voices
    /// are still sounding then.
    fn tail_after_20_s(exciter: i32, hold_s: f32) -> (f64, usize) {
        let mut manager = VoiceManager::new();
        manager.note_on_with_controls(
            60,
            100.0,
            ModalProfileId::Pipe,
            1.0,
            0.0,
            0.0,
            exciter,
            controls(0.0),
        );
        let rate = RATE as u32;
        for _ in 0..(hold_s * RATE).round() as usize {
            manager.process_sample(rate);
        }
        manager.note_off(60);
        for _ in 0..(19.0 * RATE) as usize {
            manager.process_sample(rate);
        }
        let energy: f64 = (0..rate)
            .map(|_| f64::from(manager.process_sample(rate)).powi(2))
            .sum();
        (
            (energy / f64::from(rate)).sqrt(),
            manager.sounding_notes().count(),
        )
    }

    #[test]
    fn sustain_zero_notes_end_after_release() {
        let mut stuck = Vec::new();
        for exciter in [13, 14, 16] {
            for hold_s in [0.1, 1.0] {
                let (rms, sounding) = tail_after_20_s(exciter, hold_s);
                if rms != 0.0 || sounding != 0 {
                    stuck.push(format!(
                        "exciter {exciter}, held {hold_s} s: RMS {rms:.4} at 19-20 s, \
                         {sounding} voices sounding"
                    ));
                }
            }
        }
        assert!(stuck.is_empty(), "{}", stuck.join("\n"));
    }
}

/// `fix-inert-controls` 2.2: the contact exciters' own controls shape the
/// strike.
#[cfg(test)]
mod contact_control_tests {
    use super::*;

    /// Level (dB) of the first 0.5 s of a note on a plate, C4 velocity 100,
    /// without its mean.
    fn strike_db(exciter: i32, controls: VoiceControls) -> f32 {
        let mut voice = Voice::new();
        voice.note_on_with_controls(
            60,
            100.0,
            ModalProfileId::Plate,
            0,
            1.0,
            0.0,
            0.0,
            exciter,
            controls,
        );
        let samples: Vec<f64> = (0..24_000)
            .map(|_| f64::from(voice.process_sample(48_000)))
            .collect();
        // Without the static deflection: the voice mix blocks it.
        let mean = samples.iter().sum::<f64>() / samples.len() as f64;
        let energy: f64 = samples.iter().map(|x| (x - mean).powi(2)).sum();
        (10.0 * (energy / 24_000.0).log10()) as f32
    }

    /// The strike's level at each end of a control's range, which must be at
    /// least 1 dB apart.
    fn assert_acts(
        name: &str,
        exciter: i32,
        set: impl Fn(&mut VoiceControls, f32),
        ends: (f32, f32),
    ) {
        let at = |value| {
            let mut controls = VoiceControls::default();
            set(&mut controls, value);
            strike_db(exciter, controls)
        };
        let (low, high) = (at(ends.0), at(ends.1));
        assert!(
            (high - low).abs() >= 1.0,
            "{name} {}: {low:.2} dB, {}: {high:.2} dB",
            ends.0,
            ends.1
        );
    }

    #[test]
    fn core_hardness_shapes_the_felt_mallet() {
        assert_acts("Core Hardness", 3, |c, v| c.core_hardness = v, (0.5, 4.5));
    }

    #[test]
    fn impact_damping_shapes_the_hard_mallet() {
        assert_acts("Impact Damping", 4, |c, v| c.impact_damping = v, (0.1, 1.3));
    }

    #[test]
    fn flesh_stiffness_shapes_the_hand_strike() {
        assert_acts(
            "Flesh Stiffness",
            2,
            |c, v| c.flesh_stiffness = v,
            (0.05, 0.8),
        );
    }

    #[test]
    fn grind_pressure_shapes_the_heavy_grinding() {
        assert_acts(
            "Grind Pressure",
            10,
            |c, v| c.grind_pressure = v,
            (0.1, 1.9),
        );
    }

    #[test]
    fn restitution_shapes_the_drumstick_bounces() {
        assert_acts(
            "Restitution Bounciness",
            5,
            |c, v| c.restitution_bounciness = v,
            (0.2, 0.9),
        );
    }

    /// Bounces of a Drumstick note on a plate that come after a flight of
    /// more than 20 samples, at `limit`. The micro-bounces inside the first
    /// contact come a sample apart; the re-strikes' flights shorten by
    /// Restitution Bounciness each time, like a dropped stick's.
    fn separate_bounces(limit: f32) -> usize {
        let mut voice = Voice::new();
        let controls = VoiceControls {
            micro_bounce_limit: limit,
            ..VoiceControls::default()
        };
        voice.note_on_with_controls(
            60,
            100.0,
            ModalProfileId::Plate,
            0,
            1.0,
            0.0,
            0.0,
            5,
            controls,
        );
        let (mut count, mut last, mut separate) = (0, 0usize, 0);
        for i in 0..24_000 {
            voice.process_sample(48_000);
            let now = voice.drumstick.bounce_count();
            if now > count {
                if count > 0 && i - last > 20 {
                    separate += 1;
                }
                count = now;
                last = i;
            }
        }
        separate
    }

    #[test]
    fn micro_bounce_limit_sets_how_often_the_stick_comes_back() {
        let (few, many) = (separate_bounces(2.0), separate_bounces(8.0));
        assert!(
            many >= 4 && many > few,
            "bounces after a flight: limit 2 {few}, limit 8 {many}"
        );
    }

    #[test]
    fn compression_curve_shapes_the_felt_mallet() {
        assert_acts(
            "Compression Curve",
            3,
            |c, v| c.compression_curve = v,
            (2.0, 5.0),
        );
    }
}

/// `m17-decorrelate-damage-rattle`: the stereo path's rattle is independent
/// noise per channel at the shared rattle's level.
#[cfg(test)]
mod damage_rattle_tests {
    use super::*;

    const SR: u32 = 48_000;

    /// A Bow on a Tank at Damage 6, C4 velocity 100, the spec's damaged
    /// note (its gate stays open), with the voice created in `mode`.
    fn bowed_tank(mode: RattleMode, damage: f32) -> Voice {
        let before = RATTLE_MODE_DEFAULT.with(|c| c.replace(mode));
        let mut voice = Voice::new();
        RATTLE_MODE_DEFAULT.with(|c| c.set(before));
        voice.set_rate(SR as f32);
        voice.note_on(60, 100.0, ModalProfileId::Tank, 0, 1.0, 0.0, damage, 1);
        voice
    }

    /// The rattle taps over 1 s after 0.5 s of settling, at Width 1.5.
    fn rattle_taps(voice: &mut Voice) -> Vec<(f32, f32)> {
        for _ in 0..SR / 2 {
            voice.process_sample_stereo(SR, 1.5);
        }
        (0..SR)
            .map(|_| {
                voice.process_sample_stereo(SR, 1.5);
                voice.rattle_tap
            })
            .collect()
    }

    fn rms_db(xs: impl Iterator<Item = f32>) -> f64 {
        let (mut sum, mut n) = (0.0f64, 0usize);
        for x in xs {
            sum += f64::from(x) * f64::from(x);
            n += 1;
        }
        10.0 * (sum / n.max(1) as f64).max(1e-30).log10()
    }

    /// Spec "Left and right rattles are independent".
    #[test]
    fn the_rattle_is_independent_per_channel() {
        let taps = rattle_taps(&mut bowed_tank(RattleMode::Independent, 6.0));
        let (mut ll, mut rr, mut lr) = (0.0f64, 0.0f64, 0.0f64);
        for &(l, r) in &taps {
            let (l, r) = (f64::from(l), f64::from(r));
            ll += l * l;
            rr += r * r;
            lr += l * r;
        }
        let open = taps.iter().filter(|t| t.0 != 0.0).count();
        assert!(
            open > SR as usize / 2,
            "the gate was open for {open} samples"
        );
        let correlation = lr / (ll * rr).sqrt();
        assert!(
            correlation.abs() < 0.1,
            "rattle L/R correlation {correlation:.3}"
        );
    }

    /// The old shared rattle is the same on both channels (the reference
    /// the independent rattle replaces).
    #[test]
    fn the_shared_rattle_is_identical_on_both_channels() {
        let taps = rattle_taps(&mut bowed_tank(RattleMode::Shared, 6.0));
        assert!(taps.iter().any(|t| t.0 != 0.0));
        assert!(taps.iter().all(|t| t.0 == t.1));
    }

    /// Spec "Per-channel level is kept".
    #[test]
    fn each_channel_keeps_the_shared_rattle_level() {
        let shared = rattle_taps(&mut bowed_tank(RattleMode::Shared, 6.0));
        let independent = rattle_taps(&mut bowed_tank(RattleMode::Independent, 6.0));
        assert!(shared.iter().filter(|t| t.0 != 0.0).count() > SR as usize / 2);
        let reference = rms_db(shared.iter().map(|t| t.0));
        for (channel, level) in [
            ("left", rms_db(independent.iter().map(|t| t.0))),
            ("right", rms_db(independent.iter().map(|t| t.1))),
        ] {
            assert!(
                (level - reference).abs() <= 1.0,
                "{channel} rattle {level:.2} dB, shared {reference:.2} dB"
            );
        }
    }

    /// Spec "Undamaged notes are unchanged": at Damage 0 the stereo output
    /// is bit-identical to the old shared rattle's, for every exciter.
    #[test]
    fn undamaged_notes_are_bit_identical() {
        for exciter in 1..=16 {
            let make = |mode: RattleMode| {
                let before = RATTLE_MODE_DEFAULT.with(|c| c.replace(mode));
                let mut voice = Voice::new();
                RATTLE_MODE_DEFAULT.with(|c| c.set(before));
                voice.set_rate(SR as f32);
                voice.note_on(60, 100.0, ModalProfileId::Plate, 0, 1.0, 0.0, 0.0, exciter);
                voice
            };
            let (mut new, mut old) = (make(RattleMode::Independent), make(RattleMode::Shared));
            for i in 0..SR / 2 {
                let (a, b) = (
                    new.process_sample_stereo(SR, 1.0),
                    old.process_sample_stereo(SR, 1.0),
                );
                assert_eq!(
                    (a.0.to_bits(), a.1.to_bits()),
                    (b.0.to_bits(), b.1.to_bits()),
                    "exciter {exciter}, sample {i}"
                );
            }
        }
    }
}

/// `default-patch-decay`: what the default patch's note does over time.
#[cfg(test)]
mod default_patch_measurements {
    use super::*;
    use crate::dsp::ModalProfileId;

    const RATE: u32 = 48_000;

    /// 100 ms RMS levels (dB) of `samples`.
    fn envelope_db(samples: &[f32]) -> Vec<f32> {
        samples
            .chunks(RATE as usize / 10)
            .map(|c| {
                let p = c.iter().map(|&x| (x as f64) * (x as f64)).sum::<f64>() / c.len() as f64;
                (10.0 * p.max(1e-24).log10()) as f32
            })
            .collect()
    }

    /// The voice's output for a note held 4 s.
    fn voice_note(
        profile: ModalProfileId,
        note: u8,
        velocity: f32,
        controls: VoiceControls,
        governor: bool,
    ) -> Vec<f32> {
        let mut voice = Voice::new();
        voice.note_on_with_controls(
            note,
            velocity,
            profile,
            0,
            1.0,
            0.0,
            0.0,
            ExciterType::HandStrike.to_int(),
            controls,
        );
        voice.governor_enabled = governor;
        (0..4 * RATE as usize)
            .map(|_| voice.process_sample(RATE))
            .collect()
    }

    /// The spec's measures on 100 ms levels: loudest, the drop at 1 s after
    /// the onset, and the flattest 1 s span (max − min) in the first 3 s.
    pub(crate) fn spec_measures(env: &[f32]) -> (f32, f32, f32) {
        let loudest = env.iter().copied().fold(f32::MIN, f32::max);
        let drop = loudest - env[10];
        let flattest = (0..=20)
            .map(|s| {
                let w = &env[s..s + 10];
                w.iter().copied().fold(f32::MIN, f32::max)
                    - w.iter().copied().fold(f32::MAX, f32::min)
            })
            .fold(f32::MAX, f32::min);
        (loudest, drop, flattest)
    }

    fn row(name: &str, samples: &[f32]) {
        let env = envelope_db(samples);
        let (loudest, drop, flat) = spec_measures(&env);
        let every = |step: usize| {
            env.iter()
                .step_by(step)
                .map(|d| format!("{d:6.1}"))
                .collect::<Vec<_>>()
                .join("")
        };
        println!(
            "{name:28} loud {loudest:6.1}  drop@1s {drop:5.1}  flattest1s {flat:4.1} | {}",
            every(5)
        );
    }

    /// The default note's 100 ms envelope (dB, every 0.5 s shown) at the
    /// voice and through the plugin, with the candidates for what holds it.
    #[test]
    #[ignore = "measurement table; run with --release -- --ignored --nocapture"]
    fn print_default_patch_envelope() {
        let d = VoiceControls::default();
        println!("voice output, Hand Strike, C4 held 4 s (columns every 0.5 s)");
        for v in [25.0, 64.0, 100.0, 127.0] {
            row(
                &format!("Pipe vel {v}"),
                &voice_note(ModalProfileId::Pipe, 60, v, d, true),
            );
        }
        row(
            "Pipe vel 100, no governor",
            &voice_note(ModalProfileId::Pipe, 60, 100.0, d, false),
        );
        row(
            "Pipe vel 127, no governor",
            &voice_note(ModalProfileId::Pipe, 60, 127.0, d, false),
        );
        let flesh = VoiceControls {
            flesh_stiffness: 0.8,
            ..d
        };
        row(
            "Pipe vel 100, Flesh 0.8",
            &voice_note(ModalProfileId::Pipe, 60, 100.0, flesh, true),
        );
        let damp = VoiceControls {
            res_damping: 1.0,
            ..d
        };
        row(
            "Pipe vel 100, Damping 1",
            &voice_note(ModalProfileId::Pipe, 60, 100.0, damp, true),
        );
        for (name, p) in [
            ("I-Beam vel 100", ModalProfileId::IBeam),
            ("Taut Cable vel 100", ModalProfileId::TautCable),
            ("Plate vel 100", ModalProfileId::Plate),
        ] {
            row(name, &voice_note(p, 60, 100.0, d, true));
        }
        println!("plugin output, default patch, held 4 s");
        let preset =
            crate::presets::Preset::from_params("Default", &crate::CorrosionParams::default());
        for (note, vel) in [
            (36u8, 100.0f32),
            (48, 100.0),
            (60, 100.0),
            (60, 127.0),
            (72, 100.0),
        ] {
            let notes = [
                crate::offline::OfflineNote::on(0, note, vel / 127.0),
                crate::offline::OfflineNote::off(4 * RATE as usize, note),
            ];
            let out = crate::offline::render_preset(&preset, &notes, RATE, 4.0);
            let mono: Vec<f32> = out.iter().map(|(l, r)| 0.5 * (l + r)).collect();
            row(&format!("plugin note {note} vel {vel}"), &mono);
        }
        println!("plugin output, C4 vel 100, one control changed");
        let c4 = [
            crate::offline::OfflineNote::on(0, 60, 100.0 / 127.0),
            crate::offline::OfflineNote::off(4 * RATE as usize, 60),
        ];
        let pre = crate::offline::render_preset_pre_limiter(&preset, &c4, RATE, 4.0);
        row(
            "pre-limiter",
            &pre.iter().map(|(l, r)| 0.5 * (l + r)).collect::<Vec<_>>(),
        );
        for (name, values) in [
            ("Body 0", vec![("body", 0.0f32)]),
            ("Output -12 dB", vec![("output", 0.2512)]),
            ("Output -24 dB", vec![("output", 0.0631)]),
            ("Ceiling 1.0", vec![("analog_ceiling", 1.0)]),
            ("Diode Softness 0", vec![("diode_softness", 0.0)]),
            ("Damping 1", vec![("res_damping", 1.0)]),
            ("Rust 0.3", vec![("rust", 0.3)]),
            ("Sludge 0.3", vec![("sludge", 0.3)]),
            (
                "Plate",
                vec![("object", crate::Object::Plate.to_int() as f32)],
            ),
            ("Quality Render", vec![("quality_mode", 3.0)]),
            ("Body 1.0", vec![("body", 1.0)]),
            ("Body 0.5", vec![("body", 0.5)]),
        ] {
            let p = crate::guide::clip_plan::with_values(&preset, &values);
            let out = crate::offline::render_preset(&p, &c4, RATE, 4.0);
            row(
                name,
                &out.iter().map(|(l, r)| 0.5 * (l + r)).collect::<Vec<_>>(),
            );
        }
        // The body's own output on the dry note (Body 0 render as its
        // input): how often its ±1 clamp holds, per 0.5 s.
        let dry = crate::guide::clip_plan::with_values(&preset, &[("body", 0.0)]);
        let input = crate::offline::render_preset_pre_limiter(&dry, &c4, RATE, 4.0);
        let mut body = crate::dsp::FemBodyResonator::new();
        body.set_sample_rate(RATE as f32);
        body.set_parameters(0.5, 0.5);
        let wet: Vec<f32> = input
            .iter()
            .map(|(l, r)| body.process(0.5 * (l + r)))
            .collect();
        let clamped: Vec<String> = wet
            .chunks(RATE as usize / 2)
            .map(|c| {
                format!(
                    "{:5.1}%",
                    100.0 * c.iter().filter(|x| x.abs() >= 1.0).count() as f32 / c.len() as f32
                )
            })
            .collect();
        row("body wet alone (×1)", &wet);
        println!(
            "body output at its ±1 clamp, per 0.5 s: {}",
            clamped.join(" ")
        );
        for scale in [0.3f32, 0.1, 0.03] {
            let mut body = crate::dsp::FemBodyResonator::new();
            body.set_sample_rate(RATE as f32);
            body.set_parameters(0.5, 0.5);
            let wet: Vec<f32> = input
                .iter()
                .map(|(l, r)| body.process(scale * 0.5 * (l + r)))
                .collect();
            let hits = wet.iter().filter(|x| x.abs() >= 1.0).count();
            row(&format!("body wet, input x{scale}"), &wet);
            println!("  clamp hits {hits}");
            let mix: Vec<f32> = input
                .iter()
                .zip(&wet)
                .map(|((l, r), w)| 0.5 * (l + r) + w * 0.524 / scale)
                .collect();
            row(&format!("  dry + wet/{scale} at Body 2.62"), &mix);
        }
        println!("plugin output, Body 0 and Output +20 dB, held 4 s");
        let p = crate::guide::clip_plan::with_values(&preset, &[("body", 0.0), ("output", 10.0)]);
        for (note, vel) in [
            (36u8, 100.0f32),
            (48, 100.0),
            (60, 100.0),
            (72, 100.0),
            (36, 127.0),
            (60, 127.0),
        ] {
            let notes = [
                crate::offline::OfflineNote::on(0, note, vel / 127.0),
                crate::offline::OfflineNote::off(4 * RATE as usize, note),
            ];
            let r = crate::offline::PresetRenderer::new(&p).render(&notes, RATE, 4 * RATE as usize);
            let peak = r
                .pre_limiter
                .iter()
                .map(|(l, r)| l.abs().max(r.abs()))
                .fold(0.0f32, f32::max);
            row(
                &format!("note {note} vel {vel} (peak {peak:.2})"),
                &r.output
                    .iter()
                    .map(|(l, r)| 0.5 * (l + r))
                    .collect::<Vec<_>>(),
            );
        }
    }
}
