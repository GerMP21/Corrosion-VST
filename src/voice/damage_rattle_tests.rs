
use super::*;

const SR: u32 = 48_000;

/// A Bow on a Tank at Damage 6, C4 velocity 100, the spec's damaged
/// note (its gate stays open), with the voice created in `mode`.
fn bowed_tank(mode: RattleMode, damage: f32) -> Voice {
    let before = RATTLE_MODE_DEFAULT.with(|c| c.replace(mode));
    let mut voice = Voice::new();
    RATTLE_MODE_DEFAULT.with(|c| c.set(before));
    voice.set_rate(SR as f32);
    voice.note_on(60, 100.0, ModalProfileId::Tank, 0, 1.0, 0.0, damage, 1);
    voice
}

/// The rattle taps over 1 s after 0.5 s of settling, at Width 1.5.
fn rattle_taps(voice: &mut Voice) -> Vec<(f32, f32)> {
    for _ in 0..SR / 2 {
        voice.process_sample_stereo(SR, 1.5);
    }
    (0..SR)
        .map(|_| {
            voice.process_sample_stereo(SR, 1.5);
            voice.rattle_tap
        })
        .collect()
}

fn rms_db(xs: impl Iterator<Item = f32>) -> f64 {
    let (mut sum, mut n) = (0.0f64, 0usize);
    for x in xs {
        sum += f64::from(x) * f64::from(x);
        n += 1;
    }
    10.0 * (sum / n.max(1) as f64).max(1e-30).log10()
}

/// Spec "Left and right rattles are independent".
#[test]
fn the_rattle_is_independent_per_channel() {
    let taps = rattle_taps(&mut bowed_tank(RattleMode::Independent, 6.0));
    let (mut ll, mut rr, mut lr) = (0.0f64, 0.0f64, 0.0f64);
    for &(l, r) in &taps {
        let (l, r) = (f64::from(l), f64::from(r));
        ll += l * l;
        rr += r * r;
        lr += l * r;
    }
    let open = taps.iter().filter(|t| t.0 != 0.0).count();
    assert!(
        open > SR as usize / 2,
        "the gate was open for {open} samples"
    );
    let correlation = lr / (ll * rr).sqrt();
    assert!(
        correlation.abs() < 0.1,
        "rattle L/R correlation {correlation:.3}"
    );
}

/// The old shared rattle is the same on both channels (the reference
/// the independent rattle replaces).
#[test]
fn the_shared_rattle_is_identical_on_both_channels() {
    let taps = rattle_taps(&mut bowed_tank(RattleMode::Shared, 6.0));
    assert!(taps.iter().any(|t| t.0 != 0.0));
    assert!(taps.iter().all(|t| t.0 == t.1));
}

/// Spec "Per-channel level is kept".
#[test]
fn each_channel_keeps_the_shared_rattle_level() {
    let shared = rattle_taps(&mut bowed_tank(RattleMode::Shared, 6.0));
    let independent = rattle_taps(&mut bowed_tank(RattleMode::Independent, 6.0));
    assert!(shared.iter().filter(|t| t.0 != 0.0).count() > SR as usize / 2);
    let reference = rms_db(shared.iter().map(|t| t.0));
    for (channel, level) in [
        ("left", rms_db(independent.iter().map(|t| t.0))),
        ("right", rms_db(independent.iter().map(|t| t.1))),
    ] {
        assert!(
            (level - reference).abs() <= 1.0,
            "{channel} rattle {level:.2} dB, shared {reference:.2} dB"
        );
    }
}

/// Spec "Undamaged notes are unchanged": at Damage 0 the stereo output
/// is bit-identical to the old shared rattle's, for every exciter.
#[test]
fn undamaged_notes_are_bit_identical() {
    for exciter in 1..=16 {
        let make = |mode: RattleMode| {
            let before = RATTLE_MODE_DEFAULT.with(|c| c.replace(mode));
            let mut voice = Voice::new();
            RATTLE_MODE_DEFAULT.with(|c| c.set(before));
            voice.set_rate(SR as f32);
            voice.note_on(60, 100.0, ModalProfileId::Plate, 0, 1.0, 0.0, 0.0, exciter);
            voice
        };
        let (mut new, mut old) = (make(RattleMode::Independent), make(RattleMode::Shared));
        for i in 0..SR / 2 {
            let (a, b) = (
                new.process_sample_stereo(SR, 1.0),
                old.process_sample_stereo(SR, 1.0),
            );
            assert_eq!(
                (a.0.to_bits(), a.1.to_bits()),
                (b.0.to_bits(), b.1.to_bits()),
                "exciter {exciter}, sample {i}"
            );
        }
    }
}
