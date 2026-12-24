//! Space algorithms used by the post-processing chain.
//!
//! The available modes cover a factory room reverb, a spring tank, and a
//! feedback echo, all intended to match the industrial sound vocabulary.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// Selects which spatial effect is active in the post chain.
pub enum SpaceMode {
    Off,
    Factory,
    Spring,
    Echo,
}

impl SpaceMode {
    /// The Space Mode host parameter's value: 0 Off, 1 Factory, 2 Spring,
    /// 3 Echo; anything else is Off.
    pub fn from_int(value: i32) -> Self {
        match value {
            1 => SpaceMode::Factory,
            2 => SpaceMode::Spring,
            3 => SpaceMode::Echo,
            _ => SpaceMode::Off,
        }
    }
}

/// The highest sample rate the Space section sizes its buffers for. Every
/// delay is defined in time and converted with the host rate, so no control
/// position clamps up to this rate (`h10-scale-space-effects-with-sample-rate`).
pub const MAX_SAMPLE_RATE: f32 = 192_000.0;

/// The rate the Space section's delays were tuned at. Delays are written as
/// sample counts at this rate and scaled by `sample_rate / REFERENCE_RATE`,
/// which is exactly 1 here, so 48 kHz delays are the tuned values.
const REFERENCE_RATE: f32 = 48_000.0;

/// `samples_at_48k` (a delay tuned at 48 kHz) at `sample_rate`, times
/// `scale`, as a whole number of samples within `1..capacity`.
fn delay_samples(samples_at_48k: f32, sample_rate: f32, scale: f32, capacity: usize) -> usize {
    let samples = samples_at_48k * scale * (sample_rate / REFERENCE_RATE);
    (samples as usize).clamp(1, capacity - 1)
}

/// Buffer length for a delay of up to `max_samples_at_48k` at
/// `MAX_SAMPLE_RATE`, with a little margin.
const fn capacity_for(max_samples_at_48k: usize) -> usize {
    max_samples_at_48k * (MAX_SAMPLE_RATE as usize / REFERENCE_RATE as usize) + 8
}

/// A zeroed delay buffer, allocated when the processor is built (never on
/// the audio thread).
fn delay_buffer(capacity: usize) -> Box<[f32]> {
    vec![0.0; capacity].into_boxed_slice()
}

/// The Factory combs' delays at 48 kHz and size 0.5's neutral scale of 1:
/// mutually prime, so the combs stay distinct at every size and rate.
const COMB_DELAYS_48K: [usize; 4] = [1553, 1657, 1789, 1913];
/// The largest size scale (`0.5 + 1.5·size` at size 1).
const MAX_SIZE_SCALE: usize = 2;
/// The Factory allpass delays at 48 kHz.
const ALLPASS_DELAYS_48K: [usize; 2] = [200, 300];
/// The right channel's delays sit this many 48 kHz samples (1 ms) above
/// the left's, combs and all-passes alike, so the two tails decorrelate
/// while keeping the same density and decay (a Freeverb-style stereo
/// spread, `smooth-quality-switch-and-stereo-factory`).
const STEREO_SPREAD_48K: usize = 48;
/// Comb and all-pass buffers, long enough for the right channel's spread.
const COMB_CAPACITY: usize = capacity_for((1913 + STEREO_SPREAD_48K) * MAX_SIZE_SCALE);
const ALLPASS_CAPACITY: usize = capacity_for(300 + STEREO_SPREAD_48K);

/// One channel of the Factory room: four parallel combs into two
/// all-passes, its delays the 48 kHz ones plus `spread_48k`.
struct RoomChannel {
    /// Each comb is a ring over its whole buffer, written at `comb_write`
    /// and read `comb_delays` samples back, so its length can change (and
    /// glide) without moving what is stored (`glide-delay-length-controls`).
    comb_buffers: [Box<[f32]>; 4],
    comb_write: [usize; 4],
    comb_delays: [usize; 4],
    allpass_buffers: [Box<[f32]>; 2],
    allpass_indices: [usize; 2],
    allpass_delays: [usize; 2],
    spread_48k: usize,
}

impl RoomChannel {
    fn new(spread_48k: usize) -> Self {
        Self {
            comb_buffers: std::array::from_fn(|_| delay_buffer(COMB_CAPACITY)),
            comb_write: [0; 4],
            comb_delays: COMB_DELAYS_48K.map(|d| d + spread_48k),
            allpass_buffers: std::array::from_fn(|_| delay_buffer(ALLPASS_CAPACITY)),
            allpass_indices: [0; 2],
            allpass_delays: ALLPASS_DELAYS_48K.map(|d| d + spread_48k),
            spread_48k,
        }
    }

    /// Recompute the delays from their 48 kHz values, the size scale and
    /// the sample rate (never from the previous delays, so repeated
    /// updates can't compound).
    fn update_delays(&mut self, size_scale: f32, sample_rate: f32) {
        for (delay, base) in self.comb_delays.iter_mut().zip(COMB_DELAYS_48K) {
            let samples = (base + self.spread_48k) as f32;
            *delay = delay_samples(samples, sample_rate, size_scale, COMB_CAPACITY);
        }
        let allpasses = self
            .allpass_delays
            .iter_mut()
            .zip(&mut self.allpass_indices);
        for ((delay, index), base) in allpasses.zip(ALLPASS_DELAYS_48K) {
            let samples = (base + self.spread_48k) as f32;
            *delay = delay_samples(samples, sample_rate, 1.0, ALLPASS_CAPACITY);
            *index %= *delay;
        }
    }

    /// One sample through the combs and all-passes, before the wet gain.
    /// `glided_scale` is the size's delay scale while Size glides (the
    /// combs read between samples), `None` once settled.
    #[inline(always)]
    fn process(
        &mut self,
        input: f32,
        glided_scale: Option<f32>,
        feedback: f32,
        clutter_mod: f32,
    ) -> f32 {
        let mut comb_sum = 0.0;
        for i in 0..4 {
            let write = self.comb_write[i];
            let buffer_val = if let Some(scale) = glided_scale {
                let delay = ((COMB_DELAYS_48K[i] + self.spread_48k) as f32 * scale)
                    .clamp(1.0, (COMB_CAPACITY - 2) as f32);
                read_linear(&self.comb_buffers[i], write, delay)
            } else {
                let read = (write + COMB_CAPACITY - self.comb_delays[i]) % COMB_CAPACITY;
                self.comb_buffers[i][read]
            };

            let new_val = input + buffer_val * feedback * clutter_mod;
            self.comb_buffers[i][write] = new_val;
            self.comb_write[i] = (write + 1) % COMB_CAPACITY;

            comb_sum += buffer_val;
        }

        let comb_out = comb_sum * 0.25;

        // Allpass diffusion
        let mut ap_out = comb_out;
        for i in 0..2 {
            let delay = self.allpass_delays[i];
            let buffer_val = self.allpass_buffers[i][self.allpass_indices[i]];
            let new_val = ap_out + buffer_val * 0.5;
            self.allpass_buffers[i][self.allpass_indices[i]] = new_val;
            self.allpass_indices[i] = (self.allpass_indices[i] + 1) % delay;
            ap_out = buffer_val - ap_out * 0.5;
        }
        ap_out
    }

    fn reset(&mut self) {
        self.comb_buffers
            .iter_mut()
            .for_each(|buffer| buffer.fill(0.0));
        self.allpass_buffers
            .iter_mut()
            .for_each(|buffer| buffer.fill(0.0));
    }
}

/// Factory-room reverb approximation with comb and allpass diffusion: a
/// stereo room from a mono input, the right channel's delays 1 ms longer
/// than the left's (the left is the old mono room exactly).
pub struct FactoryReverb {
    size: f32,
    clutter: f32,
    wall_impedance: f32,

    /// Left and right rooms, buffers sized for `MAX_SAMPLE_RATE`.
    channels: [RoomChannel; 2],

    /// The size the combs (and the wet gain) are at: it glides toward Size,
    /// the longest comb moving at most one sample per sample, and equals it
    /// exactly once settled (`glide-delay-length-controls`).
    size_current: f64,
    size_primed: bool,
    glide_coeff: f64,

    sample_rate: f32,
}

impl FactoryReverb {
    /// Creates the factory reverb with default size and damping.
    pub fn new() -> Self {
        Self {
            size: 0.5,
            clutter: 0.3,
            wall_impedance: 0.5,
            channels: [RoomChannel::new(0), RoomChannel::new(STEREO_SPREAD_48K)],
            size_current: 0.5,
            size_primed: false,
            glide_coeff: delay_glide_coeff(48_000.0),
            sample_rate: 48000.0,
        }
    }

    /// Sets room size, clutter, and wall impedance.
    pub fn set_parameters(&mut self, size: f32, clutter: f32, impedance: f32) {
        self.size = size.clamp(0.0, 1.0);
        self.clutter = clutter.clamp(0.0, 1.0);
        self.wall_impedance = impedance.clamp(0.0, 1.0);
        self.update_delays();
    }

    /// Recomputes delay relationships for the current sample rate.
    pub fn set_sample_rate(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate;
        self.glide_coeff = delay_glide_coeff(sample_rate);
        self.size_primed = false;
        self.update_delays();
    }

    /// Samples the longest comb moves per unit of Size at this rate (the
    /// left channel's, the glide's speed reference).
    fn longest_comb_per_size(&self) -> f64 {
        f64::from(COMB_DELAYS_48K[3] as f32 * 1.5 * (self.sample_rate / REFERENCE_RATE))
    }

    fn update_delays(&mut self) {
        let size_scale = 0.5 + self.size * 1.5;
        for channel in &mut self.channels {
            channel.update_delays(size_scale, self.sample_rate);
        }
    }

    /// Processes one mono sample through the room and returns its left and
    /// right wets.
    pub fn process(&mut self, input: f32) -> (f32, f32) {
        if self.size < 0.001 {
            return (0.0, 0.0);
        }

        // Size glides; settled, the combs read their exact whole-sample
        // delays, and while moving between samples (linear).
        let target = f64::from(self.size);
        if !self.size_primed {
            self.size_primed = true;
            self.size_current = target;
        }
        let per_size = self.longest_comb_per_size();
        self.size_current = glide_step(
            self.size_current,
            target,
            self.glide_coeff,
            1.0 / per_size,
            DELAY_GLIDE_SNAP_SAMPLES / per_size,
        );
        let gliding = self.size_current != target;
        // Worked out only while gliding: this runs every sample.
        let glided_scale = if gliding {
            Some((0.5 + self.size_current * 1.5) as f32 * (self.sample_rate / REFERENCE_RATE))
        } else {
            None
        };

        let feedback = 0.7 + self.wall_impedance * 0.28;
        let clutter_mod = 1.0 - self.clutter * 0.3;
        let [left, right] = &mut self.channels;
        let left = left.process(input, glided_scale, feedback, clutter_mod);
        let right = right.process(input, glided_scale, feedback, clutter_mod);

        // The wet gain follows the glided size too, so a Size step isn't a
        // gain step.
        let gain = if gliding {
            self.size_current as f32
        } else {
            self.size
        };
        (left * gain, right * gain)
    }

    /// Clears the delay and diffusion state.
    pub fn reset(&mut self) {
        for channel in &mut self.channels {
            channel.reset();
        }
        self.size_primed = false;
    }
}

impl Default for FactoryReverb {
    fn default() -> Self {
        Self::new()
    }
}

/// The spring's longest delay (80 ms × 1.5 at the largest tank), at 48 kHz.
const SPRING_CAPACITY: usize = capacity_for(3840 * 3 / 2);

/// Spring-tank reverb approximation with dispersion.
pub struct SpringReverb {
    tension: f32,
    stiffness: f32,
    tank_size: f32,

    // Delay line for spring simulation, sized for the largest tank at
    // `MAX_SAMPLE_RATE`.
    // A ring over the whole buffer, written at `delay_index` and read
    // `delay_length` samples back (`glide-delay-length-controls`).
    delay_buffer: Box<[f32]>,
    delay_index: usize,
    delay_length: usize,

    // Dispersion filter (creates the "pew" sound)
    dispersion_state: f32,
    /// The dispersion one-pole's step for the current Wire Stiffness,
    /// rate-converted from its 48 kHz value so its corner stays in place
    /// (`rate-invariant-spread-and-ridge-wrap`); set with the parameters.
    dispersion_coeff: f32,
    /// The tank size the delay (and the wet gain) are at: it glides toward
    /// Tank Size, the delay moving at most one sample per sample, and
    /// equals it exactly once settled (`glide-delay-length-controls`).
    tank_current: f64,
    tank_primed: bool,
    glide_coeff: f64,

    sample_rate: f32,
}

impl SpringReverb {
    /// Creates the spring reverb with default tension and tank size.
    pub fn new() -> Self {
        Self {
            tension: 0.5,
            stiffness: 0.5,
            tank_size: 0.5,
            delay_buffer: delay_buffer(SPRING_CAPACITY),
            delay_index: 0,
            delay_length: 4000,
            dispersion_state: 0.0,
            dispersion_coeff: 0.7,
            tank_current: 0.5,
            tank_primed: false,
            glide_coeff: delay_glide_coeff(48_000.0),
            sample_rate: 48000.0,
        }
    }

    /// Sets spring tension, stiffness, and tank size.
    pub fn set_parameters(&mut self, tension: f32, stiffness: f32, tank_size: f32) {
        self.tension = tension.clamp(0.0, 1.0);
        self.stiffness = stiffness.clamp(0.0, 1.0);
        self.tank_size = tank_size.clamp(0.0, 1.0);
        self.update_delay();
    }

    /// Recomputes the delay length for the current sample rate.
    pub fn set_sample_rate(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate;
        self.glide_coeff = delay_glide_coeff(sample_rate);
        self.tank_primed = false;
        self.update_delay();
    }

    fn update_delay(&mut self) {
        // A slack wire (0) is dark, a stiff one (1) passes everything; the
        // default (0.5) is where it always was (`fix-inert-controls`: 0.5–0.9
        // before, under the floor). Tuned at 48 kHz: 0.15, 0.7 and 1.0.
        let off_default = self.stiffness - 0.5;
        let reach = if off_default < 0.0 { 0.7 } else { 0.2 };
        let coeff_48k = 0.5 + self.stiffness * 0.4 + off_default * reach;
        self.dispersion_coeff = crate::dsp::utils::rate::smoother(
            coeff_48k,
            crate::dsp::utils::rate::ratio(self.sample_rate),
        );
        let base_delay = (self.sample_rate * 0.08) as usize; // 80ms base
        self.delay_length = (base_delay as f32 * (0.5 + self.tank_size)) as usize;
        // A guard only: the largest tank fits at every supported rate.
        self.delay_length = self.delay_length.clamp(1, SPRING_CAPACITY - 1);
    }

    /// Processes one mono sample through the spring model.
    pub fn process(&mut self, input: f32) -> f32 {
        if self.tank_size < 0.001 {
            return 0.0;
        }

        // Tank Size glides; settled, the delay is the exact whole-sample
        // length, and while moving it is read between samples (linear).
        let target = f64::from(self.tank_size);
        if !self.tank_primed {
            self.tank_primed = true;
            self.tank_current = target;
        }
        let base_delay = (self.sample_rate * 0.08) as usize as f32;
        let per_tank = f64::from(base_delay);
        self.tank_current = glide_step(
            self.tank_current,
            target,
            self.glide_coeff,
            1.0 / per_tank,
            DELAY_GLIDE_SNAP_SAMPLES / per_tank,
        );
        let gliding = self.tank_current != target;
        let delay_sample = if gliding {
            let delay = (base_delay * (0.5 + self.tank_current as f32))
                .clamp(1.0, (SPRING_CAPACITY - 2) as f32);
            read_linear(&self.delay_buffer, self.delay_index, delay)
        } else {
            let read = (self.delay_index + SPRING_CAPACITY - self.delay_length) % SPRING_CAPACITY;
            self.delay_buffer[read]
        };

        // Feedback with dispersion (stiffness creates high-freq outrun).
        let k = self.dispersion_coeff;
        self.dispersion_state = self.dispersion_state * (1.0 - k) + delay_sample * k;

        let feedback = 0.6 + self.tension * 0.35;
        let new_sample = input + self.dispersion_state * feedback;

        self.delay_buffer[self.delay_index] = new_sample;
        self.delay_index = (self.delay_index + 1) % SPRING_CAPACITY;

        // Output with sloshy character; the gain follows the glided tank.
        if gliding {
            delay_sample * self.tank_current as f32 * 0.7
        } else {
            delay_sample * self.tank_size * 0.7
        }
    }

    /// Clears the spring state and rewinds the delay line.
    pub fn reset(&mut self) {
        self.delay_buffer.fill(0.0);
        self.delay_index = 0;
        self.dispersion_state = 0.0;
        self.tank_primed = false;
    }
}

impl Default for SpringReverb {
    fn default() -> Self {
        Self::new()
    }
}

/// The echo's longest delay at 48 kHz: 0.8 s with +10 % modulation.
const ECHO_CAPACITY: usize = capacity_for(38_400 * 11 / 10);

/// Stereo echo with gentle modulation and damping.
pub struct FactoryEcho {
    delay_time: f32,
    machinery_movement: f32,
    high_frequency_damping: f32,
    // Sized for the longest delay at `MAX_SAMPLE_RATE`.
    delay_buffer_left: Box<[f32]>,
    delay_buffer_right: Box<[f32]>,
    write_index: usize,
    sample_rate: f32,
    phase: f32,
    /// One-pole low-pass in the feedback path (High Frequency Damping): its
    /// coefficient, 1 when bypassed, and its per-channel state
    /// (`m07-m08-interpolate-echo-and-tidy-spread`).
    damping_coeff: f32,
    damping_state: [f32; 2],
    /// Machinery Movement as the modulation actually uses it, smoothed
    /// toward the knob (`ECHO_MOVEMENT_SMOOTHING_SECONDS`), and the
    /// smoother's per-sample coefficient. Without it, changing the knob
    /// jumped the delay to wherever the free-running LFO was: tens of
    /// samples, an audible tick.
    movement_smoothed: f32,
    movement_coeff: f32,
    /// The delay in samples the read head is at: it glides toward the
    /// Delay Time's delay (`DelayGlide`) and equals it exactly once settled
    /// (`glide-delay-length-controls`).
    delay_current: f64,
    /// Whether `delay_current` has been set since `new`, `reset` or a rate
    /// change: the first processed sample takes the target at once.
    delay_primed: bool,
    /// The glide's per-sample one-pole coefficient (`DELAY_GLIDE_SECONDS`).
    glide_coeff: f64,
}

/// The echo's wet level. It was `1 − 0.6 · HF Damping` (the old broadband
/// "damping"); this is that gain at the default 0.5, so the repeats' low end
/// is unchanged at the default and the knob now sets tone only.
const ECHO_WET_GAIN: f32 = 0.7;
/// High Frequency Damping's low-pass cutoff at 0 (bypassed) and at 1.
const ECHO_DAMPING_CUTOFF_OPEN_HZ: f32 = 20_000.0;
const ECHO_DAMPING_CUTOFF_DARK_HZ: f32 = 1_500.0;
/// Time constant of the Machinery Movement smoother (as the master drive's).
const ECHO_MOVEMENT_SMOOTHING_SECONDS: f32 = 0.02;

/// Time constant of the delay-length glides (Echo Delay Time, Factory Size,
/// Spring Tank Size): small moves take about this long; large ones are
/// limited by the speed cap, one sample per sample, so the read head moves
/// between standing still and twice real time, like varispeed tape
/// (`glide-delay-length-controls`).
const DELAY_GLIDE_SECONDS: f32 = 0.05;
/// A glide closer than this to its target, in samples of the longest line it
/// moves, snaps to the target, so a settled delay reads exactly as a static
/// one.
const DELAY_GLIDE_SNAP_SAMPLES: f64 = 1e-3;

/// `buffer` (a ring written at `write`) read `delay` samples back, between
/// samples by linear interpolation; `delay` is at least 1.
#[inline]
fn read_linear(buffer: &[f32], write: usize, delay: f32) -> f32 {
    let len = buffer.len();
    let whole = delay.floor();
    let t = delay - whole;
    let whole = whole as usize;
    let newer = buffer[(write + len - whole) % len];
    let older = buffer[(write + len - whole - 1) % len];
    newer + (older - newer) * t
}

/// The glides' per-sample one-pole coefficient at `sample_rate`.
fn delay_glide_coeff(sample_rate: f32) -> f64 {
    1.0 - (-1.0 / (f64::from(DELAY_GLIDE_SECONDS) * f64::from(sample_rate.max(1.0)))).exp()
}

/// One step of a delay glide: `current` moves toward `target` by the
/// one-pole step `k`, at most `max_step` per sample, and snaps to `target`
/// when within `snap`. Returns the new value. In `f64`: in `f32` a 50 ms
/// one-pole at 29 000 samples stalls a few samples short of its target,
/// where its step falls under half an `f32` step, and never snaps.
#[inline]
fn glide_step(current: f64, target: f64, k: f64, max_step: f64, snap: f64) -> f64 {
    let distance = target - current;
    if distance.abs() < snap {
        target
    } else {
        current + (distance * k).clamp(-max_step, max_step)
    }
}

/// 4-point, 3rd-order Hermite interpolation between `x0` and `x1` at `t`
/// (0..1), with neighbours `xm1` and `x2`. Returns `x0` exactly at `t = 0`.
#[inline]
fn hermite(xm1: f32, x0: f32, x1: f32, x2: f32, t: f32) -> f32 {
    let c1 = 0.5 * (x1 - xm1);
    let c2 = xm1 - 2.5 * x0 + 2.0 * x1 - 0.5 * x2;
    let c3 = 0.5 * (x2 - xm1) + 1.5 * (x0 - x1);
    ((c3 * t + c2) * t + c1) * t + x0
}

impl FactoryEcho {
    /// Creates the factory echo with default delay and damping.
    pub fn new() -> Self {
        Self {
            delay_time: 0.25,
            machinery_movement: 0.0,
            high_frequency_damping: 0.5,
            delay_buffer_left: delay_buffer(ECHO_CAPACITY),
            delay_buffer_right: delay_buffer(ECHO_CAPACITY),
            write_index: 0,
            sample_rate: 48000.0,
            phase: 0.0,
            damping_coeff: 1.0,
            damping_state: [0.0; 2],
            movement_smoothed: 0.0,
            movement_coeff: 1.0,
            delay_current: 0.0,
            delay_primed: false,
            glide_coeff: delay_glide_coeff(48_000.0),
        }
        .with_damping_updated()
        .with_movement_smoother_updated()
    }

    fn with_damping_updated(mut self) -> Self {
        self.update_damping();
        self
    }

    fn with_movement_smoother_updated(mut self) -> Self {
        self.update_movement_smoother();
        self
    }

    fn update_movement_smoother(&mut self) {
        self.movement_coeff =
            1.0 - (-1.0 / (ECHO_MOVEMENT_SMOOTHING_SECONDS * self.sample_rate.max(1.0))).exp();
    }

    /// Re-derive the damping low-pass coefficient from the knob and the
    /// rate: the cutoff falls exponentially from 20 kHz (filter bypassed,
    /// coefficient exactly 1, at 0) to 1.5 kHz at 1, and the coefficient
    /// comes from the cutoff in hertz, so the tone is the same at every rate.
    fn update_damping(&mut self) {
        let amount = self.high_frequency_damping;
        self.damping_coeff = if amount <= 0.0 {
            1.0
        } else {
            let cutoff = ECHO_DAMPING_CUTOFF_OPEN_HZ
                * (ECHO_DAMPING_CUTOFF_DARK_HZ / ECHO_DAMPING_CUTOFF_OPEN_HZ).powf(amount);
            1.0 - (-std::f32::consts::TAU * cutoff / self.sample_rate.max(1.0)).exp()
        };
    }

    /// Sets delay time, machinery movement, and HF damping.
    pub fn set_parameters(
        &mut self,
        delay_time: f32,
        machinery_movement: f32,
        high_frequency_damping: f32,
    ) {
        self.delay_time = delay_time.clamp(0.0, 1.0);
        self.machinery_movement = machinery_movement.clamp(0.0, 1.0);
        self.high_frequency_damping = high_frequency_damping.clamp(0.0, 1.0);
        self.update_damping();
    }

    /// Stores the active sample rate used to derive delay times. The glide
    /// is re-primed: its length is in samples.
    pub fn set_sample_rate(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate;
        self.update_damping();
        self.update_movement_smoother();
        self.glide_coeff = delay_glide_coeff(sample_rate);
        self.delay_primed = false;
    }

    /// Processes one stereo frame through the echo lines.
    pub fn process_stereo(&mut self, left: f32, right: f32) -> (f32, f32) {
        let target = (0.02 + self.delay_time * 0.78) * self.sample_rate;
        let target_f64 = f64::from(target);
        if !self.delay_primed {
            self.delay_primed = true;
            self.delay_current = target_f64;
        }
        self.delay_current = glide_step(
            self.delay_current,
            target_f64,
            self.glide_coeff,
            1.0,
            DELAY_GLIDE_SNAP_SAMPLES,
        );
        let gliding = self.delay_current != target_f64;
        // Settled, this is exactly the static delay.
        let base_delay = if gliding {
            self.delay_current as f32
        } else {
            target
        };
        // The modulation follows the knob through a smoother, so turning
        // Machinery Movement (or automating it) moves the delay gradually.
        // It snaps to exactly 0 once the knob is at 0 and the remainder is
        // inaudible, so an unmodulated echo reads whole samples again.
        self.movement_smoothed +=
            self.movement_coeff * (self.machinery_movement - self.movement_smoothed);
        if self.machinery_movement == 0.0 && self.movement_smoothed < 1e-6 {
            self.movement_smoothed = 0.0;
        }
        let movement = self.movement_smoothed;
        self.phase += (0.05 + movement * 2.0) / self.sample_rate;
        if self.phase >= 1.0 {
            self.phase -= 1.0;
        }

        let modulation = (self.phase * std::f32::consts::TAU).sin() * movement * 0.1;
        // Unmodulated, the delay is rounded to a whole sample (f32 puts 0.8 s
        // at 38 399.998 samples at 48 kHz), so repeats stay single samples at
        // the configured time. Modulated, it is read between samples with a
        // Hermite interpolator, so the sweep glides instead of repeating and
        // skipping samples (`m07-m08-interpolate-echo-and-tidy-spread`). The
        // clamp is a guard only: the longest delay fits at every supported
        // rate, and 2 samples keep the interpolator's newest point written.
        // While Delay Time glides, the delay is read between samples too.
        let delay = if movement > 0.0 {
            base_delay * (1.0 + modulation)
        } else if gliding {
            base_delay
        } else {
            base_delay.round()
        }
        .clamp(2.0, (ECHO_CAPACITY - 3) as f32);
        let whole = delay.floor();
        let t = delay - whole;
        let whole = whole as usize;
        let at = |offset: usize| (self.write_index + ECHO_CAPACITY - offset) % ECHO_CAPACITY;
        let (i0, i1, i2, i3) = (at(whole - 1), at(whole), at(whole + 1), at(whole + 2));
        let read = |buffer: &[f32]| {
            if t == 0.0 {
                buffer[i1]
            } else {
                hermite(buffer[i0], buffer[i1], buffer[i2], buffer[i3], t)
            }
        };
        let wet_left_raw = read(&self.delay_buffer_left);
        let wet_right_raw = read(&self.delay_buffer_right);

        // High Frequency Damping: a one-pole low-pass inside the feedback
        // loop, so each repeat is darker than the last; bypassed at 0.
        let k = self.damping_coeff;
        let (wet_left, wet_right) = if k < 1.0 {
            self.damping_state[0] += k * (wet_left_raw - self.damping_state[0]);
            self.damping_state[1] += k * (wet_right_raw - self.damping_state[1]);
            (
                self.damping_state[0] * ECHO_WET_GAIN,
                self.damping_state[1] * ECHO_WET_GAIN,
            )
        } else {
            (wet_left_raw * ECHO_WET_GAIN, wet_right_raw * ECHO_WET_GAIN)
        };

        self.delay_buffer_left[self.write_index] = left + wet_left * 0.45;
        self.delay_buffer_right[self.write_index] = right + wet_right * 0.45;
        self.write_index = (self.write_index + 1) % ECHO_CAPACITY;

        (wet_left, wet_right)
    }

    /// Clears the echo buffers and modulation phase.
    pub fn reset(&mut self) {
        self.delay_buffer_left.fill(0.0);
        self.delay_buffer_right.fill(0.0);
        self.write_index = 0;
        self.phase = 0.0;
        self.damping_state = [0.0; 2];
        self.movement_smoothed = 0.0;
        self.delay_primed = false;
    }
}

impl Default for FactoryEcho {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `tidy-review-nits` (O8): the host's 0–3, anything else Off.
    #[test]
    fn space_mode_from_int_maps_every_value_and_falls_back_to_off() {
        assert_eq!(SpaceMode::from_int(0), SpaceMode::Off);
        assert_eq!(SpaceMode::from_int(1), SpaceMode::Factory);
        assert_eq!(SpaceMode::from_int(2), SpaceMode::Spring);
        assert_eq!(SpaceMode::from_int(3), SpaceMode::Echo);
        assert_eq!(SpaceMode::from_int(4), SpaceMode::Off);
        assert_eq!(SpaceMode::from_int(-1), SpaceMode::Off);
    }

    #[test]
    fn factory_processes_without_nan() {
        let mut reverb = FactoryReverb::new();
        reverb.set_sample_rate(48000.0);

        for i in 0..100 {
            let input = if i == 0 { 1.0 } else { 0.0 };
            let output = reverb.process(input).0;
            assert!(output.is_finite(), "Factory output should be finite");
        }
    }

    #[test]
    fn spring_processes_without_nan() {
        let mut reverb = SpringReverb::new();
        reverb.set_sample_rate(48000.0);

        for i in 0..100 {
            let input = if i == 0 { 1.0 } else { 0.0 };
            let output = reverb.process(input);
            assert!(output.is_finite(), "Spring output should be finite");
        }
    }

    #[test]
    fn spring_reset_rewinds_the_delay_line() {
        let mut reverb = SpringReverb::new();
        reverb.set_sample_rate(48_000.0);
        for i in 0..1_234 {
            reverb.process((i as f32 * 0.1).sin());
        }
        assert_ne!(reverb.delay_index, 0);
        reverb.reset();
        assert_eq!(reverb.delay_index, 0);
    }

    #[test]
    fn spring_delay_index_stays_inside_a_shorter_delay() {
        // Default tank 0.5 at 48 kHz: 3,840 samples. Park the write position
        // past where the shortest tank's delay (1,920) ends, then shrink the
        // tank: the ring reads `delay_length` back from the write position,
        // so every index stays inside the buffer and processing goes on.
        let mut reverb = SpringReverb::new();
        reverb.set_sample_rate(48_000.0);
        for _ in 0..3_000 {
            reverb.process(0.1);
        }
        reverb.set_parameters(0.5, 0.5, 0.001);
        for _ in 0..10_000 {
            assert!(reverb.process(0.1).is_finite());
            assert!(reverb.delay_index < SPRING_CAPACITY);
        }
        assert_eq!(reverb.delay_length, 1_923);
    }

    #[test]
    fn factory_size_scales_delays_monotonically() {
        let mut small = FactoryReverb::new();
        small.set_sample_rate(48000.0);
        small.set_parameters(0.2, 0.3, 0.5);

        let mut large = FactoryReverb::new();
        large.set_sample_rate(48000.0);
        large.set_parameters(0.9, 0.3, 0.5);

        for i in 0..4 {
            assert!(
                large.channels[0].comb_delays[i] > small.channels[0].comb_delays[i],
                "larger factory_size should yield longer comb delays (idx {i}): \
                 large={} small={}",
                large.channels[0].comb_delays[i],
                small.channels[0].comb_delays[i]
            );
        }
    }

    #[test]
    fn factory_delays_stable_across_repeated_updates() {
        // Regression: update_delays used to rescale comb_delays from their own
        // prior values, so repeated identical updates railed them to the clamp.
        let mut reverb = FactoryReverb::new();
        reverb.set_sample_rate(48000.0);
        reverb.set_parameters(0.5, 0.3, 0.5);
        let first = reverb.channels[0].comb_delays;

        for _ in 0..1000 {
            reverb.set_parameters(0.5, 0.3, 0.5);
        }

        assert_eq!(
            first, reverb.channels[0].comb_delays,
            "repeated identical updates must not drift the comb delays"
        );
    }

    #[test]
    fn zero_size_produces_zero() {
        let mut reverb = FactoryReverb::new();
        reverb.set_sample_rate(48000.0);
        reverb.set_parameters(0.0, 0.5, 0.5);

        let output = reverb.process(1.0).0;
        assert_eq!(output, 0.0, "Zero size should produce zero output");
    }

    // --- Sample-rate independence (h10-scale-space-effects-with-sample-rate) ---

    const RATES: [f32; 5] = [44_100.0, 48_000.0, 88_200.0, 96_000.0, 192_000.0];

    /// Seconds for the Schroeder energy decay of `output` to fall 30 dB.
    fn t30(output: &[f32], sample_rate: f32) -> f32 {
        let mut remaining: f64 = output.iter().map(|&y| (y as f64) * (y as f64)).sum();
        let total = remaining;
        for (i, &y) in output.iter().enumerate() {
            if remaining <= total * 1e-3 {
                return i as f32 / sample_rate;
            }
            remaining -= (y as f64) * (y as f64);
        }
        f32::INFINITY
    }

    /// Index of the first sample above 1e-6 in magnitude.
    fn first_arrival(output: &[f32]) -> usize {
        output
            .iter()
            .position(|y| y.abs() > 1e-6)
            .unwrap_or(usize::MAX)
    }

    fn factory_impulse(sample_rate: f32, size: f32, seconds: f32) -> Vec<f32> {
        let mut reverb = FactoryReverb::new();
        reverb.set_sample_rate(sample_rate);
        reverb.set_parameters(size, 0.3, 0.5);
        (0..(seconds * sample_rate) as usize)
            .map(|i| reverb.process(if i == 0 { 1.0 } else { 0.0 }).0)
            .collect()
    }

    fn echo_impulse(sample_rate: f32, delay_time: f32) -> Vec<f32> {
        let mut echo = FactoryEcho::new();
        echo.set_sample_rate(sample_rate);
        echo.set_parameters(delay_time, 0.0, 0.0);
        (0..(0.9 * sample_rate) as usize)
            .map(|i| echo.process_stereo(if i == 0 { 1.0 } else { 0.0 }, 0.0).0)
            .collect()
    }

    fn spring_impulse(sample_rate: f32, tank: f32) -> Vec<f32> {
        let mut spring = SpringReverb::new();
        spring.set_sample_rate(sample_rate);
        spring.set_parameters(0.5, 0.5, tank);
        (0..(0.2 * sample_rate) as usize)
            .map(|i| spring.process(if i == 0 { 1.0 } else { 0.0 }))
            .collect()
    }

    #[test]
    fn factory_decay_does_not_depend_on_the_sample_rate() {
        let reference = t30(&factory_impulse(48_000.0, 0.5, 4.0), 48_000.0);
        let times: Vec<f32> = RATES
            .iter()
            .map(|&rate| t30(&factory_impulse(rate, 0.5, 4.0), rate))
            .collect();
        println!("FACTORY T30 at {RATES:?} Hz: {times:.4?} s");
        for rate in RATES {
            let time = t30(&factory_impulse(rate, 0.5, 4.0), rate);
            println!("FACTORY T30 {rate}: {time:.4} s");
            assert!(
                (time / reference - 1.0).abs() <= 0.05,
                "{rate} Hz: T30 {time:.4} s vs {reference:.4} s at 48 kHz"
            );
        }
    }

    #[test]
    fn echo_reaches_its_full_delay_at_every_rate() {
        for rate in RATES {
            let arrival = first_arrival(&echo_impulse(rate, 1.0));
            let expected = 0.8 * rate;
            println!(
                "ECHO 0.8 s {rate}: first echo at {arrival} samples ({:.4} s)",
                arrival as f32 / rate
            );
            assert!(
                (arrival as f32 - expected).abs() <= 1.0,
                "{rate} Hz: first echo at {arrival}, expected {expected}"
            );
        }
    }

    #[test]
    fn spring_delay_does_not_depend_on_the_sample_rate() {
        let at = |rate: f32| first_arrival(&spring_impulse(rate, 1.0)) as f32 / rate;
        let (low, high) = (at(48_000.0), at(192_000.0));
        println!("SPRING tank 1: {low:.5} s at 48 kHz, {high:.5} s at 192 kHz");
        assert!(
            (low - high).abs() <= 1.0 / 48_000.0,
            "tank 1: first echo {low:.5} s at 48 kHz, {high:.5} s at 192 kHz"
        );
    }

    /// The spring's impulse response at tank 0.5 (an 80 ms loop) and its
    /// loop length in samples.
    fn spring_response(sample_rate: f32, stiffness: f32) -> (Vec<f32>, usize) {
        let mut spring = SpringReverb::new();
        spring.set_sample_rate(sample_rate);
        spring.set_parameters(0.5, stiffness, 0.5);
        let out = (0..(0.3 * sample_rate) as usize)
            .map(|i| spring.process(if i == 0 { 1.0 } else { 0.0 }))
            .collect();
        (out, spring.delay_length)
    }

    /// Level (dB) per third-octave band (100 Hz to 16 kHz) of the first echo
    /// that has been through the dispersion filter: the second arrival, one
    /// loop after the first. The first arrival leaves the delay line before
    /// the filter, so it is the same at every rate.
    fn filtered_echo_bands(sample_rate: f32, stiffness: f32) -> Vec<f64> {
        let (out, loop_length) = spring_response(sample_rate, stiffness);
        let echo = &out[2 * loop_length..3 * loop_length];
        (0..=22)
            .map(|i| {
                let centre = 100.0 * 2f64.powf(i as f64 / 3.0);
                let (low, high) = (centre / 2f64.powf(1.0 / 6.0), centre * 2f64.powf(1.0 / 6.0));
                const POINTS: usize = 16;
                let power: f64 = (0..POINTS)
                    .map(|j| {
                        let f = low + (high - low) * (j as f64 + 0.5) / POINTS as f64;
                        let w = std::f64::consts::TAU * f / f64::from(sample_rate);
                        let (re, im) =
                            echo.iter()
                                .enumerate()
                                .fold((0.0, 0.0), |(re, im), (n, &y)| {
                                    (
                                        re + f64::from(y) * (w * n as f64).cos(),
                                        im - f64::from(y) * (w * n as f64).sin(),
                                    )
                                });
                        re * re + im * im
                    })
                    .sum::<f64>()
                    / POINTS as f64;
                10.0 * power.log10()
            })
            .collect()
    }

    /// Spec "Spring tone at 96 kHz" (`rate-invariant-spread-and-ridge-wrap`):
    /// within 1 dB of 48 kHz up to the 12.5 kHz band, 1.5 dB in the 16 kHz
    /// band, where the 48 kHz one-pole is itself warped by its nearness to
    /// Nyquist (maintainer, 2026-12-02).
    #[test]
    fn spring_dispersion_does_not_depend_on_the_sample_rate() {
        let mut misses = Vec::new();
        for stiffness in [0.0, 0.5, 1.0] {
            let (low, high) = (
                filtered_echo_bands(48_000.0, stiffness),
                filtered_echo_bands(96_000.0, stiffness),
            );
            for (i, (a, b)) in low.iter().zip(&high).enumerate() {
                let centre = 100.0 * 2f64.powf(i as f64 / 3.0);
                let bound = if centre < 14_000.0 { 1.0 } else { 1.5 };
                if (b - a).abs() > bound {
                    misses.push(format!(
                        "Wire Stiffness {stiffness}, {centre:.0} Hz: {:+.2} dB",
                        b - a
                    ));
                }
            }
        }
        assert!(misses.is_empty(), "{}", misses.join("\n"));
    }

    /// Spec "48 kHz unchanged": the spring bit for bit as it was at 48 kHz,
    /// against a copy of its old loop.
    #[test]
    fn spring_is_bit_identical_at_48k() {
        for stiffness in [0.0, 0.3, 0.5, 0.8, 1.0] {
            let mut spring = SpringReverb::new();
            spring.set_sample_rate(48_000.0);
            spring.set_parameters(0.7, stiffness, 0.4);
            let length = spring.delay_length;
            let (mut buffer, mut index, mut state) = (vec![0.0f32; length], 0usize, 0.0f32);
            let off_default = stiffness - 0.5;
            let reach = if off_default < 0.0 { 0.7 } else { 0.2 };
            let k = 0.5 + stiffness * 0.4 + off_default * reach;
            let feedback = 0.6 + 0.7 * 0.35;
            for i in 0..20_000 {
                let input = if i % 997 == 0 { 1.0 } else { 0.0 };
                let delayed = buffer[index];
                state = state * (1.0 - k) + delayed * k;
                buffer[index] = input + state * feedback;
                index = (index + 1) % length;
                let expected = delayed * 0.4 * 0.7;
                let got = spring.process(input);
                assert_eq!(
                    got.to_bits(),
                    expected.to_bits(),
                    "stiffness {stiffness}, sample {i}"
                );
            }
        }
    }

    #[test]
    fn echo_delay_time_covers_its_whole_range() {
        let rate = 96_000.0;
        let delays: Vec<f32> = (0..=20)
            .map(|step| first_arrival(&echo_impulse(rate, step as f32 / 20.0)) as f32 / rate)
            .collect();
        println!("ECHO sweep at 96 kHz: {delays:.4?}");
        assert!(
            (delays[0] - 0.02).abs() <= 1.0 / rate,
            "Delay Time 0: {:.5} s",
            delays[0]
        );
        assert!(
            (delays[20] - 0.8).abs() <= 1.0 / rate,
            "Delay Time 1: {:.5} s",
            delays[20]
        );
        for pair in delays.windows(2) {
            assert!(pair[1] > pair[0], "not rising: {delays:.4?}");
        }
    }

    /// The Factory room's left and right wets for an impulse at `rate`
    /// (default room controls), three seconds.
    fn factory_stereo_impulse(rate: f32) -> (Vec<f64>, Vec<f64>) {
        let mut reverb = FactoryReverb::new();
        reverb.set_sample_rate(rate);
        reverb.set_parameters(0.5, 0.3, 0.5);
        (0..(rate * 3.0) as usize)
            .map(|i| {
                let (l, r) = reverb.process(if i == 0 { 1.0 } else { 0.0 });
                (f64::from(l), f64::from(r))
            })
            .unzip()
    }

    /// The time, in seconds, for `x`'s energy (Schroeder backward
    /// integration) to fall 30 dB.
    fn t30_seconds(x: &[f64], rate: f32) -> f64 {
        let mut energy: Vec<f64> = x.iter().map(|v| v * v).collect();
        for i in (0..energy.len() - 1).rev() {
            energy[i] += energy[i + 1];
        }
        let fallen = energy.iter().position(|&e| e < energy[0] * 1e-3);
        fallen.unwrap_or(energy.len()) as f64 / f64::from(rate)
    }

    fn rms64(x: &[f64]) -> f64 {
        (x.iter().map(|v| v * v).sum::<f64>() / x.len() as f64).sqrt()
    }

    /// Spec "Level and decay are kept": the left channel is the old mono
    /// room bit for bit (`static_settings_are_bit_identical`), so the
    /// stereo room is held to it: wet RMS (mean of both channels) within
    /// 1 dB, each channel's 30 dB decay within 5 %.
    #[test]
    fn the_stereo_factory_room_keeps_level_and_decay() {
        let (left, right) = factory_stereo_impulse(48_000.0);
        let mono_rms = rms64(&left);
        let stereo_rms = (rms64(&left) + rms64(&right)) / 2.0;
        let db = 20.0 * (stereo_rms / mono_rms).log10();
        assert!(db.abs() <= 1.0, "wet level moved {db:.2} dB");
        let mono_t30 = t30_seconds(&left, 48_000.0);
        let right_t30 = t30_seconds(&right, 48_000.0);
        assert!(
            (right_t30 / mono_t30 - 1.0).abs() <= 0.05,
            "T30 {right_t30:.3} s right, {mono_t30:.3} s mono"
        );
    }

    /// Spec "Decay still doesn't depend on the sample rate".
    #[test]
    fn the_stereo_factory_decay_holds_at_every_rate() {
        let (l48, r48) = factory_stereo_impulse(48_000.0);
        let (l48, r48) = (t30_seconds(&l48, 48_000.0), t30_seconds(&r48, 48_000.0));
        for rate in [44_100.0, 96_000.0, 192_000.0] {
            let (l, r) = factory_stereo_impulse(rate);
            let (l, r) = (t30_seconds(&l, rate), t30_seconds(&r, rate));
            assert!(
                (l / l48 - 1.0).abs() <= 0.05,
                "{rate} Hz left T30 {l:.3} vs {l48:.3}"
            );
            assert!(
                (r / r48 - 1.0).abs() <= 0.05,
                "{rate} Hz right T30 {r:.3} vs {r48:.3}"
            );
        }
    }

    #[test]
    fn factory_combs_stay_distinct_at_every_size() {
        for size in [0.0, 0.25, 0.5, 0.75, 1.0] {
            let mut reverb = FactoryReverb::new();
            reverb.set_sample_rate(48_000.0);
            reverb.set_parameters(size, 0.3, 0.5);
            // Within each channel, and across the two (a right comb on a
            // left comb's length would ring the same mode in both).
            let left = reverb.channels[0].comb_delays;
            let right = reverb.channels[1].comb_delays;
            println!("COMBS size {size}: {left:?} / {right:?}");
            let all: Vec<usize> = left.iter().chain(&right).copied().collect();
            for i in 0..all.len() {
                for j in i + 1..all.len() {
                    assert_ne!(all[i], all[j], "size {size}: combs {left:?} / {right:?}");
                }
            }
        }
    }

    #[test]
    fn echo_processes_without_nan() {
        let mut echo = FactoryEcho::new();
        echo.set_sample_rate(48000.0);
        echo.set_parameters(0.5, 0.5, 0.5);

        for i in 0..200 {
            let input = if i == 0 { 1.0 } else { 0.0 };
            let (left, right) = echo.process_stereo(input, input);
            assert!(left.is_finite());
            assert!(right.is_finite());
        }
    }

    // --- Echo modulation and HF Damping (`m07-m08-interpolate-echo-and-tidy-spread`) ---

    /// The echo's wet (left) output for `input`, `frames` long.
    fn echo_run(
        sample_rate: f32,
        delay_time: f32,
        movement: f32,
        damping: f32,
        frames: usize,
        input: impl Fn(usize) -> f32,
    ) -> Vec<f32> {
        let mut echo = FactoryEcho::new();
        echo.set_sample_rate(sample_rate);
        echo.set_parameters(delay_time, movement, damping);
        (0..frames)
            .map(|i| echo.process_stereo(input(i), 0.0).0)
            .collect()
    }

    fn max_step(x: &[f32]) -> f32 {
        x.windows(2).fold(0.0f32, |m, w| m.max((w[1] - w[0]).abs()))
    }

    fn rms(x: &[f32]) -> f32 {
        (x.iter().map(|&v| (v as f64) * (v as f64)).sum::<f64>() / x.len().max(1) as f64).sqrt()
            as f32
    }

    /// Echo delay in samples for Delay Time `delay_time`, unmodulated.
    fn echo_delay(sample_rate: f32, delay_time: f32) -> usize {
        ((0.02 + delay_time * 0.78) * sample_rate).round() as usize
    }

    /// Spec "Sine through a moving delay": no repeated or skipped samples.
    #[test]
    fn echo_modulation_glides() {
        let sr = 48_000.0;
        let sine = |i: usize| 0.5 * (std::f32::consts::TAU * 1_000.0 * i as f32 / sr).sin();
        // Two modulation periods at Machinery Movement 1 (2.05 Hz).
        let frames = (2.0 / 2.05 * sr) as usize + echo_delay(sr, 0.25);
        let wet = echo_run(sr, 0.25, 1.0, 0.0, frames, sine);
        let reference: Vec<f32> = (0..frames).map(sine).collect();
        let (wet_step, sine_step) = (max_step(&wet), max_step(&reference));
        println!("GLIDE wet step {wet_step:.4}, sine step {sine_step:.4}");
        assert!(
            wet_step <= 1.2 * sine_step,
            "wet step {wet_step:.4} vs sine step {sine_step:.4}"
        );
    }

    /// Spec "No modulation stays exact".
    #[test]
    fn unmodulated_echo_is_a_single_sample() {
        for damping in [0.0, 0.5] {
            let sr = 48_000.0;
            let d = echo_delay(sr, 0.25);
            let wet = echo_run(sr, 0.25, 0.0, damping, d + 20, |i| {
                if i == 0 {
                    1.0
                } else {
                    0.0
                }
            });
            assert_eq!(first_arrival(&wet), d, "damping {damping}");
            if damping == 0.0 {
                assert!(wet[d + 1..].iter().all(|&y| y == 0.0), "smeared repeat");
            }
        }
    }

    /// Level (RMS) of the first repeat of a steady sine at `freq`.
    fn first_repeat_level(sample_rate: f32, freq: f32, damping: f32) -> f32 {
        let d = echo_delay(sample_rate, 0.25);
        let wet = echo_run(sample_rate, 0.25, 0.0, damping, 2 * d, |i| {
            (std::f32::consts::TAU * freq * i as f32 / sample_rate).sin()
        });
        // The first repeat only, after the filter has settled.
        rms(&wet[d + d / 4..2 * d])
    }

    fn db(ratio: f32) -> f32 {
        20.0 * ratio.log10()
    }

    /// High share (first-difference energy over energy) of a spring's
    /// impulse response over 1 s after its first pass, at `stiffness`.
    fn spring_brightness(stiffness: f32) -> f32 {
        let mut spring = SpringReverb::new();
        spring.set_sample_rate(48_000.0);
        spring.set_parameters(0.5, stiffness, 0.5);
        let (mut energy, mut diff, mut last) = (0.0f32, 0.0f32, 0.0f32);
        for i in 0..48_000 {
            let y = spring.process(if i == 0 { 1.0 } else { 0.0 });
            // After the first pass, which no filter has touched yet.
            if i > 4_000 {
                energy += y * y;
                diff += (y - last) * (y - last);
            }
            last = y;
        }
        diff / energy
    }

    /// `fix-inert-controls`: Wire Stiffness sets how bright the spring is.
    #[test]
    fn wire_stiffness_brightens_the_spring() {
        let (slack, stiff) = (spring_brightness(0.0), spring_brightness(1.0));
        assert!(
            db(stiff / slack) >= 12.0,
            "spring brightness: stiffness 0 {slack:.4}, 1 {stiff:.4}"
        );
    }

    /// Spec "Highs fade, lows stay".
    #[test]
    fn hf_damping_darkens_without_changing_the_lows() {
        let sr = 48_000.0;
        let low: Vec<f32> = [0.0, 0.5, 1.0]
            .iter()
            .map(|&d| first_repeat_level(sr, 200.0, d))
            .collect();
        let high: Vec<f32> = [0.0, 0.5, 1.0]
            .iter()
            .map(|&d| first_repeat_level(sr, 8_000.0, d))
            .collect();
        println!("HFD low {low:?} high {high:?}");
        assert!(
            db(high[0] / low[0]).abs() <= 0.5,
            "damping 0 tilts: {low:?} {high:?}"
        );
        assert!(db(high[2] / low[2]) <= -12.0, "damping 1: {low:?} {high:?}");
        for l in &low[1..] {
            assert!(db(l / low[0]).abs() <= 0.5, "200 Hz level moves: {low:?}");
        }
    }

    /// Spec "Each repeat is darker".
    #[test]
    fn each_repeat_is_darker() {
        let sr = 48_000.0;
        let d = echo_delay(sr, 0.25);
        let burst = |freq: f32| {
            move |i: usize| {
                if i < d / 2 {
                    (std::f32::consts::TAU * freq * i as f32 / sr).sin()
                } else {
                    0.0
                }
            }
        };
        let high = echo_run(sr, 0.25, 0.0, 1.0, 4 * d, burst(8_000.0));
        let low = echo_run(sr, 0.25, 0.0, 1.0, 4 * d, burst(200.0));
        let ratios: Vec<f32> = (1..=3)
            .map(|k| rms(&high[k * d..k * d + d / 2]) / rms(&low[k * d..k * d + d / 2]))
            .collect();
        println!("REPEATS 8 kHz / 200 Hz: {ratios:?}");
        assert!(
            ratios[1] < ratios[0] && ratios[2] < ratios[1],
            "8 kHz / 200 Hz per repeat: {ratios:?}"
        );
    }

    /// Spec "Same tone at every rate".
    #[test]
    fn hf_damping_tone_does_not_depend_on_the_sample_rate() {
        let reference = first_repeat_level(48_000.0, 8_000.0, 1.0);
        for sr in [44_100.0, 96_000.0] {
            let level = first_repeat_level(sr, 8_000.0, 1.0);
            println!("RATE {sr}: {:+.2} dB from 48 kHz", db(level / reference));
            assert!(
                db(level / reference).abs() <= 1.0,
                "{sr} Hz: {:.2} dB from 48 kHz",
                db(level / reference)
            );
        }
    }

    /// Changing Machinery Movement (from 0, or by automation) doesn't
    /// tick: the modulation depth is smoothed, so the delay can't jump to
    /// wherever the free-running LFO is. Before the smoother, switching from
    /// 0 to 0.01 at Delay Time 1 stepped the delay by tens of samples.
    #[test]
    fn changing_machinery_movement_does_not_tick() {
        for (sr, delay_time, from, to) in [
            (48_000.0f32, 1.0f32, 0.0f32, 0.01f32),
            (48_000.0, 0.25, 0.0, 1.0),
            (44_100.0, 0.37, 0.2, 0.8),
        ] {
            let sine = |i: usize| 0.5 * (std::f32::consts::TAU * 1_000.0 * i as f32 / sr).sin();
            let mut echo = FactoryEcho::new();
            echo.set_sample_rate(sr);
            echo.set_parameters(delay_time, from, 0.0);
            let switch = 3 * echo_delay(sr, delay_time);
            let window = (0.1 * sr) as usize;
            let wet: Vec<f32> = (0..switch + window)
                .map(|i| {
                    if i == switch {
                        echo.set_parameters(delay_time, to, 0.0);
                    }
                    echo.process_stereo(sine(i), 0.0).0
                })
                .collect();
            let before = max_step(&wet[switch - window..switch]);
            let after = max_step(&wet[switch..]);
            // More movement means more Doppler shift and larger steps, so
            // the reference also includes a steady echo at the new setting,
            // over one full LFO period.
            let period = (sr / (0.05 + to * 2.0)) as usize;
            let steady = echo_run(sr, delay_time, to, 0.0, switch + period, sine);
            let steady_to = max_step(&steady[switch..]);
            let reference = before.max(steady_to);
            println!(
                "MOVEMENT {sr} Hz, {from} -> {to}: step {before:.4} before, \
                 {steady_to:.4} steady at {to}, {after:.4} after the change"
            );
            assert!(
                after <= 1.2 * reference,
                "{sr} Hz, Delay Time {delay_time}, movement {from} -> {to}: \
                 step {after:.4} after vs {reference:.4} reference"
            );
        }
    }

    // ---- `glide-delay-length-controls`: delay-length controls glide ----

    /// The jump tests' input. Not 200 Hz as the spec first said: both echo
    /// jumps (0.39 s, and 0.25 s for 1/8 → 1/4 at 120 BPM) are whole numbers
    /// of 200 Hz cycles, so a jumping read head lands on the same phase and
    /// shows no step. At 203 Hz they are 78.4 and 50.75 cycles.
    fn sine203(i: usize) -> f32 {
        0.5 * (std::f32::consts::TAU * 203.0 * i as f32 / 48_000.0).sin()
    }

    /// Largest sample-to-sample step in `xs`.
    fn largest_step(xs: &[f32]) -> f32 {
        xs.windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0.0, f32::max)
    }

    /// The largest wet steps around a control change: in the last 0.5 s of
    /// the steady signal before it, in the second after it, and in the
    /// steady signal 3–4 s after it.
    struct Steps {
        before: f32,
        transient: f32,
        settled: f32,
    }

    /// Runs the test sine through `process` for 1.5 s, changes a control
    /// with `change`, runs 4 s more, and measures the steps.
    fn steps_around_a_change<P>(
        processor: &mut P,
        mut process: impl FnMut(&mut P, f32) -> f32,
        change: impl FnOnce(&mut P),
    ) -> Steps {
        let before: Vec<f32> = (0..72_000)
            .map(|i| process(processor, sine203(i)))
            .collect();
        change(processor);
        let after: Vec<f32> = (72_000..264_000)
            .map(|i| process(processor, sine203(i)))
            .collect();
        let mut joined = vec![before[before.len() - 1]];
        joined.extend_from_slice(&after[..48_000]);
        Steps {
            before: largest_step(&before[48_000..]),
            transient: largest_step(&joined),
            settled: largest_step(&after[144_000..]),
        }
    }

    /// The echo's bound: no step in the second after the change exceeds
    /// 2.5 times the steady signal's before it (its gain doesn't change).
    fn assert_glides(name: &str, steps: Steps) {
        assert!(
            steps.transient <= 2.5 * steps.before,
            "{name}: largest wet step {:.4} after the change, {:.4} before ({:.1}×)",
            steps.transient,
            steps.before,
            steps.transient / steps.before
        );
    }

    /// The reverbs' bound: against the larger steady state, before or after.
    /// Factory Size and Tank Size are also the wet gain (and the Spring a
    /// comb whose gain at a frequency depends on its length), so the settled
    /// signal's steps legitimately differ from the old one's; the bound
    /// measures the click, not the level change the knob asks for
    /// (maintainer, 2026-12-02).
    fn assert_glides_to_a_new_level(name: &str, steps: Steps) {
        let reference = steps.before.max(steps.settled);
        assert!(
            steps.transient <= 2.5 * reference,
            "{name}: largest wet step {:.4} after the change, steady {:.4} before and {:.4} after ({:.1}×)",
            steps.transient,
            steps.before,
            steps.settled,
            steps.transient / reference
        );
    }

    fn echo_48k(delay_time: f32, damping: f32) -> FactoryEcho {
        let mut echo = FactoryEcho::new();
        echo.set_sample_rate(48_000.0);
        echo.set_parameters(delay_time, 0.0, damping);
        echo
    }

    /// Spec "Echo Delay Time jump".
    #[test]
    fn echo_delay_time_jump_glides() {
        let mut echo = echo_48k(0.25, 0.0);
        assert_glides(
            "Delay Time 0.25 → 0.75",
            steps_around_a_change(
                &mut echo,
                |e, x| e.process_stereo(x, x).0,
                |e| e.set_parameters(0.75, 0.0, 0.0),
            ),
        );
    }

    /// Spec "Synced division change": 1/8 → 1/4 at 120 BPM, through the
    /// plugin's own sync mapping.
    #[test]
    fn synced_division_change_glides() {
        let rate_for = |division: usize| {
            crate::params::SYNC_OFF_BELOW
                + (division as f32 + 0.5) / crate::params::SYNC_DIVISIONS.len() as f32
                    * (1.0 - crate::params::SYNC_OFF_BELOW)
        };
        let delay_for =
            |division: usize| crate::sync_rate_to_delay_time(rate_for(division), Some(120.0), 0.5);
        let (eighth, quarter) = (delay_for(1), delay_for(2));
        assert!(quarter > eighth, "1/8 {eighth}, 1/4 {quarter}");
        let mut echo = echo_48k(eighth, 0.0);
        assert_glides(
            "sync 1/8 → 1/4",
            steps_around_a_change(
                &mut echo,
                |e, x| e.process_stereo(x, x).0,
                |e| e.set_parameters(quarter, 0.0, 0.0),
            ),
        );
    }

    /// Spec "Factory Size jump".
    #[test]
    fn factory_size_jump_glides() {
        let mut reverb = FactoryReverb::new();
        reverb.set_sample_rate(48_000.0);
        reverb.set_parameters(0.2, 0.3, 0.5);
        assert_glides_to_a_new_level(
            "Factory Size 0.2 → 0.8",
            steps_around_a_change(
                &mut reverb,
                |r, x| r.process(x).0,
                |r| r.set_parameters(0.8, 0.3, 0.5),
            ),
        );
    }

    /// Spec "Spring Tank Size jump".
    #[test]
    fn spring_tank_size_jump_glides() {
        let mut spring = SpringReverb::new();
        spring.set_sample_rate(48_000.0);
        spring.set_parameters(0.5, 0.5, 0.2);
        assert_glides_to_a_new_level(
            "Tank Size 0.2 → 0.8",
            steps_around_a_change(
                &mut spring,
                |s, x| s.process(x),
                |s| s.set_parameters(0.5, 0.5, 0.8),
            ),
        );
    }

    /// Spec "Read speed is capped": Delay Time 0 → 1 in one step moves the
    /// delay by at most one sample per sample, and it settles within 2 s.
    #[test]
    fn echo_read_speed_is_capped() {
        let mut echo = echo_48k(0.0, 0.0);
        for _ in 0..4_800 {
            echo.process_stereo(0.0, 0.0);
        }
        echo.set_parameters(1.0, 0.0, 0.0);
        let mut previous = echo.delay_current;
        let mut settled_at = None;
        for i in 0..96_000 {
            echo.process_stereo(0.0, 0.0);
            let step = (echo.delay_current - previous).abs();
            assert!(
                step <= 1.0 + 1e-9,
                "sample {i}: the delay moved {step} samples"
            );
            previous = echo.delay_current;
            if settled_at.is_none() && echo.delay_current == f64::from((0.02 + 0.78) * 48_000.0f32)
            {
                settled_at = Some(i);
            }
        }
        let settled_at = settled_at.expect("settled within 2 s");
        assert!(
            settled_at > 37_000,
            "a 37 440-sample sweep took {settled_at} samples"
        );
    }

    /// Spec "Echo settles exactly": after a change and 2 s, the first
    /// repeat of an impulse is one sample, at the new setting's delay.
    #[test]
    fn echo_settles_to_the_exact_delay() {
        let mut echo = echo_48k(0.25, 0.0);
        for _ in 0..4_800 {
            echo.process_stereo(0.0, 0.0);
        }
        echo.set_parameters(0.75, 0.0, 0.0);
        for _ in 0..96_000 {
            echo.process_stereo(0.0, 0.0);
        }
        let out: Vec<f32> = (0..40_000)
            .map(|i| echo.process_stereo(if i == 0 { 1.0 } else { 0.0 }, 0.0).0)
            .collect();
        let expected = ((0.02 + 0.78 * 0.75) * 48_000.0f32).round() as usize;
        let first = out.iter().position(|y| y.abs() > 1e-9).expect("a repeat");
        assert_eq!(
            first, expected,
            "first repeat at {first}, expected {expected}"
        );
        assert_eq!(
            out[first + 1],
            0.0,
            "the repeat is spread over more than one sample"
        );
    }

    /// Spec "No glide from the defaults on load".
    #[test]
    fn the_first_delay_time_applies_at_once() {
        let mut echo = FactoryEcho::new();
        echo.set_sample_rate(48_000.0);
        echo.set_parameters(0.9, 0.0, 0.0);
        let out: Vec<f32> = (0..48_000)
            .map(|i| echo.process_stereo(if i == 0 { 1.0 } else { 0.0 }, 0.0).0)
            .collect();
        let expected = ((0.02 + 0.78 * 0.9) * 48_000.0f32).round() as usize;
        assert_eq!(out.iter().position(|y| y.abs() > 1e-9), Some(expected));
    }

    /// FNV-1a over the bits of `samples`.
    fn hash(samples: &[f32]) -> u64 {
        samples.iter().fold(0xcbf2_9ce4_8422_2325, |h, x| {
            x.to_bits()
                .to_le_bytes()
                .iter()
                .fold(h, |h, &b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3))
        })
    }

    /// An impulse, then a burst of LCG noise, then silence: 1.5 s at 48 kHz.
    fn probe(i: usize) -> f32 {
        if i == 0 {
            return 1.0;
        }
        if (4_800..9_600).contains(&i) {
            let x = (i as u32)
                .wrapping_mul(1_664_525)
                .wrapping_add(1_013_904_223);
            return (x >> 8) as f32 / (1u32 << 24) as f32 - 0.5;
        }
        0.0
    }

    /// Hashes of each Space processor on `probe` with static controls, at
    /// 48 kHz. Only configurations whose arithmetic needs no libm call
    /// (`exp`, `powf`, `sin`), so the hashes are the same on every platform
    /// CI runs; the default echo damping (a `powf`) is checked once against
    /// a clean tree instead.
    fn static_hashes() -> Vec<(String, u64)> {
        let mut out = Vec::new();
        for size in [0.1, 0.5, 0.9] {
            let mut reverb = FactoryReverb::new();
            reverb.set_sample_rate(48_000.0);
            reverb.set_parameters(size, 0.3, 0.5);
            let samples: Vec<f32> = (0..72_000).map(|i| reverb.process(probe(i)).0).collect();
            out.push((format!("factory {size}"), hash(&samples)));
            let mut spring = SpringReverb::new();
            spring.set_sample_rate(48_000.0);
            spring.set_parameters(0.5, 0.5, size);
            let samples: Vec<f32> = (0..72_000).map(|i| spring.process(probe(i))).collect();
            out.push((format!("spring {size}"), hash(&samples)));
            let mut echo = echo_48k(size, 0.0);
            let samples: Vec<f32> = (0..72_000)
                .map(|i| echo.process_stereo(probe(i), -probe(i)).0)
                .collect();
            out.push((format!("echo {size}"), hash(&samples)));
        }
        out
    }

    /// Spec "Static settings are unchanged": the hashes the code before the
    /// glides produced (`glide-delay-length-controls`).
    const STATIC_HASHES: [(&str, u64); 9] = [
        ("factory 0.1", 0x3b6eb95313c8cf6d),
        ("spring 0.1", 0x9bcce84910b358cd),
        ("echo 0.1", 0x8609ef0d6ebd16a0),
        ("factory 0.5", 0x4ffd7effa7166ecf),
        ("spring 0.5", 0x580b4e50cee5826b),
        ("echo 0.5", 0x41666ced77364dcc),
        ("factory 0.9", 0x427b6d84ca6df525),
        ("spring 0.9", 0x6e9af4d9b43664fc),
        ("echo 0.9", 0xc2a5f4afd537f472),
    ];

    #[test]
    fn static_settings_are_bit_identical() {
        let got = static_hashes();
        for (name, hash) in &got {
            println!("STATIC (\"{name}\", {hash:#018x}),");
        }
        for ((name, hash), (expected_name, expected)) in got.iter().zip(STATIC_HASHES) {
            assert_eq!(name, expected_name);
            assert_eq!(
                *hash, expected,
                "{name}: hash {hash:#018x}, expected {expected:#018x}"
            );
        }
    }

    /// Plucks every 250 ms (a decaying 600 Hz tone), the audition input.
    fn plucks(i: usize) -> f32 {
        let t = (i % 12_000) as f32 / 48_000.0;
        0.5 * (-t * 30.0).exp() * (std::f32::consts::TAU * 600.0 * t).sin()
    }

    /// The echo with damping 0 and no movement, as a two-head crossfade
    /// instead of a glide: on a Delay Time change the old read head fades
    /// out and the new one in over `fade` samples. The same loop as
    /// `FactoryEcho` there (`wet = 0.7·line[w − d]`, `line[w] = x + 0.45·wet`),
    /// for the audition only.
    fn crossfade_echo(input: &[f32], delay_at: impl Fn(usize) -> f32, fade: usize) -> Vec<f32> {
        let mut line = vec![0.0f32; ECHO_CAPACITY];
        let (mut write, mut from, mut to, mut remaining) = (0usize, 0usize, 0usize, 0usize);
        let mut out = Vec::with_capacity(input.len());
        for (i, &x) in input.iter().enumerate() {
            let target = ((0.02 + delay_at(i) * 0.78) * 48_000.0).round() as usize;
            if i == 0 {
                (from, to) = (target, target);
            } else if target != to {
                // A change mid-fade restarts it from the newest head.
                from = to;
                to = target;
                remaining = fade;
            }
            let read = |d: usize| line[(write + ECHO_CAPACITY - d) % ECHO_CAPACITY];
            let raw = if remaining > 0 {
                let g = remaining as f32 / fade as f32;
                remaining -= 1;
                read(from) * g + read(to) * (1.0 - g)
            } else {
                read(to)
            };
            let wet = raw * ECHO_WET_GAIN;
            line[write] = x + wet * 0.45;
            write = (write + 1) % ECHO_CAPACITY;
            out.push(wet);
        }
        out
    }

    fn write_wav(path: &std::path::Path, samples: &[f32]) {
        let data: Vec<u8> = samples
            .iter()
            .flat_map(|&x| ((x.clamp(-1.0, 1.0) * 32_767.0) as i16).to_le_bytes())
            .collect();
        let mut wav = Vec::new();
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        for v in [1u16, 1] {
            wav.extend_from_slice(&v.to_le_bytes());
        }
        wav.extend_from_slice(&48_000u32.to_le_bytes());
        wav.extend_from_slice(&96_000u32.to_le_bytes());
        for v in [2u16, 16] {
            wav.extend_from_slice(&v.to_le_bytes());
        }
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&(data.len() as u32).to_le_bytes());
        wav.extend_from_slice(&data);
        std::fs::write(path, wav).unwrap();
    }

    /// The glide-vs-crossfade audition (`glide-delay-length-controls` task
    /// 1.3): dry plucks plus the echo's wet, for a 1 s Delay Time sweep
    /// (0.2 → 0.8, set per 512-sample block like host automation) and a
    /// 1/8 → 1/4 switch at 120 BPM, each with the glide and with a 30 ms
    /// crossfade. Writes WAVs to `$CORROSION_AUDITION_DIR` (or the temp
    /// folder) and prints their paths and largest steps.
    #[test]
    #[ignore = "writes audition WAVs; run with --ignored --nocapture"]
    fn render_echo_glide_auditions() {
        let dir = std::env::var_os("CORROSION_AUDITION_DIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let n = 4 * 48_000;
        let input: Vec<f32> = (0..n).map(plucks).collect();
        let sweep = |i: usize| {
            let block = (i / 512 * 512) as f32 / 48_000.0;
            0.2 + 0.6 * ((block - 1.0).clamp(0.0, 1.0))
        };
        let rate_for = |division: usize| {
            crate::params::SYNC_OFF_BELOW
                + (division as f32 + 0.5) / crate::params::SYNC_DIVISIONS.len() as f32
                    * (1.0 - crate::params::SYNC_OFF_BELOW)
        };
        let (eighth, quarter) = (
            crate::sync_rate_to_delay_time(rate_for(1), Some(120.0), 0.5),
            crate::sync_rate_to_delay_time(rate_for(2), Some(120.0), 0.5),
        );
        let switch = move |i: usize| if i < 2 * 48_000 { eighth } else { quarter };
        type DelayAt = Box<dyn Fn(usize) -> f32>;
        let cases: [(&str, DelayAt); 2] = [("sweep", Box::new(sweep)), ("sync", Box::new(switch))];
        for (name, delay_at) in &cases {
            let mut echo = echo_48k(delay_at(0), 0.0);
            let glide: Vec<f32> = (0..n)
                .map(|i| {
                    if i % 512 == 0 {
                        echo.set_parameters(delay_at(i), 0.0, 0.0);
                    }
                    echo.process_stereo(input[i], input[i]).0
                })
                .collect();
            let fade = crossfade_echo(&input, |i| delay_at(i / 512 * 512), 1_440);
            for (kind, wet) in [("glide", &glide), ("crossfade", &fade)] {
                let mix: Vec<f32> = input.iter().zip(wet.iter()).map(|(d, w)| d + w).collect();
                let path = dir.join(format!("echo-{name}-{kind}.wav"));
                write_wav(&path, &mix);
                println!(
                    "AUDITION {}: largest wet step {:.4}",
                    path.display(),
                    largest_step(wet)
                );
            }
        }
    }
}
