//! The voice's force envelopes: the AD of the struck exciters, the ADSR of the
//! specialty ones, and the friction MSEG's start and release, all shaped by the
//! Gesture Modifiers. Also `SnapEase`, which eases a friction exciter's push
//! out after note-off.

use super::*;

/// The Felt Mallet's exciter number.
const FELT_MALLET: i32 = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// Simplified envelope used for hit-style exciter families.
pub(super) enum OneShotEnvelopePhase {
    /// Envelope is silent and inactive.
    Idle,
    /// Envelope is rising toward its peak.
    Attack,
    /// Envelope is falling from its peak by itself, key held or not.
    Fall,
    /// The fall is over and the key is still held: below Env Amount 1 the
    /// flat push holds the note here until note-off (a Felt Mallet leaves
    /// at once).
    Rest,
    /// Envelope is falling back to silence after note-off, or after a Felt
    /// Mallet's hit.
    Release,
}

/// The Gesture Modifiers as the Hit and Specialty envelopes read them, fixed
/// at note-on with the MSEG's laws (`scope-gesture-modifiers`). At the
/// neutral values (`NEUTRAL`) every use below is an exact identity, so the
/// envelopes are bit-identical to the ones before the modifiers reached
/// them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct EnvShape {
    /// The level the AD's Attack reaches, `0.5 + 0.5 · Vel To Peak`.
    pub(super) peak: f32,
    /// Vel To Peak itself: how far the ADSR's Attack overshoots Sustain
    /// ([`EnvShape::adsr_peak`]).
    overshoot: f32,
    /// Every stage's time step multiplier, `Global Time · (1 − Vel To Time ·
    /// (1 − vs))` with `vs = 0.5 + 0.5 · velocity`.
    time_scale: f32,
    /// The level's velocity gain, `(1 − Vel To Level) + Vel To Level · vs`.
    pub(super) gain: f32,
    /// Env Amount: the envelope's share against a flat push.
    pub(super) amount: f32,
    /// Curve, bending every segment as `MSEG::apply_curve` does.
    pub(super) curve: f32,
}

impl EnvShape {
    pub(super) const NEUTRAL: Self = Self {
        peak: 1.0,
        overshoot: 1.0,
        time_scale: 1.0,
        gain: 1.0,
        amount: 1.0,
        curve: 0.0,
    };

    /// The MSEG's laws (`configure_envelope`'s Friction arm and `MSEG`),
    /// with the same clamps.
    pub(super) fn new(controls: &VoiceControls, velocity_norm: f32) -> Self {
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
    pub(super) fn bend(&self, level: f32, start: f32, end: f32) -> f32 {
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
    pub(super) fn shaped(&self, envelope: f32, gate: f32) -> f32 {
        self.amount * envelope + (1.0 - self.amount) * gate
    }

    /// The force level: the shaped level times velocity's gain.
    pub(super) fn output(&self, shaped: f32) -> f32 {
        (shaped * self.gain).clamp(0.0, 1.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// ADSR envelope used for specialty exciter families.
pub(super) enum AdsrPhase {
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

/// How long the eased share of the static push takes to let go, in seconds.
const SNAP_EASE_S: f32 = 1.5;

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
pub(super) struct SnapEase {
    /// The force's slow part while held.
    pub(super) slow: f32,
    /// The force envelope at the last held sample.
    held_envelope: f32,
    /// Samples since note-off, and the ease's length (0 = not easing).
    elapsed: u32,
    pub(super) length: u32,
}

impl SnapEase {
    pub(super) fn track(&mut self, force: f32, envelope: f32, smoothing: f32) {
        self.slow += smoothing * (force - self.slow);
        self.held_envelope = envelope;
    }

    /// Start easing `1 − snap²` of the push.
    pub(super) fn release(&mut self, snap: f32, sample_rate: f32) {
        self.slow *= 1.0 - snap * snap;
        self.elapsed = 0;
        self.length = if self.held_envelope > 0.0 {
            (SNAP_EASE_S * sample_rate) as u32
        } else {
            0
        };
    }

    pub(super) fn is_easing(&self) -> bool {
        self.elapsed < self.length
    }

    /// The push to add to a force whose own static part follows `envelope`.
    pub(super) fn push(&mut self, envelope: f32) -> f32 {
        self.elapsed += 1;
        let t = self.elapsed as f32 / self.length as f32;
        let ramp = 0.5 + 0.5 * (std::f32::consts::PI * t).cos();
        self.slow * (ramp - envelope / self.held_envelope).max(0.0)
    }
}

impl Voice {
    pub(super) fn configure_envelope(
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

    pub(super) fn process_force_envelope(&mut self) -> f32 {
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
                // A felt mallet would lean on the object, muting it: it lets
                // go by itself, key held or not (`let-the-felt-mallet-leave`).
                if self.one_shot_phase == OneShotEnvelopePhase::Rest
                    && self.exciter_type == FELT_MALLET
                {
                    self.release_force_envelope();
                }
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

    pub(super) fn release_force_envelope(&mut self) {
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
}
