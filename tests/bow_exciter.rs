use corrosion::dsp::ModalProfileId;
use corrosion::voice::Voice;

#[test]
fn bow_exciter_produces_sustained_output() {
    let sample_rate = 48_000u32;
    let mut voice = Voice::new();
    voice.note_on(60, 100.0, ModalProfileId::Pipe, 0, 1.0, 0.0, 0.0, 1);

    let mut samples = Vec::new();
    for _ in 0..(sample_rate * 2) {
        samples.push(voice.process_sample(sample_rate));
    }

    assert!(samples.iter().all(|s| s.is_finite()));

    let early_energy: f32 = samples.iter().take(1000).map(|s| s.abs()).sum();
    let late_energy: f32 = samples.iter().skip(1000).take(1000).map(|s| s.abs()).sum();

    assert!(
        late_energy > early_energy * 0.1,
        "bow exciter should sustain: early={early_energy}, late={late_energy}"
    );
}

#[test]
fn bow_and_hand_strike_produce_different_output() {
    let sample_rate = 48_000u32;
    let frames = 10_000;

    let mut hand_strike_voice = Voice::new();
    hand_strike_voice.note_on(60, 100.0, ModalProfileId::Pipe, 0, 1.0, 0.0, 0.0, 2);

    let mut bow_voice = Voice::new();
    bow_voice.note_on(60, 100.0, ModalProfileId::Pipe, 0, 1.0, 0.0, 0.0, 1);

    let mut hand_strike_samples = Vec::new();
    let mut bow_samples = Vec::new();

    for _ in 0..frames {
        hand_strike_samples.push(hand_strike_voice.process_sample(sample_rate));
        bow_samples.push(bow_voice.process_sample(sample_rate));
    }

    // How far apart the two waveforms are, against their own energy: 0 for
    // the same output, about 1 for unrelated ones, 2 for opposite ones. It
    // used to compare the two energies (> 1.5×), a proxy that the Gesture
    // Modifiers' velocity response on Hand Strike brought to 1.19×
    // (`scope-gesture-modifiers`) although the outputs stay unrelated.
    let hand_strike_energy: f32 = hand_strike_samples.iter().map(|s| s * s).sum();
    let bow_energy: f32 = bow_samples.iter().map(|s| s * s).sum();
    let difference: f32 = hand_strike_samples
        .iter()
        .zip(&bow_samples)
        .map(|(h, b)| (h - b) * (h - b))
        .sum();
    let distance = difference / (hand_strike_energy + bow_energy).max(1e-10);

    assert!(
        distance > 0.5,
        "bow and hand strike should produce clearly different output: distance={distance}"
    );
}

/// The roughness ripple's frequency, in hertz, on the force of a Bow
/// exciter at `sample_rate` bowing at `speed` (the resonator held still, so
/// the force is a constant times `1 + 0.3·roughness·ripple`): counted from
/// the upward crossings of the force's mean over one steady second.
fn ripple_hz(sample_rate: f32, speed: f32, velocity: f32) -> f32 {
    use corrosion::dsp::exciters::BowExciter;
    let mut bow = BowExciter::new();
    bow.set_sample_rate(sample_rate);
    bow.set_parameters(1.0, speed, 1.0, 0.485);
    bow.trigger(velocity);
    let n = sample_rate as usize;
    for _ in 0..4 * n {
        bow.process_sample(0.0);
    }
    let force: Vec<f32> = (0..n).map(|_| bow.process_sample(0.0)).collect();
    let mean = force.iter().sum::<f32>() / n as f32;
    let crossings = force
        .windows(2)
        .filter(|w| w[0] < mean && w[1] >= mean)
        .count();
    crossings as f32
}

/// Spec "Same ripple at three rates": the default Bow note (speed 1.05 at
/// velocity 100) with Roughness 1 has one ripple pitch at 44.1, 48 and
/// 96 kHz, within 1 % (`fix-internals-wiki-findings`; it used to fold to
/// 941, 2959 and 45 041 Hz).
#[test]
fn the_bow_ripple_has_one_pitch_at_every_rate() {
    let velocity = 100.0 / 127.0;
    let at_48k = ripple_hz(48_000.0, 1.05, velocity);
    for rate in [44_100.0, 96_000.0] {
        let other = ripple_hz(rate, 1.05, velocity);
        assert!(
            (other / at_48k - 1.0).abs() <= 0.01,
            "{rate} Hz: ripple {other} Hz, {at_48k} Hz at 48 kHz"
        );
    }
}

/// Spec "No folded ripple": at the Bow's top speed the ripple stays under
/// 44.1 kHz's Nyquist and matches 96 kHz within 1 %.
#[test]
fn the_bow_ripple_never_folds() {
    let at_44k = ripple_hz(44_100.0, 5.0, 1.0);
    let at_96k = ripple_hz(96_000.0, 5.0, 1.0);
    assert!(at_44k < 22_050.0, "ripple {at_44k} Hz at 44.1 kHz");
    assert!(
        (at_44k / at_96k - 1.0).abs() <= 0.01,
        "ripple {at_44k} Hz at 44.1 kHz, {at_96k} Hz at 96 kHz"
    );
}
