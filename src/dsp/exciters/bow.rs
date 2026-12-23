//! Bow friction exciter.
//!
//! A bow sliding over the surface: a Stribeck-style friction curve on the
//! relative speed, plus a roughness ripple. The output is a force signal fed
//! into the resonator each sample.
//!
//! The bow slides on purpose; it doesn't stick and slip. A contact solved for
//! real stick-slip was prototyped and declined (`bow-stick-slip`): on a modal
//! bank it slips at a high mode's rate instead of once per period, and most
//! notes gain a low peak that isn't the note's.

use crate::dsp::utils::rate;
use std::f32::consts::PI;

/// Sliding bow model with a moving contact state.
#[derive(Clone, Debug)]
pub struct BowExciter {
    /// Normal force applied to the surface.
    pressure: f32,
    /// Target bow speed.
    speed: f32,
    /// Surface roughness that shapes the friction curve and ripple.
    roughness: f32,
    /// Curve control for how quickly stick transitions into slip.
    slip_curve: f32,
    /// Normalized contact position used for repeating surface texture.
    bow_position: f32,
    /// Current motion of the scraper contact state.
    bow_velocity: f32,
    /// Internal contact latch used to reset on trigger.
    stick_state: f32,
    /// Smoothed target speed derived from trigger velocity.
    target_speed: f32,
    /// `48 kHz / fs` and per-sample constants derived from it
    /// (`fix-sample-rate-time-constants`); exact 48 kHz values at 48 kHz.
    ratio: f32,
    speed_smoothing: f32,
    /// How fast the grip falls toward sliding friction above the Stribeck
    /// speed: 10 at the default Slip Curve, slower as Slip Curve rises.
    slide_falloff: f32,
    /// The ripple's phase step per sample and per unit of bow speed:
    /// `RIPPLE_HZ_PER_SPEED / fs`, so the ripple is in hertz at every rate.
    ripple_step: f32,
    /// Samples whose relative speed fell to the friction curve's sticking
    /// part, for `the_default_bow_always_slides`.
    #[cfg(test)]
    pub(crate) stuck_samples: usize,
}

/// Slip Curve's default (the host parameter's): the sliding branch falls
/// off at exactly its old rate there, so every preset at the default
/// renders bit-identical (`fix-inert-controls`).
const DEFAULT_SLIP_CURVE: f32 = 0.485;
/// The sliding branch's fall-off at the default Slip Curve.
const SLIDE_FALLOFF: f32 = 10.0;
/// The roughness ripple's frequency per unit of bow speed, in hertz: a
/// rougher surface passing faster under the bow ripples faster. Chosen so
/// the default note (bow speed 0.938) ripples at 2956 Hz, where its old
/// ripple landed at 48 kHz. The old ripple advanced `speed` cycles per
/// 48 kHz sample, about 45 kHz, folding to a different pitch at every rate
/// (`fix-internals-wiki-findings`). At the top speed, 5, it is 15.75 kHz,
/// under the Nyquist frequency at 44.1 kHz.
const RIPPLE_HZ_PER_SPEED: f32 = 3150.0;

impl BowExciter {
    /// Creates a default bow model with moderate pressure and speed.
    pub fn new() -> Self {
        Self {
            pressure: 0.5,
            speed: 0.3,
            roughness: 0.2,
            slip_curve: 0.5,
            bow_position: 0.0,
            bow_velocity: 0.0,
            stick_state: 0.0,
            target_speed: 0.0,
            ratio: 1.0,
            speed_smoothing: 0.001,
            slide_falloff: SLIDE_FALLOFF,
            ripple_step: RIPPLE_HZ_PER_SPEED / 48_000.0,
            #[cfg(test)]
            stuck_samples: 0,
        }
    }

    /// Re-derives the per-sample constants for `sample_rate`.
    pub fn set_sample_rate(&mut self, sample_rate: f32) {
        self.ratio = rate::ratio(sample_rate);
        self.speed_smoothing = rate::smoother(0.001, self.ratio);
        self.ripple_step = RIPPLE_HZ_PER_SPEED / sample_rate.max(1.0);
    }

    /// Sets the physical driving parameters.
    ///
    /// `pressure` and `speed` are clamped to `0.0..=5.0`; `roughness` is
    /// clamped to `0.0..=3.0` because it shapes static grip and ripple depth;
    /// `slip_curve` is clamped to `0.05..=3.0` because it controls the width
    /// of the Stribeck transition.
    pub fn set_parameters(&mut self, pressure: f32, speed: f32, roughness: f32, slip_curve: f32) {
        self.pressure = pressure.clamp(0.0, 5.0);
        self.speed = speed.clamp(0.0, 5.0);
        self.roughness = roughness.clamp(0.0, 3.0);
        self.slip_curve = slip_curve.clamp(0.05, 3.0);
        // The bow slides on held notes (it never sticks: the resonator moves
        // at 0.0002–0.007 against a bow speed near 1), so Slip Curve also
        // sets how far the grip carries into sliding, or it would do
        // nothing (`fix-inert-controls`).
        self.slide_falloff = SLIDE_FALLOFF * (DEFAULT_SLIP_CURVE / self.slip_curve).powi(2);
    }

    /// Arms the friction state for a new gesture.
    pub fn trigger(&mut self, velocity: f32) {
        self.target_speed = self.speed * (0.5 + velocity * 0.5);
        self.bow_velocity = self.target_speed * 0.1;
        self.stick_state = 0.0;
        self.bow_position = 0.0;
    }

    /// Produces one sample of friction force.
    ///
    /// The model computes a relative velocity, maps it through a Stribeck
    /// curve, and applies a repeating roughness ripple. No allocations or I/O
    /// occur on the audio thread.
    pub fn process_sample(&mut self, resonator_velocity: f32) -> f32 {
        let v_rel = self.bow_velocity - resonator_velocity;
        let abs_v_rel = v_rel.abs();

        let static_mu = 0.4 + self.roughness * 0.3;
        let dynamic_mu = 0.2 + self.roughness * 0.1;
        let stribeck_speed = 0.01 + self.speed * 0.02 * self.slip_curve;

        #[cfg(test)]
        {
            self.stuck_samples += usize::from(abs_v_rel < stribeck_speed);
        }

        let mu = if abs_v_rel < stribeck_speed {
            let t = abs_v_rel / stribeck_speed;
            static_mu - (static_mu - dynamic_mu) * t * t * (3.0 - 2.0 * t)
        } else {
            dynamic_mu
                + (static_mu - dynamic_mu)
                    * (-(abs_v_rel - stribeck_speed) * self.slide_falloff).exp()
        };

        let force = self.pressure * mu * v_rel.signum();

        self.bow_velocity += (self.target_speed - self.bow_velocity) * self.speed_smoothing;
        self.bow_position += self.bow_velocity * self.ripple_step;

        if self.bow_position > 1.0 {
            self.bow_position -= 1.0;
        }

        let roughness_mod = 1.0 + self.roughness * (self.bow_position * 2.0 * PI).sin() * 0.3;
        force * roughness_mod * 2.0
    }

    /// Returns whether the exciter still has meaningful force.
    pub fn is_active(&self) -> bool {
        self.pressure > 0.01 && self.target_speed > 0.001
    }

    /// Releases the contact by zeroing the pressure term.
    pub fn release(&mut self) {
        self.pressure = 0.0;
    }
}

impl Default for BowExciter {
    fn default() -> Self {
        Self::new()
    }
}
