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
mod tests;

/// `fix-rust-damage-heat-response`: Rust, Damage and Heat across their whole
/// ranges.
#[cfg(test)]
mod material_transform_tests;

/// `fix-inert-controls` 2.2: Metal Chain's links strike the object audibly,
/// so Chain Mass acts.
#[cfg(test)]
mod metal_chain_tests;

/// `fix-inert-controls` 2.4: the specialty exciters' ADSR release sounds
/// after the note ends.
#[cfg(test)]
mod adsr_release_tests;

/// `scope-gesture-modifiers`: the Gesture Modifiers shape the Hit (AD) and
/// Specialty (ADSR) force envelopes with the MSEG's laws, and leave them
/// bit-identical at the neutral values.
#[cfg(test)]
mod gesture_envelope_tests;

/// `fix-specialty-adsr-release` (C1, N6): the specialty ADSR's Release ramps
/// from the level at note-off, so every released note ends.
#[cfg(test)]
mod specialty_envelope_tests;

/// `fix-inert-controls` 2.2: the contact exciters' own controls shape the
/// strike.
#[cfg(test)]
mod contact_control_tests;

/// `m17-decorrelate-damage-rattle`: the stereo path's rattle is independent
/// noise per channel at the shared rattle's level.
#[cfg(test)]
mod damage_rattle_tests;

/// `default-patch-decay`: what the default patch's note does over time.
#[cfg(test)]
#[path = "default_patch_tests.rs"]
mod default_patch_measurements;
