
use super::*;

const RATE: f32 = 48_000.0;
/// The specialty exciters: Pneumatic Jet, Electromagnetic Hum, Tension
/// Snap and Particle Rain.
const SPECIALTY: [i32; 4] = [13, 14, 15, 16];

/// The review's envelope: Attack 0.05 s, Decay 0.3 s, Release 0.5 s,
/// with the Gesture Modifiers at their neutral values, where the ADSR is
/// the one this change compared against (`scope-gesture-modifiers`).
fn controls(env_sustain: f32) -> VoiceControls {
    VoiceControls {
        env_attack: 0.05,
        env_decay: 0.3,
        env_sustain,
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

/// A held voice whose specialty ADSR was just triggered at 48 kHz.
fn triggered(exciter: i32, env_sustain: f32) -> Voice {
    let mut voice = Voice::new();
    voice.set_rate(RATE);
    voice.active = true;
    voice.configure_envelope(exciter, 0.8, controls(env_sustain));
    voice
}

/// Runs the envelope for `hold_s`, releases the note, and returns the
/// samples from note-off until the envelope went Idle (`None` if it was
/// still running after 30 s).
fn release_samples(exciter: i32, env_sustain: f32, hold_s: f32) -> Option<usize> {
    let mut voice = triggered(exciter, env_sustain);
    for _ in 0..(hold_s * RATE).round() as usize {
        let _ = voice.process_force_envelope();
    }
    voice.note_off();
    (1..=(30.0 * RATE) as usize).find(|_| {
        let level = voice.process_force_envelope();
        level <= 0.0 && voice.adsr_phase == AdsrPhase::Idle
    })
}

#[test]
fn sustain_zero_released_in_decay_reaches_silence_in_release() {
    let limit = ((0.5 + 0.010) * RATE) as usize;
    for exciter in SPECIALTY {
        let samples = release_samples(exciter, 0.0, 0.1);
        assert!(
            samples.is_some_and(|n| n <= limit),
            "exciter {exciter}: envelope silent after {samples:?} samples, limit {limit}"
        );
    }
}

#[test]
fn release_from_above_a_low_sustain_lasts_the_release_time() {
    let samples = release_samples(13, 0.1, 0.1).map(|n| n as f32 / RATE);
    assert!(
        samples.is_some_and(|s| (0.45..=0.55).contains(&s)),
        "Sustain 0.1, released in Decay: silent after {samples:?} s, Release 0.5 s"
    );
}

/// The ADSR as it was before this change, for the bit-identity check:
/// the release slope comes from the Sustain level.
struct OldAdsr {
    phase: AdsrPhase,
    level: f32,
}

impl OldAdsr {
    fn step(&mut self, voice_active: bool) -> f32 {
        let (attack, decay, sustain, release) = (0.05f32, 0.3f32, 0.7f32, 0.5f32);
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
            AdsrPhase::Sustain => {
                if !voice_active {
                    self.phase = AdsrPhase::Release;
                }
                sustain
            }
            AdsrPhase::Release => {
                let release_rate = sustain / release.max(dt);
                self.level = (self.level - release_rate * dt).max(0.0);
                if self.level <= 0.0 {
                    self.phase = AdsrPhase::Idle;
                }
                self.level
            }
        }
    }
}

/// A note released in Sustain follows the old envelope bit for bit, so
/// its render (which reads nothing else of the ADSR) is unchanged.
#[test]
fn a_note_released_in_sustain_is_bit_identical() {
    for exciter in SPECIALTY {
        let mut voice = triggered(exciter, 0.7);
        let mut old = OldAdsr {
            phase: AdsrPhase::Attack,
            level: 0.0,
        };
        let mut active = true;
        for i in 0..(3.0 * RATE) as usize {
            if i == RATE as usize {
                assert_eq!(voice.adsr_phase, AdsrPhase::Sustain);
                voice.note_off();
                // The old note-off moved Sustain to Release too.
                old.phase = AdsrPhase::Release;
                active = false;
            }
            let (new, reference) = (voice.process_force_envelope(), old.step(active));
            assert_eq!(
                new.to_bits(),
                reference.to_bits(),
                "exciter {exciter}, sample {i}: {new} vs {reference}"
            );
        }
        assert_eq!(voice.adsr_phase, AdsrPhase::Idle);
    }
}

#[test]
fn a_note_released_in_sustain_is_in_release_on_the_next_sample() {
    let mut voice = triggered(13, 0.7);
    for _ in 0..RATE as usize {
        let _ = voice.process_force_envelope();
    }
    assert_eq!(voice.adsr_phase, AdsrPhase::Sustain);
    voice.note_off();
    let level = voice.process_force_envelope();
    assert_eq!(voice.adsr_phase, AdsrPhase::Release);
    assert!(level < 0.7, "level {level} on the sample after note-off");
}

/// Voice-manager output RMS between 19 and 20 s after note-off of a
/// Pipe C4 note held for `hold_s` with Sustain 0, and how many voices
/// are still sounding then.
fn tail_after_20_s(exciter: i32, hold_s: f32) -> (f64, usize) {
    let mut manager = VoiceManager::new();
    manager.note_on_with_controls(
        60,
        100.0,
        ModalProfileId::Pipe,
        1.0,
        0.0,
        0.0,
        exciter,
        controls(0.0),
    );
    let rate = RATE as u32;
    for _ in 0..(hold_s * RATE).round() as usize {
        manager.process_sample(rate);
    }
    manager.note_off(60);
    for _ in 0..(19.0 * RATE) as usize {
        manager.process_sample(rate);
    }
    let energy: f64 = (0..rate)
        .map(|_| f64::from(manager.process_sample(rate)).powi(2))
        .sum();
    (
        (energy / f64::from(rate)).sqrt(),
        manager.sounding_notes().count(),
    )
}

#[test]
fn sustain_zero_notes_end_after_release() {
    let mut stuck = Vec::new();
    for exciter in [13, 14, 16] {
        for hold_s in [0.1, 1.0] {
            let (rms, sounding) = tail_after_20_s(exciter, hold_s);
            if rms != 0.0 || sounding != 0 {
                stuck.push(format!(
                    "exciter {exciter}, held {hold_s} s: RMS {rms:.4} at 19-20 s, \
                         {sounding} voices sounding"
                ));
            }
        }
    }
    assert!(stuck.is_empty(), "{}", stuck.join("\n"));
}
