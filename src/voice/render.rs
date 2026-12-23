//! The voice's per-sample pipeline: exciter dispatch, the drive governor, the
//! damage rattle, and `render_frame`, written once for mono and stereo.

use super::*;

impl Voice {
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
    pub(super) fn rattle_noise(&mut self, signal_level: f32) -> f32 {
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

    pub(super) fn process_exciter(&mut self) -> f32 {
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
