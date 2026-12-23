//! Multistage envelope generator used by strike, friction, and sustain voices.
//!
//! The voice module drives this envelope at sample rate to shape excitation
//! and release behavior without allocating or consulting host state.

/// 6-Stage Multistage Envelope Generator (MSEG): envelope state and controls
/// for a multi-stage generator.
///
/// Stage order: Onset -> Attack -> Hold -> Decay -> Sustain -> Release
/// Supports looping between stages and curved transitions.
#[derive(Clone, Debug)]
pub struct MSEG {
    // Stage timing (seconds)
    t_onset: f32,
    t_attack: f32,
    t_hold: f32,
    t_decay: f32,
    t_release: f32,

    // Stage levels (0.0 - 1.0)
    l_onset: f32,
    l_peak: f32,
    l_sustain: f32,
    l_end: f32,

    // Curve tensions (0.0 = linear, -1.0 = exponential/log, 1.0 = logarithmic/exp)
    c_onset: f32,
    c_attack: f32,
    c_decay: f32,
    c_release: f32,

    // Looping
    loop_mode: LoopMode,
    loop_start_stage: u8,
    loop_end_stage: u8,

    // Global modifiers
    global_time_scale: f32,
    velocity_to_level: f32,
    velocity_to_time: f32,

    // Runtime state
    gate: bool,
    stage: Stage,
    stage_time: f32,
    current_level: f32,
    /// Level (before velocity) that Release ramps down from: the level the
    /// envelope had when the gate closed, so releasing mid-Attack or
    /// mid-Decay doesn't jump to the sustain level first.
    release_level: f32,
    /// Seconds per sample (`1 / sample rate`), cached by `set_sample_rate`.
    dt: f32,
    velocity_scale: f32,
    env_amount: f32,

    /// Length of the glide a loop restart takes from the current level to
    /// the restart stage's start level, in seconds (`LOOP_RESTART_GLIDE`;
    /// tests set 0 to compare with a jump).
    restart_glide: f32,
    /// Samples left in a running restart glide, its length, and its ends.
    glide_left: u32,
    glide_len: u32,
    glide_from: f32,
    glide_to: f32,
    /// Ping-Pong: the loop region is playing backward.
    loop_backward: bool,

    /// Test-only: Env Amount as the old output gain instead of the blend,
    /// to prove Env Amount 1 renders as before.
    #[cfg(test)]
    legacy_env_gain: bool,

    /// Most stage transitions resolved in a single sample since creation.
    #[cfg(test)]
    peak_transitions: usize,
}

/// How long a loop restart takes to reach the restart stage's start level,
/// in seconds. A jump there was a one-sample step in the force (0.25 at the
/// defaults, every pulse of a Drone note); 2 ms removes it without changing
/// the pulse (chosen by ear, `decide-drone-loop-step`). A duration, so the
/// same in seconds at every rate.
pub(crate) const LOOP_RESTART_GLIDE: f32 = 0.002;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// Individual envelope stages.
pub enum Stage {
    Idle,
    Onset,
    Attack,
    Hold,
    Decay,
    Sustain,
    Release,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// Looping behavior for the sustain/decay region.
pub enum LoopMode {
    Off,
    Forward,
    PingPong,
}

impl MSEG {
    /// Create the default envelope configuration.
    pub fn new() -> Self {
        Self {
            t_onset: 0.01,
            t_attack: 0.05,
            t_hold: 0.02,
            t_decay: 0.3,
            t_release: 0.1,

            l_onset: 0.1,
            l_peak: 1.0,
            l_sustain: 0.5,
            l_end: 0.0,

            c_onset: 0.0,
            c_attack: -0.5,
            c_decay: 0.3,
            c_release: 0.0,

            loop_mode: LoopMode::Off,
            loop_start_stage: 3,
            loop_end_stage: 4,

            global_time_scale: 1.0,
            velocity_to_level: 1.0,
            velocity_to_time: 0.0,

            gate: false,
            stage: Stage::Idle,
            stage_time: 0.0,
            current_level: 0.0,
            release_level: 0.0,
            dt: 1.0 / 48_000.0,
            velocity_scale: 1.0,
            env_amount: 1.0,
            restart_glide: LOOP_RESTART_GLIDE,
            glide_left: 0,
            glide_len: 0,
            glide_from: 0.0,
            glide_to: 0.0,
            loop_backward: false,
            #[cfg(test)]
            legacy_env_gain: false,
            #[cfg(test)]
            peak_transitions: 0,
        }
    }

    /// Configure as a simple AR envelope for hits.
    pub fn hit_envelope(attack_ms: f32, release_ms: f32) -> Self {
        let mut env = Self::new();
        env.t_onset = 0.0;
        env.l_onset = 0.0;
        env.t_attack = attack_ms / 1000.0;
        env.t_hold = 0.0;
        env.t_decay = 0.0;
        env.t_release = release_ms / 1000.0;
        env.l_sustain = 0.0;
        env.loop_mode = LoopMode::Off;
        env
    }

    /// Configure for continuous friction behavior.
    pub fn scrape_envelope() -> Self {
        let mut env = Self::new();
        env.t_onset = 0.005;
        env.t_attack = 0.1;
        env.t_hold = 0.05;
        env.t_decay = 0.2;
        env.loop_mode = LoopMode::Forward;
        env.loop_start_stage = 3;
        env.loop_end_stage = 4;
        env
    }

    /// Configure for tension-rise and snap behavior.
    pub fn tension_rise_envelope() -> Self {
        let mut env = Self::new();
        env.t_onset = 0.0;
        env.t_attack = 0.5;
        env.t_hold = 0.0;
        env.t_decay = 0.1;
        env.l_peak = 0.9;
        env.l_sustain = 0.0;
        env.c_attack = -0.8;
        env
    }

    /// Set the sample rate used for per-sample timing. Stage times stay in
    /// seconds; only the per-sample step changes.
    pub fn set_sample_rate(&mut self, rate: f32) {
        self.dt = 1.0 / rate;
    }

    /// Set stage durations in seconds.
    pub fn set_stage_times(
        &mut self,
        onset: f32,
        attack: f32,
        hold: f32,
        decay: f32,
        release: f32,
    ) {
        self.t_onset = onset.max(0.0);
        self.t_attack = attack.max(0.0);
        self.t_hold = hold.max(0.0);
        self.t_decay = decay.max(0.0);
        self.t_release = release.max(0.0);
    }

    /// Set stage levels in the 0..1 range. `end` is the level Release ramps
    /// to; the envelope reports it for the one sample where Release hands
    /// over to Idle and outputs 0 after that, so a non-zero `end` ends with
    /// a step (voices always use 0).
    pub fn set_stage_levels(&mut self, onset: f32, peak: f32, sustain: f32, end: f32) {
        self.l_onset = onset.clamp(0.0, 1.0);
        self.l_peak = peak.clamp(0.0, 1.0);
        self.l_sustain = sustain.clamp(0.0, 1.0);
        self.l_end = end.clamp(0.0, 1.0);
    }

    /// Set curve tensions for onset, attack, decay, and release.
    pub fn set_curves(&mut self, onset: f32, attack: f32, decay: f32, release: f32) {
        self.c_onset = onset.clamp(-1.0, 1.0);
        self.c_attack = attack.clamp(-1.0, 1.0);
        self.c_decay = decay.clamp(-1.0, 1.0);
        self.c_release = release.clamp(-1.0, 1.0);
    }

    /// Whether a non-empty loop region is set, i.e. the envelope will
    /// actually loop while the gate is held. Used by tests to verify
    /// Drone-mode wiring.
    pub fn is_loop_enabled(&self) -> bool {
        self.loop_region().is_some()
    }

    /// Set looping behavior and loop bounds.
    pub fn set_loop(&mut self, mode: LoopMode, start_stage: u8, end_stage: u8) {
        self.loop_mode = mode;
        self.loop_start_stage = start_stage.clamp(1, 4);
        self.loop_end_stage = end_stage.clamp(1, 4);
    }

    /// Set how velocity affects level and time.
    pub fn set_velocity_response(&mut self, to_level: f32, to_time: f32) {
        self.velocity_to_level = to_level.clamp(0.0, 1.0);
        self.velocity_to_time = to_time.clamp(0.0, 1.0);
    }

    /// Set the global time scale.
    pub fn set_global_time_scale(&mut self, scale: f32) {
        self.global_time_scale = scale.clamp(0.1, 10.0);
    }

    /// Trigger the envelope with a normalized velocity.
    pub fn trigger(&mut self, velocity: f32) {
        self.gate = true;
        self.stage = Stage::Onset;
        self.stage_time = 0.0;
        self.velocity_scale = 0.5 + velocity * 0.5;
        self.current_level = 0.0;
        self.glide_left = 0;
        self.loop_backward = false;
    }

    /// Enter the release stage if the envelope is active.
    pub fn release(&mut self) {
        self.gate = false;
        self.glide_left = 0;
        self.loop_backward = false;
        if self.stage != Stage::Idle && self.stage != Stage::Release {
            // Release ramps from the shaped level, so the blend's flat share
            // fades with the envelope instead of stepping away.
            self.release_level = self.shaped(self.current_level);
            self.stage = Stage::Release;
            self.stage_time = 0.0;
        }
    }

    /// Set Env Amount, the envelope's depth: at 1 the output follows the
    /// stages, at 0 it is a flat push (`shaped`).
    pub fn set_env_amount(&mut self, amount: f32) {
        self.env_amount = amount.clamp(0.0, 1.0);
    }

    /// Upper bound on stage transitions resolved in one sample. With
    /// zero-length stages the longest legitimate chain is four (Onset →
    /// Attack → Hold → Decay → Sustain, or the loop start in place of
    /// Sustain; the loop jump happens inside that last transition), so 8
    /// leaves margin. A loop region whose stages all have zero length stops
    /// here instead of spinning.
    const MAX_TRANSITIONS: usize = 8;

    /// Test-only: the restart glide in seconds (0 restores the old jump).
    #[cfg(test)]
    pub(crate) fn set_restart_glide(&mut self, seconds: f32) {
        self.restart_glide = seconds;
    }

    /// Process one sample and return the envelope level.
    pub fn process_sample(&mut self) -> f32 {
        if self.glide_left > 0 {
            return self.glide_sample();
        }
        let dt = self.dt;
        let time_scale =
            self.global_time_scale * (1.0 - self.velocity_to_time * (1.0 - self.velocity_scale));
        let step = dt * time_scale;

        self.stage_time += step;

        // Resolve finished stages iteratively (this used to recurse into
        // `process_sample`, which never terminated for some loop settings —
        // review C2). Each transition starts the new stage at `step` rather
        // than 0, matching the time the recursive version added on every
        // re-entry, so C2 kept the output bit-identical (C4 later changed
        // the velocity gain and the release start level).
        let mut transitions = 0;
        while transitions < Self::MAX_TRANSITIONS && self.stage_finished() {
            if self.stage == Stage::Release {
                self.stage = Stage::Idle;
                self.current_level = self.l_end;
                return self.velocity_scaled(self.current_level);
            }
            self.advance_stage();
            self.stage_time = step;
            transitions += 1;
            if self.glide_left > 0 {
                // A loop restart glides to the restart stage's start level;
                // the stage runs from 0 once the glide is over.
                self.stage_time = 0.0;
                return self.glide_sample();
            }
        }
        #[cfg(test)]
        {
            self.peak_transitions = self.peak_transitions.max(transitions);
        }

        let (target_level, stage_duration, curve) = match self.stage {
            Stage::Idle => {
                self.current_level = 0.0;
                return 0.0;
            }
            Stage::Onset => (self.l_onset, self.t_onset, self.c_onset),
            Stage::Attack => (self.l_peak, self.t_attack, self.c_attack),
            Stage::Hold => (self.l_peak, self.t_hold, 0.0),
            Stage::Decay => (self.l_sustain, self.t_decay, self.c_decay),
            Stage::Sustain => (self.l_sustain, 1.0, 0.0),
            Stage::Release => (self.l_end, self.t_release, self.c_release),
        };

        let mut progress = (self.stage_time / stage_duration).clamp(0.0, 1.0);
        if self.loop_backward {
            // Ping-Pong's way back: the stage mirrored in time, from its end
            // level to its start level.
            progress = 1.0 - progress;
        }
        let curved_progress = Self::apply_curve(progress, curve);

        let start_level = match self.stage {
            Stage::Onset => 0.0,
            Stage::Attack => self.l_onset,
            Stage::Hold => self.l_peak,
            Stage::Decay => self.l_peak,
            Stage::Sustain => self.l_sustain,
            Stage::Release => self.release_level,
            _ => 0.0,
        };

        self.current_level = start_level + (target_level - start_level) * curved_progress;

        self.velocity_scaled(self.current_level)
    }

    /// One sample of a restart glide: linear from `glide_from` to
    /// `glide_to` over `glide_len` samples.
    fn glide_sample(&mut self) -> f32 {
        self.glide_left -= 1;
        let t = 1.0 - self.glide_left as f32 / self.glide_len as f32;
        self.current_level = self.glide_from + (self.glide_to - self.glide_from) * t;
        self.velocity_scaled(self.current_level)
    }

    /// The level stage `stage` starts from.
    fn stage_start_level(&self, stage: Stage) -> f32 {
        match stage {
            Stage::Onset | Stage::Idle => 0.0,
            Stage::Attack => self.l_onset,
            Stage::Hold | Stage::Decay => self.l_peak,
            Stage::Sustain => self.l_sustain,
            Stage::Release => self.release_level,
        }
    }

    /// Shape `level` by Env Amount, then apply velocity as a pure gain:
    /// `shaped · ((1 − vtl) + vtl · velocity_scale)`.
    ///
    /// At Env Amount 1 a zero level stays silent at any velocity. The
    /// previous velocity formula, `0.5 + (level − 0.5)·velocity_scale·vtl +
    /// level·(1 − vtl)`, left a floor under low-velocity notes and stepped
    /// to 0 when Release ended (review C4). Release and Idle use `level` as
    /// it is: Release ramps from the shaped level stored at note-off.
    fn velocity_scaled(&self, level: f32) -> f32 {
        let gain = (1.0 - self.velocity_to_level) + self.velocity_to_level * self.velocity_scale;
        #[cfg(test)]
        if self.legacy_env_gain {
            return (level * gain).clamp(0.0, 1.0) * self.env_amount;
        }
        let shaped = match self.stage {
            Stage::Release | Stage::Idle => level,
            _ => self.shaped(level),
        };
        (shaped * gain).clamp(0.0, 1.0)
    }

    /// Env Amount's blend of a stage level with a flat gate: the envelope at
    /// Env Amount 1 (exactly `level`), a steady push at 0.
    fn shaped(&self, level: f32) -> f32 {
        #[cfg(test)]
        if self.legacy_env_gain {
            return level;
        }
        let a = self.env_amount;
        a * level + (1.0 - a) * self.flat_gate()
    }

    /// The flat gate Env Amount blends toward: it rises with the Onset stage
    /// (so a flat push doesn't start with a step), then stays at 1 while the
    /// key is held.
    fn flat_gate(&self) -> f32 {
        match self.stage {
            Stage::Idle => 0.0,
            Stage::Onset if self.t_onset > 0.0 => (self.stage_time / self.t_onset).clamp(0.0, 1.0),
            _ => 1.0,
        }
    }

    /// Whether the current stage has run its course and should hand over.
    fn stage_finished(&self) -> bool {
        match self.stage {
            Stage::Idle => false,
            Stage::Onset => self.t_onset <= 0.0 || self.stage_time >= self.t_onset,
            Stage::Attack => self.stage_time >= self.t_attack,
            Stage::Hold => self.stage_time >= self.t_hold,
            Stage::Decay => self.stage_time >= self.t_decay,
            Stage::Sustain => !self.gate,
            Stage::Release => self.stage_time >= self.t_release,
        }
    }

    fn advance_stage(&mut self) {
        self.stage_time = 0.0;
        if self.loop_mode == LoopMode::PingPong && self.gate {
            if let Some((start, end)) = self.loop_region() {
                if self.loop_backward {
                    // Walk back to the start stage, then turn forward and
                    // play it again; each turn meets the level it left.
                    if self.stage == start {
                        self.loop_backward = false;
                    } else {
                        self.stage = Self::previous_stage(self.stage);
                    }
                    return;
                }
                if Self::next_stage(self.stage) == end {
                    // Reaching the end stage turns back into the last stage.
                    self.loop_backward = true;
                    return;
                }
            }
        }
        let next = match self.stage {
            Stage::Onset => Stage::Attack,
            Stage::Attack => Stage::Hold,
            Stage::Hold => Stage::Decay,
            Stage::Decay | Stage::Sustain => {
                if self.gate {
                    Stage::Sustain
                } else {
                    Stage::Release
                }
            }
            Stage::Release | Stage::Idle => Stage::Idle,
        };
        if next == Stage::Release {
            self.release_level = self.current_level;
        }
        // Reaching the loop end stage with the gate held restarts the loop.
        self.stage = match self.loop_region() {
            Some((start, end)) if self.gate && next == end => {
                let to = self.stage_start_level(start);
                let len = (self.restart_glide / self.dt).round() as u32;
                if len > 0 && to != self.current_level {
                    self.glide_from = self.current_level;
                    self.glide_to = to;
                    self.glide_len = len;
                    self.glide_left = len;
                }
                start
            }
            _ => next,
        };
    }

    /// The active loop as `(start, end)` stages, or `None` when looping is off
    /// or the region is empty (start at or after end). Stage indices follow
    /// the host params: 1 Attack, 2 Hold, 3 Decay, 4 Sustain; Onset (0) and
    /// Release (5) are never looped and clamp into that range.
    fn loop_region(&self) -> Option<(Stage, Stage)> {
        let (start, end) = match self.loop_mode {
            LoopMode::Off => return None,
            LoopMode::Forward | LoopMode::PingPong => (
                self.loop_start_stage.clamp(1, 4),
                self.loop_end_stage.clamp(1, 4),
            ),
        };
        (start < end).then(|| (Self::loop_stage(start), Self::loop_stage(end)))
    }

    /// The stage after `stage` while the gate is held (Decay hands over to
    /// Sustain).
    fn next_stage(stage: Stage) -> Stage {
        match stage {
            Stage::Onset => Stage::Attack,
            Stage::Attack => Stage::Hold,
            Stage::Hold => Stage::Decay,
            Stage::Decay | Stage::Sustain => Stage::Sustain,
            Stage::Release | Stage::Idle => Stage::Idle,
        }
    }

    /// The stage before `stage` inside a loop region (Attack is the first
    /// stage a region can hold).
    fn previous_stage(stage: Stage) -> Stage {
        match stage {
            Stage::Hold => Stage::Attack,
            Stage::Decay => Stage::Hold,
            Stage::Sustain => Stage::Decay,
            other => other,
        }
    }

    fn loop_stage(index: u8) -> Stage {
        match index {
            1 => Stage::Attack,
            2 => Stage::Hold,
            3 => Stage::Decay,
            _ => Stage::Sustain,
        }
    }

    /// Apply a curve tension to linear progress. Shared with the Hit and
    /// Specialty envelopes, which Curve bends the same way
    /// (`scope-gesture-modifiers`).
    pub(crate) fn apply_curve(t: f32, curve: f32) -> f32 {
        if curve.abs() < 0.001 {
            return t;
        }

        if curve < 0.0 {
            let exponent = 1.0 + curve.abs();
            t.powf(exponent)
        } else {
            let exponent = 1.0 + curve;
            1.0 - (1.0 - t).powf(exponent)
        }
    }

    /// Return whether the envelope is active.
    pub fn is_active(&self) -> bool {
        self.stage != Stage::Idle
    }

    /// Return the current stage.
    pub fn stage(&self) -> Stage {
        self.stage
    }

    /// Return the current level.
    pub fn current_level(&self) -> f32 {
        self.current_level
    }
}

impl Default for MSEG {
    /// Construct the default envelope.
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// FNV-1a over the bit patterns of `held` seconds of gated output followed
    /// by `released` seconds after `release()`, at 48 kHz.
    fn output_hash(mut mseg: MSEG, velocity: f32, held: f32, released: f32) -> u64 {
        let sr = 48_000.0;
        mseg.set_sample_rate(sr);
        mseg.trigger(velocity);
        let mut hash = 0xcbf2_9ce4_8422_2325_u64;
        let mut feed = |x: f32| {
            for byte in x.to_bits().to_le_bytes() {
                hash ^= byte as u64;
                hash = hash.wrapping_mul(0x0100_0000_01b3);
            }
        };
        for _ in 0..(held * sr) as usize {
            feed(mseg.process_sample());
        }
        mseg.release();
        for _ in 0..(released * sr) as usize {
            feed(mseg.process_sample());
        }
        hash
    }

    fn configured(mode: LoopMode, start: u8, end: u8) -> MSEG {
        let mut mseg = MSEG::new();
        mseg.set_loop(mode, start, end);
        mseg
    }

    /// Golden output for loop Off, the default/Drone Forward 3 → 4 loop,
    /// `scrape_envelope()` and PingPong. First captured from the recursive
    /// implementation before the C2 fix (loop timing must not drift), then
    /// re-captured for C4, when velocity became a pure gain: below full
    /// velocity the old floor is gone, and at full velocity the only change
    /// is f32 rounding (see `full_velocity_matches_previous_formula`).
    /// Re-captured again when Release started ramping from the current level
    /// instead of the sustain level: only the looping cases changed, since
    /// they release mid-Decay; loop Off releases from Sustain and kept its
    /// hash. Re-captured for `decide-drone-loop-step`, when a loop restart
    /// started gliding to the peak over `LOOP_RESTART_GLIDE` (2 ms) instead
    /// of jumping: every looping case changed (the scrape envelope loops
    /// too); loop Off kept its hash. Re-captured for `mseg-pingpong-loop`,
    /// when Ping-Pong started playing its region forward and backward: only
    /// the `pingpong` row changed (the Off, Forward and scrape rows prove the
    /// other modes are untouched).
    ///
    /// Linux only: `powf` comes from the platform's libm, and Windows and
    /// macOS round it differently (`extend-ci-windows-linux-macos`, CI
    /// 2026-11-10). gnu and musl agree.
    #[test]
    #[cfg_attr(
        not(target_os = "linux"),
        ignore = "output hash depends on the platform libm; checked on Linux"
    )]
    fn loop_output_matches_golden() {
        let cases = [
            ("off", configured(LoopMode::Off, 3, 4), 0.8),
            ("forward 3->4", configured(LoopMode::Forward, 3, 4), 0.8),
            (
                "forward 3->4 v=0.3",
                configured(LoopMode::Forward, 3, 4),
                0.3,
            ),
            ("scrape", MSEG::scrape_envelope(), 1.0),
            ("pingpong", configured(LoopMode::PingPong, 3, 4), 0.8),
        ];
        let golden = [
            0x6545_734c_fe98_dcb4_u64,
            0xabbc_8e4a_20c9_eaa9,
            0xbfd9_63fc_3663_580e,
            0x46e6_69a5_9149_01a0,
            0xd8d3_a371_45de_7846,
        ];
        for ((name, mseg, velocity), expected) in cases.into_iter().zip(golden) {
            assert_eq!(
                output_hash(mseg, velocity, 3.0, 1.0),
                expected,
                "{name}: output changed"
            );
        }
    }

    /// Regression for review C2: loop start = Sustain used to recurse forever
    /// in `process_sample()`. Debug builds overflow the stack; optimized
    /// builds turn the tail call into an endless loop that hangs the audio
    /// thread. Run on a small stack with a deadline so either form fails.
    #[test]
    fn loop_start_at_sustain_does_not_recurse() {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::Builder::new()
            .stack_size(64 * 1024)
            .spawn(move || {
                let mut mseg = configured(LoopMode::Forward, 4, 4);
                mseg.set_sample_rate(48_000.0);
                mseg.trigger(1.0);
                let finite = (0..96_000)
                    .map(|_| mseg.process_sample())
                    .all(|x| x.is_finite());
                let _ = tx.send(finite);
            })
            .expect("spawn test thread");
        let finite = rx
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("envelope did not finish 2 s of audio within 10 s (hang or crash)");
        assert!(finite);
    }

    fn triggered(mode: LoopMode, start: u8, end: u8) -> MSEG {
        let mut mseg = configured(mode, start, end);
        mseg.set_sample_rate(48_000.0);
        mseg.trigger(1.0);
        mseg
    }

    /// Triggers `mseg` at 48 kHz and runs it past onset+attack+hold+decay
    /// (0.38 s at default times) into sustain.
    fn held_into_sustain(mut mseg: MSEG, velocity: f32) -> MSEG {
        mseg.set_sample_rate(48_000.0);
        mseg.trigger(velocity);
        for _ in 0..24_000 {
            mseg.process_sample();
        }
        assert_eq!(mseg.stage(), Stage::Sustain);
        mseg
    }

    /// At full velocity with `velocity_to_level = 1` (every factory preset),
    /// the pre-C4 formula `0.5 + (level − 0.5)·velocity_scale` equals `level`
    /// up to f32 rounding. Pin that the new gain keeps full-velocity output
    /// within 1e-7 of it (measured max difference: 1.5e-8).
    #[test]
    fn full_velocity_matches_previous_formula() {
        let mut mseg = MSEG::scrape_envelope();
        mseg.set_sample_rate(48_000.0);
        mseg.trigger(1.0);
        for i in 0..192_000 {
            if i == 144_000 {
                mseg.release();
            }
            let new = mseg.process_sample();
            if mseg.stage() == Stage::Idle {
                assert_eq!(new, 0.0);
                continue;
            }
            let level = mseg.current_level();
            let previous =
                (0.5 + (level - 0.5) * mseg.velocity_scale).clamp(0.0, 1.0) * mseg.env_amount;
            assert!(
                (new - previous).abs() <= 1e-7,
                "sample {i}: {new} vs previous formula {previous}"
            );
        }
    }

    #[test]
    fn zero_level_is_silence_at_low_velocity() {
        // Regression for review C4: the old velocity formula put a
        // 0.5·(1 − velocity_scale) floor under a zero stage level.
        let mut mseg = MSEG::new();
        mseg.set_stage_levels(0.1, 1.0, 0.0, 0.0);
        let mut mseg = held_into_sustain(mseg, 0.0);
        for _ in 0..4_800 {
            assert_eq!(mseg.process_sample(), 0.0);
        }
    }

    /// At velocity 1.0 the gain is exactly 1 for any `velocity_to_level`,
    /// so after Onset the held output is `env_amount · level + (1 −
    /// env_amount)`, and Release ramps the level from there.
    #[test]
    fn full_velocity_gives_the_stage_level() {
        for vtl in [0.0, 0.3, 0.7, 1.0] {
            let mut mseg = MSEG::scrape_envelope();
            mseg.set_velocity_response(vtl, 0.0);
            mseg.set_env_amount(0.8);
            mseg.set_sample_rate(48_000.0);
            mseg.trigger(1.0);
            for i in 0..96_000 {
                if i == 72_000 {
                    mseg.release();
                }
                let out = mseg.process_sample();
                let level = mseg.current_level();
                let expected = match mseg.stage() {
                    Stage::Onset => continue,
                    Stage::Idle => 0.0,
                    Stage::Release => level,
                    _ => 0.8 * level + (1.0 - 0.8),
                };
                assert_eq!(out, expected, "vtl {vtl}, sample {i}");
            }
        }
    }

    /// "Flat share at zero level": with a zero sustain level, the held
    /// output is the flat share `1 − env_amount`.
    #[test]
    fn flat_share_at_zero_level() {
        let mut mseg = MSEG::new();
        mseg.set_stage_levels(0.1, 1.0, 0.0, 0.0);
        mseg.set_velocity_response(0.0, 0.0);
        mseg.set_env_amount(0.25);
        let mut mseg = held_into_sustain(mseg, 0.3);
        for _ in 0..4_800 {
            assert_eq!(mseg.process_sample(), 0.75);
        }
    }

    /// "Env Amount 0 plays a flat push": the held output rises with Onset,
    /// stays at the velocity gain, and fades over Release without a step.
    #[test]
    fn env_amount_zero_is_a_flat_push() {
        let mut mseg = MSEG::new();
        mseg.set_velocity_response(0.0, 0.0);
        mseg.set_env_amount(0.0);
        mseg.set_sample_rate(48_000.0);
        mseg.trigger(0.8);
        let mut prev = 0.0f32;
        for i in 0..96_000 {
            let x = mseg.process_sample();
            if mseg.stage() == Stage::Onset {
                assert!(x >= prev && x <= 1.0, "onset sample {i}: {x}");
            } else {
                assert_eq!(x, 1.0, "held sample {i} in {:?}", mseg.stage());
            }
            prev = x;
        }
        mseg.release();
        let mut largest = 0.0f32;
        let mut samples = 0;
        while mseg.is_active() {
            let x = mseg.process_sample();
            largest = largest.max((x - prev).abs());
            prev = x;
            samples += 1;
            assert!(samples <= 4_800 + 512, "still {:?}", mseg.stage());
        }
        assert_eq!(prev, 0.0);
        assert!(largest <= 1.0 / 4_800.0 * 1.01, "release step {largest}");
    }

    /// Decision 2: at Env Amount 1 the blend renders exactly as the old
    /// gain, for every loop mode, start and end, held and released.
    #[test]
    fn env_amount_one_matches_the_gain_law() {
        for mode in [LoopMode::Off, LoopMode::Forward, LoopMode::PingPong] {
            for start in 0..=5 {
                for end in 0..=5 {
                    let run = |legacy: bool| {
                        let mut m = configured(mode, start, end);
                        m.legacy_env_gain = legacy;
                        m.set_env_amount(1.0);
                        m.set_sample_rate(48_000.0);
                        m.trigger(0.7);
                        (0..72_000)
                            .map(|i| {
                                if i == 48_000 {
                                    m.release();
                                }
                                m.process_sample().to_bits()
                            })
                            .collect::<Vec<_>>()
                    };
                    assert!(run(false) == run(true), "{mode:?} {start}->{end}");
                }
            }
        }
    }

    #[test]
    fn velocity_to_level_off_adds_no_offset() {
        for velocity in [0.0, 0.5, 1.0] {
            let mut mseg = MSEG::new();
            mseg.set_velocity_response(0.0, 0.0);
            let mut mseg = held_into_sustain(mseg, velocity);
            assert_eq!(mseg.process_sample(), 0.5, "velocity {velocity}");
        }
    }

    #[test]
    fn velocity_scales_level_multiplicatively() {
        // velocity_scale = 0.5 + v/2, so full level at velocity 0 is half.
        let mut mseg = MSEG::new();
        mseg.set_stage_levels(0.1, 1.0, 1.0, 0.0);
        let mut mseg = held_into_sustain(mseg, 0.0);
        assert_eq!(mseg.process_sample(), 0.5);
        // Env Amount blends before the velocity gain: (0.8·0.5 + 0.2)·0.5.
        let mut mseg = MSEG::new();
        mseg.set_stage_levels(0.1, 1.0, 0.5, 0.0);
        mseg.set_env_amount(0.8);
        let mut mseg = held_into_sustain(mseg, 0.0);
        assert!((mseg.process_sample() - 0.3).abs() < 1e-7);
    }

    #[test]
    fn release_reaches_idle_without_a_step() {
        let mut mseg = held_into_sustain(MSEG::new(), 0.3);
        mseg.release();
        let mut previous: Option<f32> = None;
        let mut largest_release_step = 0.0_f32;
        let mut final_step = None;
        for _ in 0..48_000 {
            let x = mseg.process_sample();
            if let Some(p) = previous {
                let step = (x - p).abs();
                if mseg.is_active() {
                    largest_release_step = largest_release_step.max(step);
                } else {
                    final_step = Some(step);
                    break;
                }
            }
            previous = Some(x);
        }
        let final_step = final_step.expect("envelope never went idle");
        assert!(
            final_step <= largest_release_step,
            "release ended with a {final_step} step (largest in-release step {largest_release_step})"
        );
        assert_eq!(previous.map(|_| mseg.process_sample()), Some(0.0));
    }

    /// Releasing before Sustain ramps down from the level the envelope had,
    /// instead of jumping to the sustain level first.
    #[test]
    fn release_starts_from_the_current_level() {
        // (stage to release in, samples to run first): default times are
        // onset 10 ms, attack 50 ms, hold 20 ms, decay 300 ms.
        for (stage, samples) in [(Stage::Attack, 1_200), (Stage::Decay, 6_000)] {
            let mut mseg = MSEG::new();
            mseg.set_stage_levels(0.1, 1.0, 0.05, 0.0);
            mseg.set_sample_rate(48_000.0);
            mseg.trigger(1.0);
            let mut last = 0.0;
            let mut largest_step = 0.0_f32;
            for _ in 0..samples {
                let x = mseg.process_sample();
                largest_step = largest_step.max((x - last).abs());
                last = x;
            }
            assert_eq!(mseg.stage(), stage);
            assert!(
                last > 0.2,
                "{stage:?}: level {last} too close to sustain to test"
            );
            mseg.release();
            let first = mseg.process_sample();
            assert!(
                (first - last).abs() <= largest_step,
                "{stage:?}: release jumped {last} -> {first} (largest earlier step {largest_step})"
            );
        }
    }

    #[test]
    fn custom_loop_end_restarts_before_decay() {
        let mut mseg = triggered(LoopMode::Forward, 1, 3);
        let mut restarts = 0;
        let mut previous = mseg.stage();
        for i in 0..96_000 {
            mseg.process_sample();
            assert!(
                !matches!(mseg.stage(), Stage::Decay | Stage::Sustain),
                "entered {:?} at sample {i} with a 1 -> 3 loop held",
                mseg.stage()
            );
            if previous == Stage::Hold && mseg.stage() == Stage::Attack {
                restarts += 1;
            }
            previous = mseg.stage();
        }
        // Attack + hold = 70 ms at default times: ~28 restarts in 2 s.
        assert!(
            restarts >= 2,
            "only {restarts} Hold -> Attack restarts in 2 s"
        );
    }

    #[test]
    fn empty_loop_region_holds_sustain() {
        let mut mseg = triggered(LoopMode::Forward, 4, 4);
        // Onset + attack + hold + decay ≈ 0.38 s at default times.
        for _ in 0..24_000 {
            mseg.process_sample();
        }
        assert_eq!(mseg.stage(), Stage::Sustain);
        let level = mseg.process_sample();
        for _ in 0..48_000 {
            assert_eq!(mseg.process_sample(), level, "sustain level drifted");
            assert_eq!(mseg.stage(), Stage::Sustain);
        }
    }

    #[test]
    fn start_after_end_matches_loop_off() {
        assert_eq!(
            output_hash(configured(LoopMode::Forward, 3, 1), 0.8, 3.0, 1.0),
            output_hash(configured(LoopMode::Off, 3, 1), 0.8, 3.0, 1.0),
        );
    }

    #[test]
    fn release_exits_running_loop() {
        let mut mseg = triggered(LoopMode::Forward, 3, 4);
        for _ in 0..48_000 {
            mseg.process_sample();
        }
        assert!(matches!(mseg.stage(), Stage::Decay | Stage::Sustain));
        mseg.release();
        assert_eq!(mseg.stage(), Stage::Release);
        // Default release is 0.1 s; allow one 512-sample buffer on top.
        for _ in 0..(4_800 + 512) {
            mseg.process_sample();
        }
        assert!(!mseg.is_active(), "still {:?} after release", mseg.stage());
    }

    /// Every mode × start × end (with normal and zero-length stages) stays in
    /// [0, 1] and reaches Idle after release. Runs on a thread with a
    /// deadline: in release builds a recursion regression hangs instead of
    /// overflowing, and the deadline turns that into a failure.
    #[test]
    fn every_loop_configuration_is_bounded() {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let result = std::panic::catch_unwind(|| {
                for mode in [LoopMode::Off, LoopMode::Forward, LoopMode::PingPong] {
                    for start in 0..=5 {
                        for end in 0..=5 {
                            for zero in [false, true] {
                                let mut mseg = configured(mode, start, end);
                                if zero {
                                    mseg.set_stage_times(0.0, 0.0, 0.0, 0.0, 0.0);
                                }
                                mseg.set_sample_rate(48_000.0);
                                mseg.trigger(1.0);
                                let name = format!("{mode:?} {start}->{end} zero_times={zero}");
                                for i in 0..96_000 {
                                    if i == 48_000 {
                                        mseg.release();
                                    }
                                    let x = mseg.process_sample();
                                    assert!((0.0..=1.0).contains(&x), "{name}: sample {i} = {x}");
                                }
                                assert!(!mseg.is_active(), "{name}: still {:?}", mseg.stage());
                            }
                        }
                    }
                }
            });
            let _ = tx.send(result.is_ok());
        });
        let ok = rx
            .recv_timeout(std::time::Duration::from_secs(60))
            .expect("loop sweep did not finish within 60 s (hang)");
        assert!(ok, "loop sweep failed (see panic above)");
    }

    #[test]
    fn default_and_drone_loops_never_hit_transition_cap() {
        for mut mseg in [
            configured(LoopMode::Off, 3, 4),
            configured(LoopMode::Forward, 3, 4),
            MSEG::scrape_envelope(),
        ] {
            mseg.set_sample_rate(48_000.0);
            mseg.trigger(1.0);
            for i in 0..144_000 {
                if i == 96_000 {
                    mseg.release();
                }
                mseg.process_sample();
            }
            assert!(
                mseg.peak_transitions < MSEG::MAX_TRANSITIONS,
                "hit the transition cap ({} transitions)",
                mseg.peak_transitions
            );
        }
    }

    /// Largest one-sample change and the longest run of rising samples
    /// between `from` and `to` (in samples) of `mseg`'s output.
    fn step_and_rise(mseg: &mut MSEG, from: usize, to: usize) -> (f32, usize) {
        let (mut prev, mut step, mut run, mut longest) = (0.0f32, 0.0f32, 0usize, 0usize);
        for i in 0..to {
            let x = mseg.process_sample();
            if i > from {
                step = step.max((x - prev).abs());
                if x > prev {
                    run += 1;
                    longest = longest.max(run);
                } else {
                    run = 0;
                }
            }
            prev = x;
        }
        (step, longest)
    }

    /// "A loop restart has no step": the default Forward 3 → 4 loop returns
    /// from the sustain level to the peak over the glide, never in one
    /// sample.
    #[test]
    fn loop_restart_glides_to_the_peak() {
        let mut mseg = configured(LoopMode::Forward, 3, 4);
        mseg.set_sample_rate(48_000.0);
        mseg.trigger(1.0);
        let (step, rise) = step_and_rise(&mut mseg, 24_000, 144_000);
        let len = (LOOP_RESTART_GLIDE * 48_000.0).round() as usize;
        assert!(
            (96..=960).contains(&rise),
            "the return to the peak took {rise} samples (2–20 ms is 96–960)"
        );
        assert_eq!(rise, len, "the rise is the glide");
        let bound = (1.0 - 0.5) / len as f32 * 1.0001;
        assert!(step <= bound, "largest step {step} (bound {bound})");
    }

    #[test]
    fn the_restart_glide_lasts_the_same_time_at_every_rate() {
        for rate in [44_100.0f32, 48_000.0, 96_000.0, 192_000.0] {
            let mut mseg = configured(LoopMode::Forward, 3, 4);
            mseg.set_sample_rate(rate);
            mseg.trigger(1.0);
            let (_, rise) = step_and_rise(&mut mseg, (rate * 0.5) as usize, (rate * 2.0) as usize);
            let expected = (LOOP_RESTART_GLIDE * rate).round() as usize;
            assert_eq!(rise, expected, "{rate} Hz");
        }
    }

    /// "Release during a glide": Release starts where the glide is, with no
    /// step, and the envelope still ends on time.
    #[test]
    fn release_during_a_glide_starts_from_the_glide_level() {
        let mut mseg = configured(LoopMode::Forward, 3, 4);
        mseg.set_sample_rate(48_000.0);
        mseg.trigger(1.0);
        let mut prev = 0.0;
        for _ in 0..96_000 {
            prev = mseg.process_sample();
        }
        // Run to the middle of the next restart glide.
        let mut guard = 0;
        while !(mseg.glide_left > 0 && mseg.glide_left <= mseg.glide_len / 2) {
            prev = mseg.process_sample();
            guard += 1;
            assert!(guard < 96_000, "no restart glide within 2 s");
        }
        let level = mseg.current_level();
        assert!(level > 0.5 && level < 1.0, "mid-glide level {level}");
        mseg.release();
        let after = mseg.process_sample();
        assert!(
            (after - prev).abs() < 0.01,
            "release stepped from {prev} to {after}"
        );
        // Release time 0.1 s plus one 512-sample buffer.
        for _ in 0..(4_800 + 512) {
            mseg.process_sample();
        }
        assert!(!mseg.is_active(), "still {:?}", mseg.stage());
    }

    /// "Loops without a level change": a restart whose start level is the
    /// current level renders exactly as a jump did.
    #[test]
    fn a_restart_without_a_level_change_is_unchanged() {
        let flat = || {
            let mut m = configured(LoopMode::Forward, 3, 4);
            m.set_stage_levels(0.1, 0.6, 0.6, 0.0);
            m
        };
        let mut jump = flat();
        jump.set_restart_glide(0.0);
        assert_eq!(
            output_hash(flat(), 0.8, 3.0, 1.0),
            output_hash(jump, 0.8, 3.0, 1.0)
        );
    }

    /// Largest one-sample change of `mseg` from sample `from` to `to`.
    fn largest_step(mseg: &mut MSEG, from: usize, to: usize) -> f32 {
        let mut prev = 0.0f32;
        let mut step = 0.0f32;
        for i in 0..to {
            let x = mseg.process_sample();
            if i > from {
                step = step.max((x - prev).abs());
            }
            prev = x;
        }
        step
    }

    /// Ping-Pong 3 → 4 with peak 1, sustain 0.5 and a linear 0.3 s Decay.
    fn linear_pingpong(start: u8, end: u8) -> MSEG {
        let mut m = configured(LoopMode::PingPong, start, end);
        m.set_stage_levels(0.1, 1.0, 0.5, 0.0);
        m.set_curves(0.0, 0.0, 0.0, 0.0);
        m.set_sample_rate(48_000.0);
        m
    }

    /// "Default Ping-Pong is a triangle": after the first Decay the level
    /// rises 0.5 → 1 over 0.3 s and falls back over 0.3 s, never stepping
    /// more than one sample's slope.
    #[test]
    fn default_pingpong_is_a_triangle() {
        let mut m = linear_pingpong(3, 4);
        m.trigger(1.0);
        let sr = 48_000.0f32;
        // Onset 10 ms, Attack 50 ms, Hold 20 ms: the first Decay starts at
        // 80 ms and ends at 380 ms.
        let env: Vec<f32> = (0..(2.0 * sr) as usize)
            .map(|_| m.process_sample())
            .collect();
        let slope = 0.5 / (0.3 * sr);
        let from = (0.081 * sr) as usize;
        let step = env[from..]
            .windows(2)
            .fold(0.0f32, |a, w| a.max((w[1] - w[0]).abs()));
        assert!(
            step <= slope * 1.01,
            "largest step {step} (one sample's slope {slope})"
        );
        let at = |t: f32| env[(t * sr) as usize];
        for (t, want) in [
            (0.38, 0.5),
            (0.53, 0.75),
            (0.68, 1.0),
            (0.83, 0.75),
            (0.98, 0.5),
            (1.28, 1.0),
            (1.58, 0.5),
        ] {
            assert!(
                (at(t) - want).abs() < 0.01,
                "at {t} s: {} (want {want})",
                at(t)
            );
        }
    }

    /// "Start and End are honoured": 1 → 3 plays Attack, Hold, Hold
    /// backward, Attack backward, Attack, … and never enters Decay or
    /// Sustain while held.
    #[test]
    fn pingpong_honours_start_and_end() {
        let mut m = linear_pingpong(1, 3);
        m.trigger(1.0);
        let mut seen: Vec<(Stage, bool)> = Vec::new();
        for _ in 0..96_000 {
            m.process_sample();
            let now = (m.stage(), m.loop_backward);
            assert!(
                !matches!(now.0, Stage::Decay | Stage::Sustain),
                "entered {:?} while held",
                now.0
            );
            if seen.last() != Some(&now) {
                seen.push(now);
            }
        }
        let expected = [
            (Stage::Onset, false),
            (Stage::Attack, false),
            (Stage::Hold, false),
            (Stage::Hold, true),
            (Stage::Attack, true),
            (Stage::Attack, false),
            (Stage::Hold, false),
            (Stage::Hold, true),
        ];
        assert_eq!(&seen[..expected.len()], &expected, "stage order");
    }

    /// "Ping-Pong differs from Forward": only Forward returns to the peak
    /// through the restart glide.
    #[test]
    fn pingpong_differs_from_forward() {
        let held = 0.8;
        let pingpong = output_hash(configured(LoopMode::PingPong, 3, 4), held, 2.0, 0.5);
        let forward = output_hash(configured(LoopMode::Forward, 3, 4), held, 2.0, 0.5);
        assert_ne!(pingpong, forward);
        let mut p = linear_pingpong(3, 4);
        p.trigger(1.0);
        let mut f = linear_pingpong(3, 4);
        f.set_loop(LoopMode::Forward, 3, 4);
        f.trigger(1.0);
        let (ps, fs) = (
            largest_step(&mut p, 3_900, 96_000),
            largest_step(&mut f, 3_900, 96_000),
        );
        assert!(fs > 20.0 * ps, "Forward {fs} vs Ping-Pong {ps}");
    }

    /// "Degenerate Ping-Pong region": start after end is loop Off.
    #[test]
    fn degenerate_pingpong_matches_loop_off() {
        assert_eq!(
            output_hash(configured(LoopMode::PingPong, 3, 1), 0.8, 2.0, 0.5),
            output_hash(configured(LoopMode::Off, 3, 1), 0.8, 2.0, 0.5)
        );
    }

    /// "Release from a backward stage": Release starts from the current
    /// level and ends on time.
    #[test]
    fn pingpong_releases_from_a_backward_stage() {
        let mut m = linear_pingpong(3, 4);
        m.trigger(1.0);
        let mut prev = 0.0;
        let mut guard = 0;
        // Into the way back, then 0.1 s further.
        while !m.loop_backward {
            prev = m.process_sample();
            guard += 1;
            assert!(guard < 96_000, "never turned back");
        }
        for _ in 0..4_800 {
            prev = m.process_sample();
        }
        assert!(m.loop_backward && m.stage() == Stage::Decay);
        m.release();
        let after = m.process_sample();
        assert!(
            (after - prev).abs() < 0.01,
            "release stepped from {prev} to {after}"
        );
        for _ in 0..(4_800 + 512) {
            m.process_sample();
        }
        assert!(!m.is_active(), "still {:?}", m.stage());
    }

    #[test]
    fn mseg_starts_idle() {
        let mseg = MSEG::new();
        assert!(!mseg.is_active());
        assert_eq!(mseg.stage(), Stage::Idle);
    }

    #[test]
    fn mseg_triggers_to_onset() {
        let mut mseg = MSEG::new();
        mseg.trigger(1.0);
        assert!(mseg.is_active());
        assert_eq!(mseg.stage(), Stage::Onset);
    }

    #[test]
    fn mseg_advances_through_stages() {
        let mut mseg = MSEG::new();
        mseg.set_sample_rate(1000.0);
        mseg.set_stage_times(0.01, 0.01, 0.01, 0.01, 0.01);
        mseg.trigger(1.0);

        let mut stages_seen = vec![];
        for _ in 0..100 {
            stages_seen.push(mseg.stage());
            mseg.process_sample();
        }

        assert!(
            stages_seen.contains(&Stage::Onset),
            "Should see Onset stage"
        );
        assert!(
            stages_seen.contains(&Stage::Attack),
            "Should see Attack stage"
        );
        assert!(stages_seen.contains(&Stage::Hold), "Should see Hold stage");
    }

    /// Stage times are seconds at any rate: at 96 kHz the stages take twice
    /// as many samples as at 48 kHz, and a rate set after creation (the
    /// cached step) is the one used.
    #[test]
    fn mseg_times_its_stages_in_seconds_at_96_khz() {
        fn samples_until_sustain(rate: f32) -> usize {
            let mut mseg = MSEG::new();
            mseg.set_stage_times(0.01, 0.02, 0.01, 0.03, 0.05);
            mseg.set_sample_rate(rate);
            mseg.trigger(1.0);
            (0..rate as usize)
                .position(|_| {
                    mseg.process_sample();
                    mseg.stage() == Stage::Sustain
                })
                .expect("reaches Sustain within a second")
        }
        let at_48k = samples_until_sustain(48_000.0);
        let at_96k = samples_until_sustain(96_000.0);
        // Onset + Attack + Hold + Decay = 70 ms (within a quarter of a
        // millisecond: each stage boundary rounds to a sample).
        assert!((at_48k as f32 / 48_000.0 - 0.07).abs() < 2.5e-4, "{at_48k}");
        assert!((at_96k as f32 / 96_000.0 - 0.07).abs() < 2.5e-4, "{at_96k}");
    }

    #[test]
    fn mseg_reaches_peak() {
        let mut mseg = MSEG::new();
        mseg.set_sample_rate(1000.0);
        mseg.set_stage_times(0.0, 0.01, 0.0, 0.0, 0.01);
        mseg.set_stage_levels(0.0, 1.0, 0.0, 0.0);
        mseg.trigger(1.0);

        let mut max_level: f32 = 0.0;
        for _ in 0..100 {
            let level = mseg.process_sample();
            max_level = max_level.max(level);
        }

        assert!(
            max_level > 0.5,
            "MSEG should reach significant level, got {}",
            max_level
        );
    }

    #[test]
    fn mseg_release_works() {
        let mut mseg = MSEG::new();
        mseg.set_sample_rate(1000.0);
        mseg.set_stage_times(0.0, 0.001, 0.001, 0.0, 0.01);
        mseg.trigger(1.0);

        for _ in 0..5 {
            mseg.process_sample();
        }

        mseg.release();
        assert_eq!(mseg.stage(), Stage::Release);

        for _ in 0..50 {
            mseg.process_sample();
        }
        assert!(!mseg.is_active());
    }

    #[test]
    fn curve_application() {
        assert!((MSEG::apply_curve(0.5, 0.0) - 0.5).abs() < 0.001);

        let convex = MSEG::apply_curve(0.5, -0.5);
        assert!(
            convex < 0.5,
            "Convex curve should be below linear at midpoint"
        );

        let concave = MSEG::apply_curve(0.5, 0.5);
        assert!(
            concave > 0.5,
            "Concave curve should be above linear at midpoint"
        );
    }

    #[test]
    fn velocity_affects_level() {
        let mut mseg_low = MSEG::new();
        let mut mseg_high = MSEG::new();

        mseg_low.set_sample_rate(1000.0);
        mseg_high.set_sample_rate(1000.0);
        mseg_low.set_stage_times(0.0, 0.01, 0.0, 0.0, 0.01);
        mseg_high.set_stage_times(0.0, 0.01, 0.0, 0.0, 0.01);
        mseg_low.set_velocity_response(1.0, 0.0);
        mseg_high.set_velocity_response(1.0, 0.0);

        mseg_low.trigger(0.3);
        mseg_high.trigger(1.0);

        let max_low: f32 = (0..100)
            .map(|_| mseg_low.process_sample())
            .fold(0.0, f32::max);
        let max_high: f32 = (0..100)
            .map(|_| mseg_high.process_sample())
            .fold(0.0, f32::max);

        // Velocity is a pure gain: velocity_scale = 0.5 + v/2, so the peak at
        // velocity 0.3 is 0.65 of the peak at 1.0 (the pre-C4 formula gave
        // 0.825 by adding a floor).
        let ratio = max_low / max_high;
        assert!(
            (ratio - 0.65).abs() < 1e-3,
            "peak ratio should be 0.65, got {ratio} (high={max_high}, low={max_low})"
        );
    }

    /// Samples a held note takes to reach Sustain.
    fn samples_to_sustain(mut mseg: MSEG, velocity: f32) -> usize {
        mseg.set_sample_rate(48_000.0);
        mseg.trigger(velocity);
        (1..=480_000)
            .find(|_| {
                mseg.process_sample();
                mseg.stage() == Stage::Sustain
            })
            .expect("reaches Sustain within 10 s")
    }

    /// The help texts (`write-user-guide-content` 2.3) say Global Time
    /// speeds the envelope up and Vel To Time slows soft notes down.
    #[test]
    fn global_time_scale_speeds_the_envelope_up() {
        let mut fast = MSEG::new();
        fast.set_global_time_scale(2.0);
        let normal = samples_to_sustain(MSEG::new(), 1.0);
        let doubled = samples_to_sustain(fast, 1.0);
        assert!(
            doubled * 2 <= normal + 4 && doubled * 2 + 4 >= normal,
            "{doubled} samples at ×2 vs {normal} at ×1"
        );
    }

    #[test]
    fn velocity_to_time_slows_soft_notes() {
        let mut mseg = MSEG::new();
        mseg.set_velocity_response(1.0, 1.0);
        let hard = samples_to_sustain(mseg.clone(), 1.0);
        let soft = samples_to_sustain(mseg, 0.0);
        assert_eq!(
            hard,
            samples_to_sustain(MSEG::new(), 1.0),
            "hard notes keep their speed"
        );
        assert!(soft > hard * 19 / 10, "soft {soft} vs hard {hard}");
    }
}
