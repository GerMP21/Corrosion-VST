//! HRTF-inspired stereo spread stage.
//!
//! A mid/side widener with a near-field tone. The spreader delays the mid
//! (L + R) signal by up to 1 ms with Width, shapes it with proximity filters
//! levelled so the low end keeps its level at the default proximity, and adds
//! back the undelayed side scaled by `1 + Width`: Spread 1 doubles the side
//! (+6 dB), with no crossfeed (`widen-hrtf-spread`; until then the stage
//! narrowed the image as Width rose). The mid delay is common to both
//! channels: it is not an interaural time difference
//! (`m07-m08-interpolate-echo-and-tidy-spread`).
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

/// Gain on the proximity mix: the mix's low-frequency gain at the default
/// proximity is `0.5 + 0.3·0.5 = 0.65` (the low-pass passes DC, the
/// high-pass doesn't), so this keeps the mono low end at the dry level there.
const MID_LEVEL: f32 = 1.0 / 0.65;

/// Stereo spreader: delayed, proximity-shaped mid plus the widened side.
pub struct HrtfSpread {
    spread_width: f32,
    listener_proximity: f32,

    // Mid-signal delay line, shared by both channels.
    delay_buffer: [f32; DELAY_CAPACITY],
    delay_index: usize,

    // Proximity filter states (one pair: both channels share the mid).
    lpf: f32,
    hpf: f32,

    // Proximity filter coefficients, rate-converted from their 48 kHz
    // values in `set_sample_rate` (`rate-invariant-spread-and-ridge-wrap`):
    // `lpf = lpf·lpf_keep + x·lpf_take`, `hpf = hpf·hpf_keep + (x − lpf)·hpf_take`.
    lpf_take: f32,
    lpf_keep: f32,
    hpf_take: f32,
    hpf_keep: f32,

    sample_rate: f32,
}

impl HrtfSpread {
    /// Creates the spreader with centered, neutral settings.
    pub fn new() -> Self {
        Self {
            spread_width: 0.5,
            listener_proximity: 0.5,
            delay_buffer: [0.0; DELAY_CAPACITY],
            delay_index: 0,
            lpf: 0.0,
            hpf: 0.0,
            lpf_take: LPF_TAKE_48K,
            lpf_keep: 1.0 - LPF_TAKE_48K,
            hpf_take: HPF_TAKE_48K,
            hpf_keep: 1.0 - HPF_TAKE_48K,
            sample_rate: 48000.0,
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

    /// The processed spread: the delayed, proximity-shaped mid plus the side
    /// scaled by `1 + Width`.
    fn process_spread(&mut self, left: f32, right: f32) -> (f32, f32) {
        let mono = (left + right) * 0.5;
        let side = (left - right) * 0.5;

        // Delay the mid signal by up to 1 ms with Width (common to both
        // channels, so not an interaural time difference).
        let max_delay_samples = (self.sample_rate * 0.001) as usize; // 1ms max
        let delay_samples = (max_delay_samples as f32 * self.spread_width) as usize;

        self.delay_buffer[self.delay_index] = mono;

        // Read the delayed mid. The capacity guard never binds: 1 ms fits up
        // to 192 kHz.
        let delay_samples = delay_samples.min(DELAY_CAPACITY - 1);
        let read_index = (self.delay_index + DELAY_CAPACITY - delay_samples) % DELAY_CAPACITY;
        let delayed = self.delay_buffer[read_index];

        self.delay_index = (self.delay_index + 1) % DELAY_CAPACITY;

        // Proximity tilts the mid's tone: closer = more lows and highs.
        let proximity = self.listener_proximity;
        self.lpf = self.lpf * self.lpf_keep + delayed * self.lpf_take;
        self.hpf = self.hpf * self.hpf_keep + (delayed - self.lpf) * self.hpf_take;
        let mid =
            (self.lpf * (0.5 + proximity * 0.3) + self.hpf * (0.3 + proximity * 0.2)) * MID_LEVEL;

        // Widen: the side rises with Width, to twice the dry side at 1.
        let side = side * (1.0 + self.spread_width);

        ((mid + side).clamp(-1.5, 1.5), (mid - side).clamp(-1.5, 1.5))
    }

    /// Clears delay and filter state.
    pub fn reset(&mut self) {
        self.delay_buffer.fill(0.0);
        self.delay_index = 0;
        self.lpf = 0.0;
        self.hpf = 0.0;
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

    /// Spec "48 kHz unchanged" (`rate-invariant-spread-and-ridge-wrap`):
    /// at 48 kHz the rate conversion leaves the proximity filters' raw
    /// 0.2/0.8 and 0.5/0.5 steps exactly.
    #[test]
    fn proximity_filters_keep_their_48k_steps() {
        let mut spread = HrtfSpread::new();
        spread.set_sample_rate(96_000.0);
        spread.set_sample_rate(48_000.0);
        assert_eq!(spread.lpf_take, 0.2);
        assert_eq!(spread.lpf_keep, 0.8);
        assert_eq!(spread.hpf_take, 0.5);
        assert_eq!(spread.hpf_keep, 0.5);
    }

    /// Spec "Above the fade range nothing changes" (`widen-hrtf-spread`):
    /// a pure side input passes at `1 + Width` from the fade range up, with
    /// no crossfeed, no mid leak and no dry input.
    #[test]
    fn the_side_rises_with_width() {
        for width in [0.05f32, 0.5, 1.0] {
            let mut spread = HrtfSpread::new();
            spread.set_sample_rate(48_000.0);
            spread.set_parameters(width, 0.5);
            for i in 0..1_000 {
                let x = 0.3 * (i as f32 * 0.05).sin();
                let (l, r) = spread.process(x, -x);
                let expected = x * (1.0 + width);
                assert!(
                    (l - expected).abs() <= 1e-6 && (r + expected).abs() <= 1e-6,
                    "width {width}, sample {i}: ({l}, {r}), expected ±{expected}"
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
