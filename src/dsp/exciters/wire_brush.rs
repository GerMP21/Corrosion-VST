//! Wire brush exciter.
//!
//! Generates a clustered impulse cloud using a bounded Poisson-like timing
//! process, then shapes the result with a high-pass response for bristly attack.
//! It is the `dsp/exciters` stochastic impulse family member rather than a
//! mass/spring contact model.
//! Use it for brushed metal, bristle sweeps, and dense granular swishes.

use crate::dsp::utils::noise::Noise;
use crate::dsp::utils::rate;
/// Stochastic impulse-cluster exciter for wire-brush textures.
#[derive(Clone, Debug)]
pub struct WireBrush {
    wire_density: u32,
    spread_duration_ms: f32,
    wire_stiffness: f32, // Normalized 0-1: each strike's force (see `process_sample`)
    amplitude_randomization: f32,

    // State
    impulses: Vec<Impulse>,
    active: bool,
    time_ms: f32,
    sample_rate: f32,
    total_impulses: u32,
    next_impulse_index: usize,
    /// Noise for this note (`resolve-exciter-tradeoffs`).
    noise: Noise,
    filter_input: f32,
    filter_output: f32,
    /// Places impulses between samples (`resolve-exciter-tradeoffs`).
    events: rate::EventSplitter,
}

#[derive(Clone, Debug)]
struct Impulse {
    time_ms: f32,
    amplitude: f32,
    triggered: bool,
}

impl WireBrush {
    /// Upper clamp on `wire_density`; `impulses` is preallocated to this.
    const MAX_WIRE_DENSITY: u32 = 5000;

    /// Creates a default wire-brush exciter.
    pub fn new() -> Self {
        Self {
            wire_density: 50,
            spread_duration_ms: 100.0,
            wire_stiffness: 0.5,
            amplitude_randomization: 0.3,
            // Full capacity up front so `trigger` (note-on, audio thread)
            // never grows the buffer, even at the maximum density.
            impulses: Vec::with_capacity(Self::MAX_WIRE_DENSITY as usize),
            active: false,
            time_ms: 0.0,
            sample_rate: 48000.0,
            total_impulses: 50,
            next_impulse_index: 0,
            noise: Noise::default(),
            filter_input: 0.0,
            filter_output: 0.0,
            events: rate::EventSplitter::default(),
        }
    }

    /// Sets impulse density, spread, stiffness, and amplitude randomization.
    pub fn set_parameters(
        &mut self,
        density: u32,
        spread_ms: f32,
        stiffness: f32,
        randomization: f32,
    ) {
        self.wire_density = density.clamp(1, Self::MAX_WIRE_DENSITY);
        self.spread_duration_ms = spread_ms.clamp(1.0, 10000.0);
        self.wire_stiffness = stiffness.clamp(0.0, 5.0);
        self.amplitude_randomization = randomization.clamp(0.0, 5.0);
        self.total_impulses = self.wire_density;
    }

    /// Updates the sample rate used for timing and filtering.
    pub fn set_sample_rate(&mut self, rate: f32) {
        self.sample_rate = rate;
    }

    /// Restart the noise for a new note (the voice seeds it per note).
    pub fn reseed(&mut self, seed: u32) {
        self.noise.reseed(seed);
    }

    /// Starts the impulse cluster and seeds the timing RNG.
    pub fn trigger(&mut self, velocity: f32) {
        self.active = true;
        self.time_ms = 0.0;
        self.impulses.clear();
        self.next_impulse_index = 0;
        self.events.clear();

        // Pre-generate Poisson-distributed impulses
        let base_amplitude = 0.5 + velocity * 0.5;
        let mut current_time = 0.0;

        // Use simple pseudo-random for deterministic behavior
        for _ in 0..self.total_impulses {
            // Poisson process: inter-arrival times are exponential
            let lambda = self.total_impulses as f32 / self.spread_duration_ms;
            let u = self.noise.unit();
            let interval = -u.ln() / lambda;

            current_time += interval;
            if current_time > self.spread_duration_ms {
                break;
            }

            // Random amplitude with controlled variance
            let amp_variation =
                1.0 + (self.noise.unit() - 0.5) * 2.0 * self.amplitude_randomization;
            let amplitude = base_amplitude * amp_variation.max(0.1);

            self.impulses.push(Impulse {
                time_ms: current_time,
                amplitude,
                triggered: false,
            });
        }
    }

    /// Processes one sample of impulse generation and high-pass shaping.
    pub fn process_sample(
        &mut self,
        _resonator_displacement: f32,
        _resonator_velocity: f32,
    ) -> f32 {
        if !self.active {
            return 0.0;
        }

        // Advance time
        let dt_ms = 1000.0 / self.sample_rate;
        self.time_ms += dt_ms;

        // Trigger only the not-yet-fired prefix of the pre-sorted impulse list.
        // The impulses are generated in monotonically increasing time order,
        // so a cursor avoids rescanning the whole list every sample.
        // `early` is how far before this sample's end, in samples, the
        // impulses fell (amplitude-weighted when there are several).
        let mut output = 0.0;
        let mut early_weighted = 0.0;
        while let Some(impulse) = self.impulses.get_mut(self.next_impulse_index) {
            if impulse.time_ms > self.time_ms {
                break;
            }

            impulse.triggered = true;
            output += impulse.amplitude;
            early_weighted += impulse.amplitude * ((self.time_ms - impulse.time_ms) / dt_ms);
            self.next_impulse_index += 1;
        }
        let early = if output > 0.0 {
            early_weighted / output
        } else {
            0.0
        };

        // Wire Stiffness sets each strike's force. The filter below has a
        // high-pass's form but the low-pass coefficient `dt/(RC + dt)`: with
        // so small a coefficient it passes each impulse scaled by it and the
        // rectifier then drops the negative tail, so raising the cutoff
        // mostly raises the level (about 19 dB on a Plate C3 from 0 to 1),
        // and brightens only a little. Kept as a level control by choice
        // (maintainer, `fix-internals-wiki-findings`): a true high-pass is
        // inert here, because the rectifier removes what it would take away.
        let cutoff = 100.0 + self.wire_stiffness * 4000.0;
        let rc = 1.0 / (2.0 * std::f32::consts::PI * cutoff);
        // The filter and the one-sample impulses are tuned per 48 kHz sample:
        // derive the coefficient at the reference step, and scale the output
        // so each impulse keeps its area at other rates (exactly unchanged at
        // 48 kHz).
        let ref_dt_ms = 1000.0 / rate::REFERENCE_RATE;
        let alpha = ref_dt_ms / 1000.0 / (rc + ref_dt_ms / 1000.0);

        // Simple high-pass approximation using struct state
        let filtered = alpha * (self.filter_output + output - self.filter_input);
        self.filter_input = output;
        self.filter_output = filtered;
        output = filtered.max(0.0) * (self.sample_rate / rate::REFERENCE_RATE);
        // Each impulse lands between samples at its true time, one sample
        // late; everything else is delayed by that same sample.
        self.events.add(output, early);
        output = self.events.take();

        // Deactivate when all impulses triggered and duration elapsed
        if self.time_ms > self.spread_duration_ms && self.next_impulse_index >= self.impulses.len()
        {
            self.active = false;
        }

        output
    }

    /// Returns whether the brush is still emitting impulses.
    pub fn is_active(&self) -> bool {
        self.active
    }
}

impl Default for WireBrush {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::WireBrush;

    #[test]
    fn dense_cluster_stays_finite_and_finishes() {
        let mut brush = WireBrush::new();
        brush.set_sample_rate(48_000.0);
        brush.set_parameters(512, 150.0, 0.9, 0.8);
        brush.trigger(0.95);

        let mut saw_non_zero = false;
        for _ in 0..16_384 {
            let sample = brush.process_sample(0.0, 0.0);
            assert!(sample.is_finite());
            saw_non_zero |= sample.abs() > 0.0;
        }

        assert!(saw_non_zero, "wire brush should emit impulse energy");
        assert!(!brush.is_active(), "wire brush should eventually settle");
    }
}

#[cfg(test)]
mod stiffness_tests {
    use crate::offline::{OfflineNote, PresetRenderer};
    use crate::presets::Preset;

    /// A Wire Brush note on Plate, C3 at velocity 100, at `stiffness`: its
    /// RMS in dB and a brightness proxy: the mean squared first difference
    /// over the mean square (it grows with the share of high frequencies).
    fn brush_note(stiffness: f32) -> (f32, f32) {
        let mut p = Preset::from_params("Brush", &crate::CorrosionParams::default());
        p.exciter = 6;
        p.object = crate::params::Object::Plate;
        p.extra.brush_wire_stiffness = stiffness;
        let notes = [
            OfflineNote::on(0, 48, 100.0 / 127.0),
            OfflineNote::off(48_000, 48),
        ];
        let left: Vec<f64> = PresetRenderer::new(&p)
            .render(&notes, 48_000, 96_000)
            .output
            .iter()
            .map(|f| f64::from(f.0))
            .collect();
        let power = left.iter().map(|x| x * x).sum::<f64>() / left.len() as f64;
        let slope = left.windows(2).map(|w| (w[1] - w[0]).powi(2)).sum::<f64>() / left.len() as f64;
        ((10.0 * power.log10()) as f32, (slope / power) as f32)
    }

    /// Wire Stiffness is the brush's force, as its help and the Wiki say
    /// (`fix-internals-wiki-findings`: kept as a level control by choice):
    /// higher is louder at every step, by more than 10 dB across the range,
    /// and no darker.
    #[test]
    fn wire_stiffness_sets_the_strikes_force() {
        let notes: Vec<(f32, f32)> = [0.0, 0.3, 0.6, 1.0]
            .iter()
            .map(|&s| brush_note(s))
            .collect();
        for pair in notes.windows(2) {
            assert!(pair[1].0 > pair[0].0, "not louder: {notes:?}");
            assert!(pair[1].1 >= pair[0].1 * 0.99, "darker: {notes:?}");
        }
        let span = notes[3].0 - notes[0].0;
        assert!(span > 10.0, "level span {span:.1} dB");
    }
}
