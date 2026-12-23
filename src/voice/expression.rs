//! Per-note expression: pitch bend and tuning, the note's address, choke,
//! pressure and the mod wheel.

use super::*;

impl Voice {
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
    pub(super) fn apply_pitch(&mut self) {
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
    pub(super) fn choke_gain(&mut self) -> f32 {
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
    pub(super) fn expression_gain(&self) -> f32 {
        1.0 + self.effective_pressure() * 0.5 + self.mod_wheel * 0.3
    }
}
