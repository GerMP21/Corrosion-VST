use super::*;
use crate::offline::{OfflineNote, PresetRenderer};
use crate::{CorrosionParams, Object, Preset};

const RATE: u32 = 48_000;
const HAND_STRIKE: i32 = 2;
const FELT_MALLET: i32 = 3;
const HOLD_S: usize = 3;
const OBJECTS: [Object; 4] = [Object::Pipe, Object::Tank, Object::IBeam, Object::Plate];

fn db(samples: &[f32]) -> f32 {
    let sum: f64 = samples.iter().map(|&x| f64::from(x).powi(2)).sum();
    (10.0 * (sum / samples.len() as f64).max(1e-30).log10()) as f32
}

/// Middle C on the default patch with a Felt Mallet, held 3 s and released:
/// 3.5 s of the plugin's output.
fn note(object: Object, env_amount: f32) -> Vec<f32> {
    let mut patch = Preset::from_params("Mallet", &CorrosionParams::default());
    patch.exciter = FELT_MALLET;
    patch.object = object;
    patch.extra.env_amount = env_amount;
    let notes = [
        OfflineNote::on(0, 60, 100.0 / 127.0),
        OfflineNote::off(HOLD_S * RATE as usize, 60),
    ];
    let render = PresetRenderer::new(&patch).render(&notes, RATE, RATE as usize * 7 / 2);
    render.output.iter().map(|&(l, r)| 0.5 * (l + r)).collect()
}

fn second(samples: &[f32], n: usize) -> f32 {
    db(&samples[n * RATE as usize..(n + 1) * RATE as usize])
}

#[test]
fn a_held_felt_mallet_note_keeps_ringing_below_env_amount_one() {
    let mut failures = Vec::new();
    for object in OBJECTS {
        let full = note(object, 1.0);
        for amount in [0.99, 0.9, 0.5] {
            let samples = note(object, amount);
            for n in 1..HOLD_S {
                let change = second(&samples, n) - second(&full, n);
                if change < -6.0 {
                    failures.push(format!(
                        "{object:?} at {amount}, second {n}: {change:+.1} dB"
                    ));
                }
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn a_felt_mallet_note_does_not_ring_again_at_note_off() {
    let mut failures = Vec::new();
    for object in OBJECTS {
        for amount in [0.99, 0.9, 0.5, 0.0] {
            let samples = note(object, amount);
            let held = second(&samples, HOLD_S - 1);
            let tail = db(&samples[HOLD_S * RATE as usize..]);
            if tail > held {
                failures.push(format!("{object:?} at {amount}: {held:.1} to {tail:.1} dB"));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// The force envelope over 2 s, with Attack 0.05 s and Release 0.5 s, the
/// key released at `off_s`.
fn envelope(exciter: i32, env_amount: f32, off_s: f32) -> Vec<f32> {
    let mut voice = Voice::new();
    voice.set_rate(RATE as f32);
    voice.active = true;
    voice.exciter_type = exciter;
    let controls = VoiceControls {
        env_attack: 0.05,
        env_release: 0.5,
        env_amount,
        velocity_to_peak: 1.0,
        ..VoiceControls::default()
    };
    voice.configure_envelope(exciter, 1.0, controls);
    let off = (off_s * RATE as f32) as usize;
    (0..2 * RATE as usize)
        .map(|i| {
            if i == off {
                voice.note_off();
            }
            voice.process_force_envelope()
        })
        .collect()
}

#[test]
fn a_note_off_during_the_felt_mallets_fade_changes_nothing() {
    // The fall ends at 0.55 s with the push at 0.5; it is gone at 0.8 s.
    let held = envelope(FELT_MALLET, 0.5, 10.0);
    assert!(held[(0.6 * RATE as f32) as usize] > 0.1, "not fading yet");
    assert_eq!(held[(0.9 * RATE as f32) as usize], 0.0, "still pushing");
    assert_eq!(held, envelope(FELT_MALLET, 0.5, 0.65));
}

#[test]
fn a_hand_strike_keeps_its_push_until_note_off() {
    let samples = envelope(HAND_STRIKE, 0.0, 10.0);
    let level = samples[RATE as usize / 10];
    assert!(level > 0.0);
    assert_eq!(samples[samples.len() - 1], level);
}
