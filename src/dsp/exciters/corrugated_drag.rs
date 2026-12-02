//! Corrugated drag exciter.
//!
//! Models a scraping or dragging contact moving over periodic surface ridges,
//! using a sinusoidal bump profile to modulate contact force.
//! The algorithm is a simple periodic contact/friction model and fits the
//! `dsp/exciters` friction family as a coarse, macroscopic surface interaction.
//! Use it for conveyor squeals, dragged tools, corrugated metal, or textured
//! industrial drag sounds.

use crate::dsp::utils::rate;
/// Drag exciter for periodic ridge contact.
#[derive(Clone, Debug)]
pub struct CorrugatedDrag {
    drag_speed: f32,
    ridge_spacing: f32,
    ridge_depth: f32,
    exciter_mass: f32,

    /// Where the contact is between two ridges, in `[0, 1)`. A phase, not a
    /// position: a position grew by about 340 a second and, as an `f32`, lost
    /// the per-sample step within minutes, so the ridge rate drifted and then
    /// stopped (`rate-invariant-spread-and-ridge-wrap`).
    phase: f32,
    /// `1 / ridge_spacing`, set with the parameters.
    inv_spacing: f32,
    active: bool,
    last_bump_force: f32,
    /// `48 kHz / fs` (`fix-sample-rate-time-constants`).
    ratio: f32,
}

impl CorrugatedDrag {
    /// Creates a default corrugated-drag exciter.
    pub fn new() -> Self {
        Self {
            drag_speed: 0.5,
            ridge_spacing: 0.05,
            ridge_depth: 0.5,
            exciter_mass: 0.5,
            phase: 0.0,
            inv_spacing: 1.0 / 0.05,
            active: false,
            last_bump_force: 0.0,
            ratio: 1.0,
        }
    }

    /// Re-derives the per-sample constants for `sample_rate`.
    pub fn set_sample_rate(&mut self, sample_rate: f32) {
        self.ratio = rate::ratio(sample_rate);
    }

    /// Sets drag speed, ridge spacing, ridge depth, and exciter mass.
    pub fn set_parameters(&mut self, speed: f32, spacing: f32, depth: f32, mass: f32) {
        self.drag_speed = speed.clamp(0.0, 10.0);
        self.ridge_spacing = spacing.clamp(0.001, 1.0);
        self.inv_spacing = 1.0 / self.ridge_spacing;
        self.ridge_depth = depth.clamp(0.0, 10.0);
        self.exciter_mass = mass.clamp(0.01, 30.0);
    }

    /// Arms the drag model with an initial sweep velocity.
    pub fn trigger(&mut self, velocity: f32) {
        self.active = true;
        self.phase = 0.0;
        self.drag_speed *= 0.3 + velocity * 0.7;
    }

    /// Processes one sample of periodic ridge contact force.
    pub fn process_sample(&mut self, _resonator_displacement: f32, resonator_velocity: f32) -> f32 {
        if !self.active || self.drag_speed < 0.001 {
            return 0.0;
        }

        let v_rel = self.drag_speed - resonator_velocity;
        // Ridges passed this sample; the phase wraps, backwards too.
        self.phase += v_rel * rate::step(0.01, self.ratio) * self.inv_spacing;
        self.phase -= self.phase.floor();

        // Periodic ridge profile: positive lobes become contact bumps.
        let bump = (std::f32::consts::TAU * self.phase).sin();
        let bump_force = bump.max(0.0) * self.ridge_depth * self.exciter_mass;

        // Constant normal pressure and Coulomb friction baseline.
        let pressure = 0.5;
        let mu = 0.3;
        let base_force = pressure * mu;

        let total = (base_force + bump_force) * v_rel.signum();
        self.last_bump_force = bump_force;

        total * self.drag_speed * 3.0
    }

    /// Returns whether the drag contact is still active.
    pub fn is_active(&self) -> bool {
        self.active
    }

    /// Releases the drag and stops further contact generation.
    pub fn release(&mut self) {
        self.active = false;
    }
}

impl Default for CorrugatedDrag {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: usize = 48_000;

    /// Bumps (the ridge force rising from zero) in the first and the last
    /// second of `seconds` against a still resonator, at 48 kHz.
    fn bumps_first_and_last_second(speed: f32, spacing: f32, seconds: usize) -> (usize, usize) {
        let mut drag = CorrugatedDrag::new();
        drag.set_sample_rate(RATE as f32);
        drag.set_parameters(speed, spacing, 0.5, 0.5);
        drag.trigger(100.0 / 127.0);
        let (mut first, mut last, mut was_on) = (0, 0, false);
        for i in 0..seconds * RATE {
            let force = drag.process_sample(0.0, 0.0);
            assert!(force.is_finite(), "force {force} at sample {i}");
            let on = drag.last_bump_force > 0.0;
            if on && !was_on {
                if i < RATE {
                    first += 1;
                } else if i >= (seconds - 1) * RATE {
                    last += 1;
                }
            }
            was_on = on;
        }
        (first, last)
    }

    fn assert_steady(name: &str, (first, last): (usize, usize)) {
        let drift = (last as f64 - first as f64).abs() / first as f64;
        assert!(
            first > 0 && drift <= 0.001,
            "{name}: {first} bumps in the first second, {last} in the last ({:.2} %)",
            drift * 100.0
        );
    }

    /// Spec "Ten-minute drone" (`rate-invariant-spread-and-ridge-wrap`):
    /// the default patch's drag speed (0.82) and Ridge Spacing (0.143).
    #[test]
    fn ridge_rate_holds_over_a_ten_minute_drone() {
        assert_steady(
            "default patch",
            bumps_first_and_last_second(0.82, 0.143, 600),
        );
    }

    /// Spec "Fastest drag on the finest ridges".
    #[test]
    fn ridge_rate_holds_at_the_fastest_drag_on_the_finest_ridges() {
        assert_steady(
            "Drag Speed 2.5, Ridge Spacing 0.01",
            bumps_first_and_last_second(2.5, 0.01, 600),
        );
    }
}
