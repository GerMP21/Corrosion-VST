
use super::*;

const RATE: f32 = 48_000.0;
const HAND_STRIKE: i32 = 2;
const PNEUMATIC_JET: i32 = 13;
/// One model per Hit exciter and per Specialty exciter.
const HIT: [i32; 7] = [2, 3, 4, 5, 6, 7, 8];
const SPECIALTY: [i32; 4] = [13, 14, 15, 16];

/// The six modifiers at their neutral values, with an envelope long
/// enough to measure: Attack 0.05 s, Decay 0.3 s, Sustain 0.7, Release
/// 0.5 s.
fn neutral() -> VoiceControls {
    VoiceControls {
        env_attack: 0.05,
        env_decay: 0.3,
        env_sustain: 0.7,
        env_release: 0.5,
        env_amount: 1.0,
        velocity_to_peak: 1.0,
        global_time_scale: 1.0,
        velocity_to_level: 0.0,
        velocity_to_time: 0.0,
        curve_tension: 0.0,
        ..VoiceControls::default()
    }
}

fn triggered(exciter: i32, velocity: f32, controls: VoiceControls) -> Voice {
    let mut voice = Voice::new();
    voice.set_rate(RATE);
    voice.active = true;
    voice.configure_envelope(exciter, velocity, controls);
    voice
}

/// The envelope's samples over `seconds`, released after `hold_s`.
fn run(mut voice: Voice, hold_s: f32, seconds: f32) -> Vec<f32> {
    let off = (hold_s * RATE).round() as usize;
    (0..(seconds * RATE) as usize)
        .map(|i| {
            if i == off {
                voice.note_off();
            }
            voice.process_force_envelope()
        })
        .collect()
}

fn peak(samples: &[f32]) -> f32 {
    samples.iter().copied().fold(0.0, f32::max)
}

#[test]
fn vel_to_peak_sets_the_hit_peak() {
    for (vtp, expected) in [(0.0, 0.5), (1.0, 1.0)] {
        let controls = VoiceControls {
            velocity_to_peak: vtp,
            ..neutral()
        };
        let top = peak(&run(triggered(HAND_STRIKE, 0.8, controls), 1.0, 1.0));
        assert!(
            (top - expected).abs() < 1e-3,
            "Vel To Peak {vtp}: peak {top}, expected {expected}"
        );
    }
}

/// On the ADSR, Vel To Peak sets how far Attack overshoots Sustain:
/// the peak is `1 − (1 − S)·(1 − v)`, Sustain at 0 and 1.0 at 1, so the
/// default (0.5) keeps a Decay to fall (maintainer, 2026-12-06).
#[test]
fn vel_to_peak_sets_the_adsr_overshoot() {
    for (vtp, expected) in [(0.0, 0.7), (0.5, 0.85), (1.0, 1.0)] {
        let controls = VoiceControls {
            velocity_to_peak: vtp,
            ..neutral()
        };
        let top = peak(&run(triggered(PNEUMATIC_JET, 0.8, controls), 1.0, 1.0));
        assert!(
            (top - expected).abs() < 1e-3,
            "Vel To Peak {vtp}: peak {top}, expected {expected}"
        );
    }
}

/// Below 0, Curve bends a hit's fall but not its attack, whose force
/// sets the strike; above 0 it bends both (maintainer, 2026-12-06).
#[test]
fn curve_bends_the_attack_only_above_zero() {
    let render = |curve: f32| {
        let controls = VoiceControls {
            curve_tension: curve,
            ..neutral()
        };
        run(triggered(HAND_STRIKE, 0.8, controls), 1.0, 1.0)
    };
    let (straight, bent) = (render(0.0), render(-1.0));
    let attack_end = (0.05 * RATE) as usize - 1;
    assert_eq!(straight[..attack_end], bent[..attack_end], "attack");
    let fast = render(1.0);
    let mid_attack = (0.025 * RATE) as usize;
    assert!(
        fast[mid_attack] > straight[mid_attack] + 0.05,
        "attack at 25 ms: {} at Curve 1, {} straight",
        fast[mid_attack],
        straight[mid_attack]
    );
    let mid_fall = (0.3 * RATE) as usize;
    assert!(
        bent[mid_fall] > straight[mid_fall] + 0.05,
        "fall at 0.3 s: {} bent, {} straight",
        bent[mid_fall],
        straight[mid_fall]
    );
}

/// Samples until the ADSR first sits in Sustain.
fn samples_to_sustain(controls: VoiceControls) -> usize {
    let mut voice = triggered(PNEUMATIC_JET, 0.8, controls);
    (1..(5.0 * RATE) as usize)
        .find(|_| {
            let _ = voice.process_force_envelope();
            voice.adsr_phase == AdsrPhase::Sustain
        })
        .expect("reaches Sustain")
}

#[test]
fn global_time_halves_the_adsr_stages() {
    let normal = samples_to_sustain(neutral());
    let fast = samples_to_sustain(VoiceControls {
        global_time_scale: 2.0,
        ..neutral()
    });
    let ratio = fast as f32 / normal as f32;
    assert!(
        (ratio - 0.5).abs() < 0.01,
        "Attack + Decay: {normal} samples at Global Time 1, {fast} at 2 (ratio {ratio})"
    );
}

#[test]
fn env_amount_zero_holds_a_hit_until_note_off() {
    let controls = VoiceControls {
        env_amount: 0.0,
        ..neutral()
    };
    let samples = run(triggered(HAND_STRIKE, 0.8, controls), 2.0, 3.0);
    let held = samples[(1.5 * RATE) as usize];
    assert!((held - 1.0).abs() < 1e-6, "held at 1.5 s: {held}");
    let silent_after = (0.5 + 0.01) * RATE;
    let end = samples[(2.0 * RATE) as usize..]
        .iter()
        .position(|&s| s <= 0.0)
        .expect("falls to silence");
    assert!(
        (end as f32) <= silent_after,
        "silent {end} samples after note-off, Release 0.5 s"
    );
}

/// The one-shot AD as it was before this change.
struct OldAd {
    phase: OneShotEnvelopePhase,
    level: f32,
    first: bool,
}

impl OldAd {
    fn new() -> Self {
        Self {
            phase: OneShotEnvelopePhase::Attack,
            level: 0.0,
            first: true,
        }
    }

    fn note_off(&mut self) {
        if self.phase != OneShotEnvelopePhase::Idle {
            self.phase = OneShotEnvelopePhase::Release;
        }
    }

    fn step(&mut self, attack: f32, release: f32) -> f32 {
        let dt = 1.0 / RATE.max(1.0);
        match self.phase {
            OneShotEnvelopePhase::Idle => 0.0,
            OneShotEnvelopePhase::Attack => {
                let step = if std::mem::take(&mut self.first) {
                    0.5
                } else {
                    1.0
                };
                self.level = (self.level + step * dt / attack).min(1.0);
                if self.level >= 1.0 {
                    self.phase = OneShotEnvelopePhase::Release;
                }
                self.level
            }
            _ => {
                self.level = (self.level - dt / release).max(0.0);
                if self.level <= 0.0 {
                    self.phase = OneShotEnvelopePhase::Idle;
                }
                self.level
            }
        }
    }
}

/// The specialty ADSR as it was before this change.
struct OldAdsr {
    phase: AdsrPhase,
    level: f32,
    from: f32,
}

impl OldAdsr {
    fn new() -> Self {
        Self {
            phase: AdsrPhase::Attack,
            level: 0.0,
            from: 0.0,
        }
    }

    fn note_off(&mut self) {
        if self.phase != AdsrPhase::Idle && self.phase != AdsrPhase::Release {
            self.phase = AdsrPhase::Release;
            self.from = self.level;
        }
    }

    fn step(&mut self, c: &VoiceControls) -> f32 {
        let (attack, decay, sustain, release) = (
            c.env_attack.max(0.001),
            c.env_decay.max(0.001),
            c.env_sustain.clamp(0.0, 1.0),
            c.env_release.max(0.001),
        );
        let dt = 1.0 / RATE.max(1.0);
        match self.phase {
            AdsrPhase::Idle => 0.0,
            AdsrPhase::Attack => {
                self.level = (self.level + dt / attack).min(1.0);
                if self.level >= 1.0 {
                    self.phase = AdsrPhase::Decay;
                }
                self.level
            }
            AdsrPhase::Decay => {
                let decay_rate = (1.0 - sustain) / decay.max(dt);
                self.level = (self.level - decay_rate * dt).max(sustain);
                if self.level <= sustain {
                    self.phase = AdsrPhase::Sustain;
                }
                self.level
            }
            AdsrPhase::Sustain => sustain,
            AdsrPhase::Release => {
                let release_rate = self.from / release.max(dt);
                self.level = (self.level - release_rate * dt).max(0.0);
                if self.level <= 0.0 {
                    self.phase = AdsrPhase::Idle;
                }
                self.level
            }
        }
    }
}

/// Note-off times that land in each stage: Attack, Decay (Fall for the
/// AD), Sustain (after the AD ended), and never.
const HOLDS: [f32; 4] = [0.02, 0.2, 1.0, 10.0];

#[test]
fn neutral_modifiers_leave_the_ad_bit_identical() {
    for exciter in HIT {
        for velocity in [0.1, 0.8, 1.0] {
            for hold in HOLDS {
                let c = neutral();
                let mut voice = triggered(exciter, velocity, c);
                let mut old = OldAd::new();
                let off = (hold * RATE) as usize;
                for i in 0..(2.0 * RATE) as usize {
                    if i == off {
                        voice.note_off();
                        old.note_off();
                    }
                    let (new, reference) = (
                        voice.process_force_envelope(),
                        old.step(c.env_attack, c.env_release),
                    );
                    assert_eq!(
                        new.to_bits(),
                        reference.to_bits(),
                        "exciter {exciter}, velocity {velocity}, hold {hold}, sample {i}"
                    );
                }
            }
        }
    }
}

#[test]
fn neutral_modifiers_leave_the_adsr_bit_identical() {
    for exciter in SPECIALTY {
        for velocity in [0.1, 0.8, 1.0] {
            for sustain in [0.0, 0.7, 1.0] {
                for hold in HOLDS {
                    let c = VoiceControls {
                        env_sustain: sustain,
                        ..neutral()
                    };
                    let mut voice = triggered(exciter, velocity, c);
                    let mut old = OldAdsr::new();
                    let off = (hold * RATE) as usize;
                    for i in 0..(2.0 * RATE) as usize {
                        if i == off {
                            voice.note_off();
                            old.note_off();
                        }
                        let (new, reference) = (voice.process_force_envelope(), old.step(&c));
                        assert_eq!(
                            new.to_bits(),
                            reference.to_bits(),
                            "exciter {exciter}, velocity {velocity}, sustain {sustain}, \
                                 hold {hold}, sample {i}"
                        );
                    }
                }
            }
        }
    }
}
