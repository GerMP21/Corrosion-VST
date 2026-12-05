//! HRTF-inspired stereo spread stage.
//!
//! The spreader delays the mid (L + R) signal by up to 1 ms with Width,
//! shapes it with proximity filters, adds back the undelayed side signal, and
//! crossfeeds the channels. The mid delay is common to both channels: it is
//! not an interaural time difference (`m07-m08-interpolate-echo-and-tidy-spread`).
/// Delay buffer length: 1 ms at `space::MAX_SAMPLE_RATE` (192 samples),
/// rounded up, so the full 1 ms delay fits at every supported rate
/// (`h10-scale-space-effects-with-sample-rate`).
const DELAY_CAPACITY: usize = 256;

/// Width over which the stage fades from the dry input to the processed
/// spread: 5 % of the knob, below every factory preset's Width.
const WIDTH_FADE: f32 = 0.05;

/// The proximity low-pass's one-pole step at 48 kHz (a corner near 1.7 kHz).
const LPF_TAKE_48K: f32 = 0.2;
/// The proximity high-pass's one-pole step at 48 kHz.
const HPF_TAKE_48K: f32 = 0.5;

#[cfg(test)]
thread_local! {
    /// Test-only: the remix spreads created on this thread start with.
    /// `false` is today's focusing remix; `true` the widening candidate of
    /// `widen-hrtf-spread` (option A). Lets a whole plugin render switch.
    pub(crate) static WIDEN_DEFAULT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Low-frequency gain of today's proximity mix at the default proximity
/// (`0.5 + 0.3·0.5`); the widening candidate divides by it so Spread keeps
/// the mono level.
#[cfg(test)]
const PROXIMITY_LF_GAIN_AT_DEFAULT: f32 = 0.65;

/// Stereo spreader: delayed, proximity-shaped mid plus side and crossfeed.
pub struct HrtfSpread {
    spread_width: f32,
    listener_proximity: f32,

    // Mid-signal delay line, shared by both channels.
    delay_buffer: [f32; DELAY_CAPACITY],
    delay_index: usize,

    // Filter states for HRTF approximation
    left_lpf: f32,
    right_lpf: f32,
    left_hpf: f32,
    right_hpf: f32,

    // Proximity filter coefficients, rate-converted from their 48 kHz
    // values in `set_sample_rate` (`rate-invariant-spread-and-ridge-wrap`):
    // `lpf = lpf·lpf_keep + x·lpf_take`, `hpf = hpf·hpf_keep + (x − lpf)·hpf_take`.
    lpf_take: f32,
    lpf_keep: f32,
    hpf_take: f32,
    hpf_keep: f32,

    sample_rate: f32,

    /// Test-only switch: `false` (the default) is today's focusing remix,
    /// `true` the widening candidate; the A/B of `widen-hrtf-spread`.
    #[cfg(test)]
    widen: bool,
}

impl HrtfSpread {
    /// Creates the spreader with centered, neutral settings.
    pub fn new() -> Self {
        Self {
            spread_width: 0.5,
            listener_proximity: 0.5,
            delay_buffer: [0.0; DELAY_CAPACITY],
            delay_index: 0,
            left_lpf: 0.0,
            right_lpf: 0.0,
            left_hpf: 0.0,
            right_hpf: 0.0,
            lpf_take: LPF_TAKE_48K,
            lpf_keep: 1.0 - LPF_TAKE_48K,
            hpf_take: HPF_TAKE_48K,
            hpf_keep: 1.0 - HPF_TAKE_48K,
            sample_rate: 48000.0,
            #[cfg(test)]
            widen: WIDEN_DEFAULT.with(|w| w.get()),
        }
    }

    /// Sets stereo width and listener proximity.
    pub fn set_parameters(&mut self, width: f32, proximity: f32) {
        self.spread_width = width.clamp(0.0, 1.0);
        self.listener_proximity = proximity.clamp(0.0, 1.0);
    }

    /// Updates delay timing and the proximity filters for the current
    /// sample rate. The filters keep their corners in hertz; at 48 kHz the
    /// coefficients are exactly 0.2/0.8 and 0.5/0.5, so the output there is
    /// bit-identical to before they were converted.
    pub fn set_sample_rate(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate;
        let ratio = crate::dsp::utils::rate::ratio(sample_rate);
        self.lpf_take = crate::dsp::utils::rate::smoother(LPF_TAKE_48K, ratio);
        self.lpf_keep = 1.0 - self.lpf_take;
        self.hpf_take = crate::dsp::utils::rate::smoother(HPF_TAKE_48K, ratio);
        self.hpf_keep = 1.0 - self.hpf_take;
    }

    /// Processes one stereo frame through the spread stage. The delay and
    /// the filters run at every Width, so leaving 0 never starts from stale
    /// state; below `WIDTH_FADE` the output fades from the dry input to the
    /// processed spread (`smooth-space-and-width`).
    pub fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        let processed = self.process_spread(left, right);
        if self.spread_width >= WIDTH_FADE {
            return processed;
        }
        let t = self.spread_width / WIDTH_FADE;
        let fade = t * t * (3.0 - 2.0 * t);
        (
            left + (processed.0 - left) * fade,
            right + (processed.1 - right) * fade,
        )
    }

    /// The processed spread: delayed, proximity-shaped mid plus side and
    /// crossfeed.
    fn process_spread(&mut self, left: f32, right: f32) -> (f32, f32) {
        let mono = (left + right) * 0.5;
        let stereo_diff = (left - right) * 0.5;

        // Delay the mid signal by up to 1 ms with Width (common to both
        // channels, so not an interaural time difference).
        let max_delay_samples = (self.sample_rate * 0.001) as usize; // 1ms max
        let delay_samples = (max_delay_samples as f32 * self.spread_width) as usize;

        self.delay_buffer[self.delay_index] = mono;

        // Read delayed samples. The capacity guard never binds: 1 ms fits up
        // to 192 kHz.
        let delay_samples = delay_samples.min(DELAY_CAPACITY - 1);
        let read_index = (self.delay_index + DELAY_CAPACITY - delay_samples) % DELAY_CAPACITY;
        // The same delayed mid feeds both channels' proximity filters.
        let delayed_left = self.delay_buffer[read_index];
        let delayed_right = delayed_left;

        self.delay_index = (self.delay_index + 1) % DELAY_CAPACITY;

        // Proximity affects spectral balance
        // Closer = more lows and highs, less mids
        let proximity_factor = self.listener_proximity;

        // Low-pass filter state (for proximity effect)
        self.left_lpf = self.left_lpf * self.lpf_keep + delayed_left * self.lpf_take;
        self.right_lpf = self.right_lpf * self.lpf_keep + delayed_right * self.lpf_take;

        // High-pass component
        self.left_hpf =
            self.left_hpf * self.hpf_keep + (delayed_left - self.left_lpf) * self.hpf_take;
        self.right_hpf =
            self.right_hpf * self.hpf_keep + (delayed_right - self.right_lpf) * self.hpf_take;

        #[cfg(test)]
        if self.widen {
            return self.widen_remix(stereo_diff, proximity_factor);
        }

        // Mix based on proximity
        let left_out = self.left_lpf * (0.5 + proximity_factor * 0.3)
            + self.left_hpf * (0.3 + proximity_factor * 0.2)
            + stereo_diff * (1.0 - self.spread_width * 0.5);

        let right_out = self.right_lpf * (0.5 + proximity_factor * 0.3)
            + self.right_hpf * (0.3 + proximity_factor * 0.2)
            - stereo_diff * (1.0 - self.spread_width * 0.5);

        // Apply width-based crossfeed
        let crossfeed = self.spread_width * 0.3;
        let final_left = left_out * (1.0 - crossfeed) + right_out * crossfeed;
        let final_right = right_out * (1.0 - crossfeed) + left_out * crossfeed;

        (final_left.clamp(-1.5, 1.5), final_right.clamp(-1.5, 1.5))
    }

    /// The widening candidate (`widen-hrtf-spread`, option A): the
    /// proximity-shaped delayed mid, levelled to unity at low frequencies at
    /// the default proximity, plus the side scaled by `1 + w`, no crossfeed.
    /// The dry mid is not mixed back in: added to its own delayed copy it
    /// would comb-filter the mono signal (notches every `1/delay`). The fade
    /// below `WIDTH_FADE` keeps Spread 0 the dry input.
    #[cfg(test)]
    fn widen_remix(&self, side: f32, proximity: f32) -> (f32, f32) {
        let mid = (self.left_lpf * (0.5 + proximity * 0.3)
            + self.left_hpf * (0.3 + proximity * 0.2))
            / PROXIMITY_LF_GAIN_AT_DEFAULT;
        let side = side * (1.0 + self.spread_width);
        ((mid + side).clamp(-1.5, 1.5), (mid - side).clamp(-1.5, 1.5))
    }

    /// Clears delay and filter state.
    pub fn reset(&mut self) {
        self.delay_buffer.fill(0.0);
        self.delay_index = 0;
        self.left_lpf = 0.0;
        self.right_lpf = 0.0;
        self.left_hpf = 0.0;
        self.right_hpf = 0.0;
    }
}

impl Default for HrtfSpread {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn widen_switch_starts_on_todays_remix() {
        // `widen-hrtf-spread`'s A/B switch must leave plugin renders alone.
        assert!(!HrtfSpread::new().widen);
    }

    #[test]
    fn zero_width_preserves_stereo() {
        let mut spread = HrtfSpread::new();
        spread.set_sample_rate(48000.0);
        spread.set_parameters(0.0, 0.5);

        let left = 0.7;
        let right = 0.3;
        let (out_l, out_r) = spread.process(left, right);

        assert!(
            (out_l - left).abs() < 1e-3,
            "Zero width should preserve left"
        );
        assert!(
            (out_r - right).abs() < 1e-3,
            "Zero width should preserve right"
        );
    }

    #[test]
    fn full_width_delay_is_one_millisecond_at_every_rate() {
        // A centred impulse (no side signal) reaches the output through the
        // delay only, 1 ms after it enters at full width
        // (`h10-scale-space-effects-with-sample-rate`).
        for rate in [48_000.0f32, 96_000.0, 192_000.0] {
            let mut spread = HrtfSpread::new();
            spread.set_sample_rate(rate);
            spread.set_parameters(1.0, 0.5);
            let arrival = (0..1_000)
                .position(|i| {
                    let x = if i == 0 { 1.0 } else { 0.0 };
                    spread.process(x, x).0.abs() > 1e-6
                })
                .unwrap();
            let expected = (rate * 0.001) as usize;
            assert_eq!(arrival, expected, "{rate} Hz: delay {arrival} samples");
        }
    }

    /// Third-octave band centres from 100 Hz to 16 kHz.
    fn band_centres() -> Vec<f32> {
        (0..=22)
            .map(|i| 100.0 * 2f32.powf(i as f32 / 3.0))
            .collect()
    }

    /// The spread's gain at `freq` (centred input, L = R): the ratio of the
    /// output's and the input's DFT over a whole number of periods, after
    /// the filters settle.
    fn gain(rate: f32, proximity: f32, freq: f32) -> f64 {
        let mut spread = HrtfSpread::new();
        spread.set_sample_rate(rate);
        spread.set_parameters(0.5, proximity);
        let w = std::f64::consts::TAU * f64::from(freq) / f64::from(rate);
        let settle = (0.02 * rate) as usize;
        let window = ((40.0 * rate / freq).round() as usize).max(2_000);
        let (mut x_re, mut x_im, mut y_re, mut y_im) = (0.0, 0.0, 0.0, 0.0);
        for n in 0..settle + window {
            let x = 0.5 * (w * n as f64).sin();
            let (y, _) = spread.process(x as f32, x as f32);
            if n >= settle {
                let (c, s) = ((w * n as f64).cos(), (w * n as f64).sin());
                x_re += x * c;
                x_im -= x * s;
                y_re += f64::from(y) * c;
                y_im -= f64::from(y) * s;
            }
        }
        (y_re.hypot(y_im) / x_re.hypot(x_im)).powi(2)
    }

    /// Level (dB) of white noise through the spread in the third-octave
    /// band at `centre`: the mean power gain of tones spread evenly in Hz
    /// across the band.
    fn band_db(rate: f32, proximity: f32, centre: f32) -> f64 {
        const TONES: usize = 8;
        let (low, high) = (centre / 2f32.powf(1.0 / 6.0), centre * 2f32.powf(1.0 / 6.0));
        let power: f64 = (0..TONES)
            .map(|i| {
                gain(
                    rate,
                    proximity,
                    low + (high - low) * (i as f32 + 0.5) / TONES as f32,
                )
            })
            .sum::<f64>()
            / TONES as f64;
        10.0 * power.log10()
    }

    /// Spec "Proximity tone at 44.1 and 96 kHz" (`rate-invariant-spread-and-
    /// ridge-wrap`): within 0.5 dB of 48 kHz up to 10 kHz, 1 dB in the
    /// 12.5 and 16 kHz bands, where the 48 kHz one-poles are themselves
    /// warped by their nearness to Nyquist.
    #[test]
    fn proximity_tone_does_not_depend_on_the_sample_rate() {
        let mut misses = Vec::new();
        for proximity in [0.0, 0.5, 1.0] {
            for centre in band_centres() {
                let reference = band_db(48_000.0, proximity, centre);
                for rate in [44_100.0, 96_000.0] {
                    let difference = band_db(rate, proximity, centre) - reference;
                    let bound = if centre < 11_000.0 { 0.5 } else { 1.0 };
                    if difference.abs() > bound {
                        misses.push(format!(
                            "proximity {proximity}, {centre:.0} Hz, {rate} Hz: {difference:+.2} dB"
                        ));
                    }
                }
            }
        }
        assert!(misses.is_empty(), "{}", misses.join("\n"));
    }

    /// The spread as it was before its proximity filters were rate-converted,
    /// for the 48 kHz bit-identity check.
    fn old_spread(state: &mut HrtfSpread, left: f32, right: f32) -> (f32, f32) {
        let mono = (left + right) * 0.5;
        let stereo_diff = (left - right) * 0.5;
        let max_delay_samples = (state.sample_rate * 0.001) as usize;
        let delay_samples = (max_delay_samples as f32 * state.spread_width) as usize;
        state.delay_buffer[state.delay_index] = mono;
        let delay_samples = delay_samples.min(DELAY_CAPACITY - 1);
        let read_index = (state.delay_index + DELAY_CAPACITY - delay_samples) % DELAY_CAPACITY;
        let delayed = state.delay_buffer[read_index];
        state.delay_index = (state.delay_index + 1) % DELAY_CAPACITY;
        let p = state.listener_proximity;
        state.left_lpf = state.left_lpf * 0.8 + delayed * 0.2;
        state.right_lpf = state.right_lpf * 0.8 + delayed * 0.2;
        state.left_hpf = state.left_hpf * 0.5 + (delayed - state.left_lpf) * 0.5;
        state.right_hpf = state.right_hpf * 0.5 + (delayed - state.right_lpf) * 0.5;
        let left_out = state.left_lpf * (0.5 + p * 0.3)
            + state.left_hpf * (0.3 + p * 0.2)
            + stereo_diff * (1.0 - state.spread_width * 0.5);
        let right_out = state.right_lpf * (0.5 + p * 0.3) + state.right_hpf * (0.3 + p * 0.2)
            - stereo_diff * (1.0 - state.spread_width * 0.5);
        let crossfeed = state.spread_width * 0.3;
        let final_left = left_out * (1.0 - crossfeed) + right_out * crossfeed;
        let final_right = right_out * (1.0 - crossfeed) + left_out * crossfeed;
        (final_left.clamp(-1.5, 1.5), final_right.clamp(-1.5, 1.5))
    }

    /// Spec "48 kHz unchanged": bit for bit the old filters at 48 kHz.
    #[test]
    fn spread_is_bit_identical_at_48k() {
        for (width, proximity) in [(0.5, 0.5), (0.2, 0.0), (1.0, 1.0)] {
            let (mut new, mut old) = (HrtfSpread::new(), HrtfSpread::new());
            for spread in [&mut new, &mut old] {
                spread.set_sample_rate(48_000.0);
                spread.set_parameters(width, proximity);
            }
            let mut seed = 0x1234_5678u32;
            for i in 0..20_000 {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let l = (seed >> 8) as f32 / (1u32 << 24) as f32 - 0.5;
                let r = l * 0.6 + 0.1 * ((i as f32) * 0.01).sin();
                let (a, b) = (new.process(l, r), old_spread(&mut old, l, r));
                assert_eq!(
                    (a.0.to_bits(), a.1.to_bits()),
                    (b.0.to_bits(), b.1.to_bits()),
                    "width {width}, proximity {proximity}, sample {i}"
                );
            }
        }
    }

    /// Steady RMS of the left output for a centred `freq` sine of `amp`
    /// peak at `width` (proximity 0.5), after 0.1 s.
    fn steady_rms(width: f32, freq: f32, amp: f32) -> f32 {
        let mut spread = HrtfSpread::new();
        spread.set_sample_rate(48_000.0);
        spread.set_parameters(width, 0.5);
        let mut sum = 0.0f64;
        for i in 0..14_400 {
            let x = amp * (std::f32::consts::TAU * freq * i as f32 / 48_000.0).sin();
            let (l, _) = spread.process(x, x);
            if i >= 4_800 {
                sum += f64::from(l) * f64::from(l);
            }
        }
        (sum / 9_600.0).sqrt() as f32
    }

    /// Spec "Low tone across the bottom of the range" (`smooth-space-and-
    /// width`): no jump as Width leaves 0.
    #[test]
    fn width_is_continuous_from_zero() {
        let widths = [0.0, 0.001, 0.01, 0.025, 0.05];
        let levels: Vec<f32> = widths.iter().map(|&w| steady_rms(w, 100.0, 0.5)).collect();
        let db = |x: f32| 20.0 * x.log10();
        assert!(
            (db(levels[1]) - db(levels[0])).abs() <= 0.1,
            "Width 0.001 is {:+.2} dB from Width 0 ({levels:?})",
            db(levels[1]) - db(levels[0])
        );
        let rising = levels[4] >= levels[0];
        for pair in levels.windows(2) {
            let monotonic = if rising {
                pair[1] >= pair[0] - 1e-6
            } else {
                pair[1] <= pair[0] + 1e-6
            };
            assert!(monotonic, "not monotonic across {widths:?}: {levels:?}");
        }
    }

    /// Spec "Leaving Width 0 after a long time": no burst of stale delay or
    /// filter state when Width comes back.
    #[test]
    fn leaving_width_zero_starts_from_current_state() {
        let tone =
            |i: usize, amp: f32| amp * (std::f32::consts::TAU * 200.0 * i as f32 / 48_000.0).sin();
        let mut spread = HrtfSpread::new();
        spread.set_sample_rate(48_000.0);
        spread.set_parameters(0.5, 0.5);
        let mut i = 0;
        for _ in 0..48_000 {
            spread.process(tone(i, 0.8), tone(i, 0.8));
            i += 1;
        }
        spread.set_parameters(0.0, 0.5);
        for _ in 0..96_000 {
            spread.process(tone(i, 0.2), tone(i, 0.2));
            i += 1;
        }
        spread.set_parameters(0.5, 0.5);
        let peak = (0..480)
            .map(|_| {
                let (l, _) = spread.process(tone(i, 0.2), tone(i, 0.2));
                i += 1;
                l.abs()
            })
            .fold(0.0f32, f32::max);
        let steady = steady_rms(0.5, 200.0, 0.2) * std::f32::consts::SQRT_2;
        let difference = 20.0 * (peak / steady).log10();
        assert!(
            difference.abs() <= 0.5,
            "peak {peak:.4} over the first 10 ms, steady {steady:.4} ({difference:+.2} dB)"
        );
    }

    /// Spec "Above the fade range nothing changes": from Width 0.05 the
    /// stage is bit for bit the old one.
    #[test]
    fn widths_from_the_fade_range_up_are_bit_identical() {
        for width in [0.05, 0.3, 1.0] {
            let (mut new, mut old) = (HrtfSpread::new(), HrtfSpread::new());
            for spread in [&mut new, &mut old] {
                spread.set_sample_rate(48_000.0);
                spread.set_parameters(width, 0.5);
            }
            let mut seed = 0x9e37_79b9u32;
            for i in 0..20_000 {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let l = (seed >> 8) as f32 / (1u32 << 24) as f32 - 0.5;
                let r = -0.4 * l;
                let (a, b) = (new.process(l, r), old_spread(&mut old, l, r));
                assert_eq!(
                    (a.0.to_bits(), a.1.to_bits()),
                    (b.0.to_bits(), b.1.to_bits()),
                    "width {width}, sample {i}"
                );
            }
        }
    }

    #[test]
    fn output_bounded() {
        let mut spread = HrtfSpread::new();
        spread.set_sample_rate(48000.0);
        spread.set_parameters(1.0, 1.0);

        for i in 0..100 {
            let left = (i as f32 * 0.1).sin();
            let right = (i as f32 * 0.1 + 1.0).cos();
            let (out_l, out_r) = spread.process(left, right);
            assert!(out_l.abs() <= 1.5, "Left should be bounded");
            assert!(out_r.abs() <= 1.5, "Right should be bounded");
        }
    }
}
