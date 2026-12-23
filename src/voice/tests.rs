
use super::{midi_to_hz, Voice, VoiceControls};
use crate::dsp::ModalProfileId;

#[test]
fn midi_69_is_a440() {
    assert!((midi_to_hz(69) - 440.0).abs() < 1e-3);
}

#[test]
fn midi_57_is_a220() {
    assert!((midi_to_hz(57) - 220.0).abs() < 1e-3);
}

#[test]
fn midi_60_is_c4() {
    let hz = midi_to_hz(60);
    assert!((hz - 261.626).abs() < 0.1);
}

#[test]
fn hit_attack_has_the_same_area_at_every_rate() {
    // A short strike on the attack ramp: the envelope's area over its
    // first millisecond matches the continuous ramp `t / attack` at every
    // rate, because the ramp is sampled at sample centres
    // (`resolve-exciter-tradeoffs`, design Decision 5).
    let attack = 0.005;
    let window = 0.001;
    let exact = 0.5 * window * window / attack;
    for sample_rate in [44_100.0f32, 48_000.0, 96_000.0] {
        let mut voice = Voice::new();
        voice.set_rate(sample_rate);
        // The Gesture Modifiers at their neutral values: the ramp itself
        // (`scope-gesture-modifiers` scales its time and peak).
        let controls = VoiceControls {
            env_attack: attack,
            env_amount: 1.0,
            velocity_to_peak: 1.0,
            global_time_scale: 1.0,
            velocity_to_level: 0.0,
            velocity_to_time: 0.0,
            curve_tension: 0.0,
            ..VoiceControls::default()
        };
        voice.configure_envelope(0, 0.8, controls);
        let samples = (window * sample_rate).round() as usize;
        let area: f32 = (0..samples)
            .map(|_| voice.process_force_envelope())
            .sum::<f32>()
            / sample_rate;
        let duration = samples as f32 / sample_rate;
        let expected = exact * (duration / window).powi(2);
        assert!(
            (area / expected - 1.0).abs() < 0.005,
            "{sample_rate}: area {area:.4e}, continuous {expected:.4e}"
        );
    }
    // At the default Gesture Modifiers (a lower peak, velocity's gain
    // and time scale) the area is the same at every rate too.
    let area_at = |sample_rate: f32| {
        let mut voice = Voice::new();
        voice.set_rate(sample_rate);
        let controls = VoiceControls {
            env_attack: attack,
            ..VoiceControls::default()
        };
        voice.configure_envelope(0, 0.8, controls);
        let samples = (window * sample_rate).round() as usize;
        let area: f32 = (0..samples)
            .map(|_| voice.process_force_envelope())
            .sum::<f32>()
            / sample_rate;
        let duration = samples as f32 / sample_rate;
        area / (duration / window).powi(2)
    };
    let reference = area_at(48_000.0);
    for sample_rate in [44_100.0f32, 96_000.0] {
        let area = area_at(sample_rate);
        assert!(
            (area / reference - 1.0).abs() < 0.005,
            "default modifiers, {sample_rate}: area {area:.4e}, 48 kHz {reference:.4e}"
        );
    }
}

/// Triggers a Bow note's friction MSEG at 48 kHz with `controls` and
/// returns the Onset stage's length in samples and the level it reached.
fn friction_onset(controls: VoiceControls) -> (usize, f32) {
    use crate::dsp::Stage;
    let mut voice = Voice::new();
    voice.set_rate(48_000.0);
    // No velocity-to-time scaling, so the stage lasts exactly its time.
    let controls = VoiceControls {
        velocity_to_time: 0.0,
        ..controls
    };
    voice.configure_envelope(1, 0.8, controls);
    let mut samples = 0;
    let mut level = 0.0f32;
    while samples < 200_000 {
        let _ = voice.process_force_envelope();
        if voice.mseg.stage() != Stage::Onset {
            break;
        }
        level = voice.mseg.current_level();
        samples += 1;
    }
    (samples, level)
}

#[test]
fn onset_time_and_level_are_separate() {
    // `m01-m04-m05-clarify-parameters` (M1): Onset Time sets only the
    // stage's length, Onset Level only its level.
    let with_time = |time: f32| {
        friction_onset(VoiceControls {
            mseg_onset: time,
            mseg_onset_level: 0.2,
            ..VoiceControls::default()
        })
    };
    let (short_len, short_level) = with_time(0.01);
    let (long_len, long_level) = with_time(0.5);
    assert!(
        (short_level - 0.2).abs() < 1e-3 && (long_level - 0.2).abs() < 1e-3,
        "onset levels {short_level} and {long_level}, want 0.2"
    );
    assert!(
        (short_len as i64 - 480).abs() <= 1 && (long_len as i64 - 24_000).abs() <= 1,
        "onset lengths {short_len} and {long_len} samples"
    );
}

#[test]
fn default_onset_level_is_the_old_shared_level() {
    // The old code took the onset level from Onset (time) clamped to
    // 0–1. The new default keeps that level, so the default patch is
    // bit-identical (verified by render hash, see the change's design).
    let controls = VoiceControls::default();
    assert_eq!(
        controls.mseg_onset_level,
        controls.mseg_onset.clamp(0.0, 1.0)
    );
    let params = crate::params::CorrosionParams::default();
    assert_eq!(
        params.mseg_onset_level.value(),
        params.mseg_onset.value().clamp(0.0, 1.0)
    );
    assert_eq!(params.mseg_onset.value(), controls.mseg_onset);
}

#[test]
fn voice_starts_inactive() {
    let voice = Voice::new();
    assert!(!voice.is_active());
}

#[test]
fn note_on_activates_voice() {
    let mut voice = Voice::new();
    voice.note_on(60, 100.0, ModalProfileId::Pipe, 0, 1.0, 0.0, 0.0, 2);
    assert!(voice.is_active());
}

#[test]
fn note_off_deactivates_voice() {
    let mut voice = Voice::new();
    voice.note_on(60, 100.0, ModalProfileId::Pipe, 0, 1.0, 0.0, 0.0, 2);
    voice.note_off();
    assert!(!voice.is_active());
}

#[test]
fn note_off_natural_decay() {
    let mut voice = Voice::new();
    voice.note_on(60, 100.0, ModalProfileId::Pipe, 0, 1.0, 0.0, 0.0, 2);

    let sample_rate = 48_000u32;
    let note_off_frame = 4800;
    let total_frames = 48_000;

    let mut output = Vec::with_capacity(total_frames);
    for frame in 0..total_frames {
        if frame == note_off_frame {
            voice.note_off();
        }
        output.push(voice.process_sample(sample_rate));
    }

    let pre_rms: f32 = output[..note_off_frame]
        .iter()
        .map(|s| s * s)
        .sum::<f32>()
        .sqrt()
        / note_off_frame as f32;
    let post_rms: f32 = output[note_off_frame..]
        .iter()
        .map(|s| s * s)
        .sum::<f32>()
        .sqrt()
        / (total_frames - note_off_frame) as f32;

    assert!(pre_rms > 0.0, "pre-off should be audible");
    assert!(
            post_rms > pre_rms * 0.10,
            "post-off RMS ({post_rms}) should be > 10% of pre-off RMS ({pre_rms}) — natural decay, not cut"
        );
}

#[test]
fn output_clamped_to_unit_range() {
    let mut voice = Voice::new();
    voice.note_on(60, 127.0, ModalProfileId::Pipe, 0, 1.0, 0.0, 0.0, 2);

    let sample_rate = 48_000u32;
    for _ in 0..48_000 {
        let sample = voice.process_sample(sample_rate);
        assert!(
            (-1.0..=1.0).contains(&sample),
            "output sample {sample} outside [-1, 1]"
        );
    }
}

#[test]
fn output_finite_over_long_render() {
    let mut voice = Voice::new();
    voice.note_on(36, 127.0, ModalProfileId::Pipe, 0, 1.0, 0.0, 0.0, 2);

    let sample_rate = 48_000u32;
    for _ in 0..96_000 {
        let sample = voice.process_sample(sample_rate);
        assert!(sample.is_finite(), "non-finite output: {sample}");
    }
}

#[test]
fn active_voice_not_falsely_deactivated() {
    let mut voice = Voice::new();
    voice.note_on(60, 100.0, ModalProfileId::Tank, 0, 1.0, 0.0, 0.0, 2);

    let sample_rate = 48_000u32;
    let half_second = 48_000 / 2;

    for _ in 0..half_second {
        voice.process_sample(sample_rate);
    }

    assert!(
        voice.is_active(),
        "voice should still be active at t=0.5s for tank profile"
    );
}

#[test]
fn note_pitch_retargets_modal_bank() {
    let mut low_voice = Voice::new();
    let mut high_voice = Voice::new();

    low_voice.note_on(57, 100.0, ModalProfileId::Pipe, 0, 1.0, 0.0, 0.0, 2);
    high_voice.note_on(69, 100.0, ModalProfileId::Pipe, 0, 1.0, 0.0, 0.0, 2);

    let low_frequency = low_voice.resonator.modes[0].spec.frequency_hz;
    let high_frequency = high_voice.resonator.modes[0].spec.frequency_hz;

    assert!(
        high_frequency > low_frequency * 1.9,
        "expected higher note to retune modal bank: low={low_frequency}, high={high_frequency}"
    );
}

#[test]
fn controls_change_resonator_specs() {
    let mut dark_voice = Voice::new();
    let mut bright_voice = Voice::new();

    dark_voice.note_on_with_controls(
        60,
        100.0,
        ModalProfileId::Pipe,
        0,
        1.0,
        0.0,
        0.0,
        1,
        VoiceControls {
            res_damping: 1.0,
            res_brightness: 0.0,
            ..VoiceControls::default()
        },
    );
    bright_voice.note_on_with_controls(
        60,
        100.0,
        ModalProfileId::Pipe,
        0,
        1.0,
        0.0,
        0.0,
        1,
        VoiceControls {
            res_damping: 0.0,
            res_brightness: 1.0,
            ..VoiceControls::default()
        },
    );

    assert!(
        dark_voice.resonator.modes[0].spec.decay_seconds
            < bright_voice.resonator.modes[0].spec.decay_seconds
    );
    assert!(
        dark_voice.resonator.modes.last().unwrap().spec.gain
            < bright_voice.resonator.modes.last().unwrap().spec.gain
    );
}

#[test]
fn bow_controls_change_output() {
    let mut soft_voice = Voice::new();
    let mut aggressive_voice = Voice::new();

    soft_voice.note_on_with_controls(
        60,
        100.0,
        ModalProfileId::Pipe,
        0,
        1.0,
        0.0,
        0.0,
        1,
        VoiceControls {
            bow_pressure: 0.2,
            bow_speed: 0.2,
            rosin_grip: 0.1,
            slip_curve: 0.1,
            mseg_sustain: 0.2,
            ..VoiceControls::default()
        },
    );
    aggressive_voice.note_on_with_controls(
        60,
        100.0,
        ModalProfileId::Pipe,
        0,
        1.0,
        0.0,
        0.0,
        1,
        VoiceControls {
            bow_pressure: 2.0,
            bow_speed: 2.0,
            rosin_grip: 1.5,
            slip_curve: 1.5,
            mseg_sustain: 1.0,
            ..VoiceControls::default()
        },
    );

    let sample_rate = 48_000u32;
    let soft_energy: f32 = (0..1024)
        .map(|_| soft_voice.process_sample(sample_rate).abs())
        .sum();
    let aggressive_energy: f32 = (0..1024)
        .map(|_| aggressive_voice.process_sample(sample_rate).abs())
        .sum();

    assert!(aggressive_energy > soft_energy, "expected bow controls to change output: soft={soft_energy}, aggressive={aggressive_energy}");
}

#[test]
fn character_param_changes_resonator_output() {
    // A curated per-object character control (Plate Aspect) must
    // measurably change the resonator output now that the algorithmic
    // path is the only path.
    let mut square_voice = Voice::new();
    let mut rect_voice = Voice::new();

    let mut square = VoiceControls::default();
    square.character.plate_aspect = 1.0;
    let mut rect = VoiceControls::default();
    rect.character.plate_aspect = 4.0;

    square_voice.note_on_with_controls(
        60,
        100.0,
        ModalProfileId::Plate,
        0,
        1.0,
        0.0,
        0.0,
        2,
        square,
    );
    rect_voice.note_on_with_controls(60, 100.0, ModalProfileId::Plate, 0, 1.0, 0.0, 0.0, 2, rect);

    let sample_rate = 48_000u32;
    let mut square_energy = 0.0f32;
    let mut rect_energy = 0.0f32;
    for _ in 0..2048 {
        let s = square_voice.process_sample(sample_rate);
        let r = rect_voice.process_sample(sample_rate);
        assert!(s.is_finite());
        assert!(r.is_finite());
        square_energy += s.abs();
        rect_energy += r.abs();
    }

    assert!(
        (square_energy - rect_energy).abs() > 0.01,
        "plate aspect character param should measurably change resonator output"
    );
}

#[test]
fn chain_resonator_tracks_pitch() {
    // Chain previously ignored the MIDI note; the fundamental must now
    // follow the note like the other objects.
    let mut low_voice = Voice::new();
    let mut high_voice = Voice::new();

    low_voice.note_on(45, 100.0, ModalProfileId::Chain, 0, 1.0, 0.0, 0.0, 2);
    high_voice.note_on(69, 100.0, ModalProfileId::Chain, 0, 1.0, 0.0, 0.0, 2);

    let low = low_voice.resonator.modes[0].spec.frequency_hz;
    let high = high_voice.resonator.modes[0].spec.frequency_hz;
    assert!(
        high > low * 1.5,
        "expected higher note to raise the chain cluster: low={low}, high={high}"
    );
}

#[test]
fn mode_count_scale_changes_resonator_density() {
    // Eco should produce fewer modes than Render at note-on for the same
    // profile. The exact counts depend on the per-object generator, but
    // Render-scaled mode count must strictly exceed Eco-scaled mode count
    // for at least one profile we ship.
    let mut eco_voice = Voice::new();
    let mut render_voice = Voice::new();

    let eco = VoiceControls {
        mode_count_scale: 0.5,
        ..VoiceControls::default()
    };
    let render = VoiceControls {
        mode_count_scale: 2.0,
        ..VoiceControls::default()
    };

    eco_voice.note_on_with_controls(60, 100.0, ModalProfileId::Pipe, 0, 1.0, 0.0, 0.0, 2, eco);
    render_voice.note_on_with_controls(
        60,
        100.0,
        ModalProfileId::Pipe,
        0,
        1.0,
        0.0,
        0.0,
        2,
        render,
    );

    let eco_modes = eco_voice.resonator.modes.len();
    let render_modes = render_voice.resonator.modes.len();
    assert!(
        render_modes > eco_modes,
        "Render quality should produce more modes than Eco: eco={eco_modes}, render={render_modes}"
    );
}

#[test]
fn held_note_damping_automation_shortens_decay() {
    // A long-sustaining specialty voice gets clobbered with maximum damping
    // mid-note. The resonator decay must collapse — proving held-note
    // automation actually retunes the modes after note-on.
    let mut voice = Voice::new();
    let bright = VoiceControls {
        res_damping: 0.0, // longest possible decay
        res_brightness: 0.5,
        ..VoiceControls::default()
    };
    // Pneumatic jet sustains as long as the note is held.
    voice.note_on_with_controls(
        60,
        127.0,
        ModalProfileId::Pipe,
        0,
        1.0,
        0.0,
        0.0,
        13,
        bright,
    );

    let sample_rate = 48_000u32;
    for _ in 0..4_096 {
        voice.process_sample(sample_rate);
    }

    let baseline_decay = voice.resonator.modes[0].spec.decay_seconds;

    voice.update_live_controls(
        1.0, // max damping → shortest decay
        0.5,
        0.5,
        1.0,
        0.0,
        0.0,
        0.1,
        0.3,
        0.5,
        sample_rate,
    );

    let damped_decay = voice.resonator.modes[0].spec.decay_seconds;
    assert!(
            damped_decay < baseline_decay * 0.5,
            "held-note damping automation should shorten decay: baseline={baseline_decay}, damped={damped_decay}"
        );
}

#[test]
fn held_note_automation_skips_released_voices() {
    // Released (tail) voices keep their note-on snapshot so held-note
    // automation never reaches them.
    let mut voice = Voice::new();
    voice.note_on(60, 100.0, ModalProfileId::Pipe, 0, 1.0, 0.0, 0.0, 13);
    voice.note_off();

    let pre = voice.resonator.modes[0].spec.decay_seconds;
    voice.update_live_controls(1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.1, 0.3, 0.5, 48_000);
    let post = voice.resonator.modes[0].spec.decay_seconds;

    assert_eq!(pre, post, "tail voices should not receive live automation");
}

#[test]
fn taut_cable_dynamic_hook_changes_output() {
    // With the tension-drop hook wired into the per-sample loop, a large
    // tension drop must measurably change the cable's output versus none.
    let mut stiff_voice = Voice::new();
    let mut boing_voice = Voice::new();

    let mut stiff = VoiceControls::default();
    stiff.character.cable_tension_drop = 0.0;
    let mut boing = VoiceControls::default();
    boing.character.cable_tension_drop = 1.0;

    stiff_voice.note_on_with_controls(
        48,
        127.0,
        ModalProfileId::TautCable,
        0,
        1.0,
        0.0,
        0.0,
        4,
        stiff,
    );
    boing_voice.note_on_with_controls(
        48,
        127.0,
        ModalProfileId::TautCable,
        0,
        1.0,
        0.0,
        0.0,
        4,
        boing,
    );

    let sample_rate = 48_000u32;
    let mut stiff_energy = 0.0f32;
    let mut boing_energy = 0.0f32;
    for _ in 0..4096 {
        let s = stiff_voice.process_sample(sample_rate);
        let b = boing_voice.process_sample(sample_rate);
        assert!(s.is_finite());
        assert!(b.is_finite());
        stiff_energy += s.abs();
        boing_energy += b.abs();
    }

    assert!(
            (stiff_energy - boing_energy).abs() > 0.01,
            "tension-drop dynamic hook should change output: stiff={stiff_energy}, boing={boing_energy}"
        );
}

#[test]
fn pitch_bend_semitones_factor_round_trip() {
    // ±12 semitones → exactly an octave; 0 → unity.
    let neutral = super::pitch_bend_semitones_to_factor(0.0);
    let octave_up = super::pitch_bend_semitones_to_factor(12.0);
    let octave_down = super::pitch_bend_semitones_to_factor(-12.0);
    assert!((neutral - 1.0).abs() < 1e-6);
    assert!((octave_up - 2.0).abs() < 1e-5);
    assert!((octave_down - 0.5).abs() < 1e-5);
}

#[test]
fn pitch_bend_retunes_held_resonator_modes() {
    // Bending up an octave must roughly double the resonator's first-mode
    // frequency without re-allocating the modal bank.
    let mut voice = Voice::new();
    voice.note_on(60, 100.0, ModalProfileId::Pipe, 0, 1.0, 0.0, 0.0, 2);
    let neutral = voice.resonator.modes[0].spec.frequency_hz;

    voice.set_pitch_bend_semitones(12.0);
    let bent = voice.resonator.modes[0].spec.frequency_hz;
    assert!(
        (bent - neutral * 2.0).abs() < neutral * 0.01,
        "octave bend should double mode frequency: neutral={neutral}, bent={bent}"
    );

    // Returning to neutral should restore the original frequency.
    voice.set_pitch_bend_semitones(0.0);
    let restored = voice.resonator.modes[0].spec.frequency_hz;
    assert!(
        (restored - neutral).abs() < neutral * 0.001,
        "bend back to 0 should restore the original frequency"
    );
}

#[test]
fn channel_pressure_increases_voice_output() {
    // Aftertouch should raise the rendered amplitude. We compare a quiet
    // voice against the same voice with full channel pressure.
    let mut quiet = Voice::new();
    let mut pressed = Voice::new();
    quiet.note_on(60, 100.0, ModalProfileId::Pipe, 0, 1.0, 0.0, 0.0, 2);
    pressed.note_on(60, 100.0, ModalProfileId::Pipe, 0, 1.0, 0.0, 0.0, 2);
    pressed.set_channel_pressure(1.0);

    let sample_rate = 48_000u32;
    let quiet_energy: f32 = (0..2048)
        .map(|_| quiet.process_sample(sample_rate).abs())
        .sum();
    let pressed_energy: f32 = (0..2048)
        .map(|_| pressed.process_sample(sample_rate).abs())
        .sum();
    assert!(
            pressed_energy > quiet_energy * 1.1,
            "channel pressure should audibly boost output: quiet={quiet_energy}, pressed={pressed_energy}"
        );
}

#[test]
fn mod_wheel_boosts_output_independently_of_pressure() {
    // Mod wheel uses a separate axis from pressure so hosts that send only
    // CC1 still get an audible response.
    let mut neutral = Voice::new();
    let mut wheeled = Voice::new();
    neutral.note_on(60, 100.0, ModalProfileId::Pipe, 0, 1.0, 0.0, 0.0, 2);
    wheeled.note_on(60, 100.0, ModalProfileId::Pipe, 0, 1.0, 0.0, 0.0, 2);
    wheeled.set_mod_wheel(1.0);

    let sample_rate = 48_000u32;
    let neutral_energy: f32 = (0..2048)
        .map(|_| neutral.process_sample(sample_rate).abs())
        .sum();
    let wheeled_energy: f32 = (0..2048)
        .map(|_| wheeled.process_sample(sample_rate).abs())
        .sum();
    assert!(
        wheeled_energy > neutral_energy * 1.05,
        "mod wheel should audibly boost output: neutral={neutral_energy}, wheeled={wheeled_energy}"
    );
}

#[test]
fn poly_pressure_overrides_channel_pressure_when_higher() {
    // Per-note pressure must reach the expression scaler even if channel
    // pressure is lower (MPE / poly aftertouch path).
    let mut voice = Voice::new();
    voice.note_on(60, 100.0, ModalProfileId::Pipe, 0, 1.0, 0.0, 0.0, 2);

    voice.set_channel_pressure(0.0);
    voice.set_poly_pressure(1.0);
    let with_poly = voice.expression_gain();
    voice.set_poly_pressure(0.0);
    let baseline = voice.expression_gain();

    assert!(
        with_poly > baseline + 0.1,
        "poly pressure should raise expression gain: baseline={baseline}, with_poly={with_poly}"
    );
}

/// Measurement for `fix-resonator-sample-rate-gain` (task 2.1): a struck
/// and a bowed C4 on Tank, Pipe and Plate through the full voice at 44.1,
/// 48 and 96 kHz. Reports the raw resonator peak (before the voice's
/// clamp) and the voice output RMS, each relative to 48 kHz.
#[test]
#[ignore]
fn sample_rate_voice_level_measurements() {
    use crate::dsp::{ModalProfileId, ResonatorCore};
    println!("| note | rate | raw peak (dB vs 48k) | output RMS (dB vs 48k) |");
    println!("|---|---|---|---|");
    for (exciter, exciter_name) in [(2, "HandStrike"), (1, "Bow")] {
        for profile in [
            ModalProfileId::Tank,
            ModalProfileId::Pipe,
            ModalProfileId::Plate,
        ] {
            let measure = |sample_rate: u32| {
                let mut voice = Voice::new();
                voice.note_on_with_controls(
                    60,
                    100.0,
                    profile,
                    0,
                    1.0,
                    0.0,
                    0.0,
                    exciter,
                    VoiceControls::default(),
                );
                let (mut raw_peak, mut sum_sq) = (0.0_f32, 0.0_f64);
                let n = sample_rate as usize * 2;
                for i in 0..n {
                    if i == n / 2 {
                        voice.note_off();
                    }
                    let excitation = voice.process_exciter();
                    let raw = voice.resonator.process_sample(excitation, sample_rate);
                    raw_peak = raw_peak.max(raw.abs());
                    let out = raw.clamp(-1.0, 1.0);
                    sum_sq += (out * out) as f64;
                }
                (raw_peak, (sum_sq / n as f64).sqrt() as f32)
            };
            let (ref_peak, ref_rms) = measure(48_000);
            for sample_rate in [44_100, 96_000] {
                let (peak, rms) = measure(sample_rate);
                println!(
                    "| {exciter_name} {profile:?} | {sample_rate} | {:+.1} | {:+.1} |",
                    20.0 * (peak / ref_peak).log10(),
                    20.0 * (rms / ref_rms).log10()
                );
            }
        }
    }
}

// --- Sample-rate independence (fix-sample-rate-time-constants) ---

/// Render Pipe C4 at velocity 100 with `exciter`: `held` seconds held,
/// then `released` seconds after note-off. Returns the voice output.
fn render_pipe_note(exciter: i32, sample_rate: u32, held: f32, released: f32) -> Vec<f32> {
    render_pipe_note_with(
        exciter,
        sample_rate,
        held,
        released,
        VoiceControls::default(),
    )
}

/// `controls` with the Gesture Modifiers at their neutral values.
fn neutral_gestures() -> VoiceControls {
    VoiceControls {
        env_amount: 1.0,
        velocity_to_peak: 1.0,
        global_time_scale: 1.0,
        velocity_to_level: 0.0,
        velocity_to_time: 0.0,
        curve_tension: 0.0,
        ..VoiceControls::default()
    }
}

fn render_pipe_note_with(
    exciter: i32,
    sample_rate: u32,
    held: f32,
    released: f32,
    controls: VoiceControls,
) -> Vec<f32> {
    let mut voice = Voice::new();
    voice.note_on_with_controls(
        60,
        100.0,
        crate::dsp::ModalProfileId::Pipe,
        0,
        1.0,
        0.0,
        0.0,
        exciter,
        controls,
    );
    let held_n = (held * sample_rate as f32) as usize;
    let total = held_n + (released * sample_rate as f32) as usize;
    (0..total)
        .map(|i| {
            if i == held_n {
                voice.note_off();
            }
            voice.process_sample(sample_rate)
        })
        .collect()
}

fn rms(xs: &[f32]) -> f32 {
    (xs.iter().map(|&x| (x * x) as f64).sum::<f64>() / xs.len().max(1) as f64).sqrt() as f32
}

/// Pipe C4 level at 44.1, 96 and 192 kHz against 48 kHz, as mean power
/// over 128 note seeds at velocity 100 (192 kHz is informational). Noise-driven exciters vary by several
/// dB from seed to seed, so this is their expected level across rates.
#[test]
#[ignore]
fn print_seed_averaged_rate_levels() {
    let rows: Vec<String> = std::thread::scope(|scope| {
        let handles: Vec<_> = (1..=16)
                .map(|exciter| {
                    scope.spawn(move || {
                        let mean_power = |sample_rate: u32| {
                            let mut total = 0.0f64;
                            for start in 0..128u64 {
                                let mut voice = Voice::new();
                                voice.note_on(
                                    60,
                                    100.0,
                                    crate::dsp::ModalProfileId::Pipe,
                                    start * 7919,
                                    1.0,
                                    0.0,
                                    0.0,
                                    exciter,
                                );
                                let n = sample_rate as usize;
                                let out: Vec<f32> = (0..2 * n)
                                    .map(|i| {
                                        if i == n {
                                            voice.note_off();
                                        }
                                        voice.process_sample(sample_rate)
                                    })
                                    .collect();
                                total += (rms(&out) as f64).powi(2);
                            }
                            total / 128.0
                        };
                        let reference = mean_power(48_000);
                        let db = |sample_rate| 10.0 * (mean_power(sample_rate) / reference).log10();
                        format!(
                            "exciter {exciter:2}: 44.1 kHz {:+.2} dB, 96 kHz {:+.2} dB, 192 kHz {:+.2} dB",
                            db(44_100),
                            db(96_000),
                            db(192_000)
                        )
                    })
                })
                .collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });
    println!("{}", rows.join("\n"));
}

/// Mean power of Pipe C4 with `exciter` at `sample_rate`, over
/// velocities 40/70/100/127 and 32 note seeds each: one second held,
/// one released. (8 seeds left HeavyGrinding's mean scattered by up to
/// 2.7 dB; 64 put every velocity within 1.1 dB.)
fn expected_pipe_power(exciter: i32, sample_rate: u32) -> f64 {
    let mut total = 0.0f64;
    for velocity in [40.0f32, 70.0, 100.0, 127.0] {
        for seed in 0..32u64 {
            let mut voice = Voice::new();
            voice.note_on(
                60,
                velocity,
                crate::dsp::ModalProfileId::Pipe,
                seed * 7919,
                1.0,
                0.0,
                0.0,
                exciter,
            );
            let held = sample_rate as usize;
            let out: Vec<f32> = (0..2 * held)
                .map(|i| {
                    if i == held {
                        voice.note_off();
                    }
                    voice.process_sample(sample_rate)
                })
                .collect();
            total += (rms(&out) as f64).powi(2);
        }
    }
    total / 128.0
}

/// A Pipe C4 at Release Snap `snap`, held 0.5 s and released for 1 s.
fn render_with_snap(exciter: i32, snap: f32) -> (Voice, Vec<u32>) {
    let controls = VoiceControls {
        release_snap: snap,
        ..VoiceControls::default()
    };
    let mut voice = Voice::new();
    voice.note_on_with_controls(
        60,
        100.0,
        ModalProfileId::Pipe,
        0,
        1.0,
        0.0,
        0.0,
        exciter,
        controls,
    );
    let out = (0..72_000)
        .map(|i| {
            if i == 24_000 {
                voice.note_off();
            }
            voice.process_sample(48_000).to_bits()
        })
        .collect();
    (voice, out)
}

/// Release Snap acts on the friction exciters alone, and at 1 its code
/// never runs (`add-release-snap`).
#[test]
fn release_snap_acts_on_friction_notes_below_one() {
    for exciter in 1..=16 {
        let friction = crate::params::ExciterType::from_int(exciter).family()
            == crate::params::ExciterFamily::Friction;
        let (voice, at_one) = render_with_snap(exciter, 1.0);
        assert_eq!((voice.snap.slow, voice.snap.length), (0.0, 0), "{exciter}");
        let (_, at_zero) = render_with_snap(exciter, 0.0);
        assert_eq!(at_one != at_zero, friction, "exciter {exciter}");
        assert_eq!(
            at_one[..24_000],
            at_zero[..24_000],
            "exciter {exciter} held"
        );
    }
}

/// `bow-stick-slip` was declined: the shipped bow slides on held notes.
#[test]
fn the_default_bow_always_slides() {
    for profile in [
        ModalProfileId::TautCable,
        ModalProfileId::Pipe,
        ModalProfileId::IBeam,
        ModalProfileId::Plate,
    ] {
        for note in [36, 48, 60] {
            let mut voice = Voice::new();
            voice.note_on_with_controls(
                note,
                100.0,
                profile,
                0,
                1.0,
                0.0,
                0.0,
                crate::voice::ExciterType::Bow.to_int(),
                VoiceControls::default(),
            );
            let peak = (0..96_000)
                .map(|_| voice.process_sample(48_000).abs())
                .fold(0.0, f32::max);
            assert!(peak > 1e-3, "{profile:?} {note}: silent");
            assert_eq!(
                voice.bow_exciter.stuck_samples, 0,
                "{profile:?} {note}: the bow stuck"
            );
        }
    }
}

#[test]
fn every_exciter_has_the_same_level_at_any_sample_rate() {
    // The expected level, averaged over seeds and velocities: a single
    // note can't resolve 1.5 dB for a noise-driven exciter (its level
    // varies by several dB from the seed alone), and Bow's stick-slip
    // locks into a different regime at velocity 100 on 44.1 kHz only
    // (`resolve-exciter-tradeoffs` findings).
    let failures: Vec<String> = std::thread::scope(|scope| {
        let handles: Vec<_> = (1..=16)
            .map(|exciter| {
                scope.spawn(move || {
                    let reference = expected_pipe_power(exciter, 48_000);
                    [44_100, 96_000]
                        .into_iter()
                        .filter_map(|sample_rate| {
                            let power = expected_pipe_power(exciter, sample_rate);
                            let diff = 10.0 * (power / reference).log10();
                            (diff.abs() > 1.5 || !diff.is_finite()).then(|| {
                                format!("exciter {exciter} @ {sample_rate}: {diff:+.2} dB")
                            })
                        })
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        handles
            .into_iter()
            .flat_map(|h| h.join().unwrap())
            .collect()
    });
    assert!(
        failures.is_empty(),
        "level differs from 48 kHz:\n{}",
        failures.join("\n")
    );
}

#[test]
fn struck_attack_timing_does_not_depend_on_sample_rate() {
    // The attack's peak, within the first 20 ms: Drumstick's re-strikes
    // (from 22 ms at the default Restitution Bounciness) can ring the
    // pipe as loud as the first contact did, and which one wins is a
    // near-tie that moves with the sample rate (`fix-inert-controls`).
    // At the default Gesture Modifiers the first contact's own maxima
    // tie too (Drumstick's around 6 and 11 ms differ by 0.3 %), so this
    // runs at their neutral values, where the envelope is the one the
    // test was written for; `hit_attack_has_the_same_area_at_every_rate`
    // covers the modifiers across rates (`scope-gesture-modifiers`).
    let time_to_peak = |exciter: i32, sample_rate: u32| {
        let out = render_pipe_note_with(exciter, sample_rate, 0.5, 0.0, neutral_gestures());
        let attack = sample_rate as usize / 50;
        let peak = out[..attack]
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
            .map(|(i, _)| i)
            .unwrap();
        peak as f32 / sample_rate as f32
    };
    for exciter in [2, 3, 4, 5] {
        let reference = time_to_peak(exciter, 48_000);
        for sample_rate in [44_100, 96_000] {
            let t = time_to_peak(exciter, sample_rate);
            assert!(
                (t / reference - 1.0).abs() <= 0.1,
                "exciter {exciter} @ {sample_rate}: peak at {:.2} ms vs {:.2} ms",
                t * 1e3,
                reference * 1e3
            );
        }
    }
}

#[test]
fn struck_tail_ends_at_the_same_time_at_any_sample_rate() {
    let seconds_to_idle = |sample_rate: u32| {
        let mut voice = Voice::new();
        voice.note_on_with_controls(
            60,
            100.0,
            crate::dsp::ModalProfileId::Pipe,
            0,
            1.0,
            0.0,
            0.0,
            2,
            VoiceControls::default(),
        );
        let held = sample_rate as usize / 10;
        for _ in 0..held {
            voice.process_sample(sample_rate);
        }
        voice.note_off();
        let mut n = 0usize;
        while voice.is_rendering() && n < sample_rate as usize * 60 {
            voice.process_sample(sample_rate);
            n += 1;
        }
        n as f32 / sample_rate as f32
    };
    let reference = seconds_to_idle(48_000);
    for sample_rate in [44_100, 96_000] {
        let t = seconds_to_idle(sample_rate);
        assert!(
            (t / reference - 1.0).abs() <= 0.1,
            "tail @ {sample_rate}: {t:.2} s vs {reference:.2} s at 48 kHz"
        );
    }
}

/// Prints a 48 kHz render hash per exciter, run before and after
/// `fix-sample-rate-time-constants` to show 48 kHz output is unchanged.
/// Not asserted: libm differs between CI targets, so the hashes are
/// platform-specific.
#[test]
#[ignore]
fn print_48k_exciter_render_hashes() {
    for exciter in 1..=16 {
        let mut hash = 0xcbf2_9ce4_8422_2325_u64;
        for x in render_pipe_note(exciter, 48_000, 1.0, 1.0) {
            for byte in x.to_bits().to_le_bytes() {
                hash ^= byte as u64;
                hash = hash.wrapping_mul(0x0100_0000_01b3);
            }
        }
        println!("HASH exciter {exciter:2}: {hash:#018x}");
    }
}

// --- Overdrive (normalize-object-loudness) ---

const ALL_PROFILES: [ModalProfileId; 9] = [
    ModalProfileId::Pipe,
    ModalProfileId::Plate,
    ModalProfileId::Tank,
    ModalProfileId::Chain,
    ModalProfileId::IBeam,
    ModalProfileId::TautCable,
    ModalProfileId::CoilSpring,
    ModalProfileId::SheetMetal,
    ModalProfileId::IndustrialCog,
];

/// The largest value fed to the voice clamp for one note at velocity 127
/// with default controls: one second held, one second released, 48 kHz.
fn pre_clamp_peak(profile: ModalProfileId, exciter: i32, note: u8) -> f32 {
    sweep_note(profile, exciter, note).0
}

/// `pre_clamp_peak`, and the lowest gain the drive governor applied.
fn sweep_note(profile: ModalProfileId, exciter: i32, note: u8) -> (f32, f32) {
    let mut voice = Voice::new();
    voice.note_on_with_controls(
        note,
        127.0,
        profile,
        0,
        1.0,
        0.0,
        0.0,
        exciter,
        VoiceControls::default(),
    );
    let mut lowest_gain = 1.0f32;
    for i in 0..96_000 {
        if i == 48_000 {
            voice.note_off();
        }
        voice.process_sample(48_000);
        lowest_gain = lowest_gain.min(voice.governor_gain);
    }
    (voice.pre_clamp_peak, lowest_gain)
}

/// Pre-clamp peak of every exciter (index 1–16) on every object at
/// C2/C4/C6, velocity 127, default controls, in `ALL_PROFILES` × note
/// order. Computed once (one thread per exciter) and shared by the
/// level and overdrive tests.
fn sweep_table() -> &'static Vec<Vec<f32>> {
    static TABLE: std::sync::OnceLock<Vec<Vec<f32>>> = std::sync::OnceLock::new();
    TABLE.get_or_init(|| {
        std::thread::scope(|scope| {
            let handles: Vec<_> = (0..=16)
                .map(|exciter| {
                    scope.spawn(move || {
                        if exciter == 0 {
                            return Vec::new();
                        }
                        ALL_PROFILES
                            .iter()
                            .flat_map(|&profile| {
                                [36, 60, 84].map(|note| pre_clamp_peak(profile, exciter, note))
                            })
                            .collect()
                    })
                })
                .collect();
            handles.into_iter().map(|h| h.join().unwrap()).collect()
        })
    })
}

fn sweep_note_name(index: usize) -> String {
    format!("{:?} {}", ALL_PROFILES[index / 3], [36, 60, 84][index % 3])
}

#[test]
fn default_notes_do_not_overdrive_the_voice() {
    let mut failures = Vec::new();
    for exciter in 1..=16 {
        for (index, &peak) in sweep_table()[exciter].iter().enumerate() {
            if peak > 1.0 || !peak.is_finite() {
                failures.push(format!(
                    "exciter {exciter} {}: {peak:.2}",
                    sweep_note_name(index)
                ));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "pre-clamp peak over 1.0:\n{}",
        failures.join("\n")
    );
}

fn median(values: &[f32]) -> f32 {
    let mut sorted = values.to_vec();
    sorted.sort_by(f32::total_cmp);
    sorted[sorted.len() / 2]
}

#[test]
fn exciters_play_at_a_common_level() {
    let medians: Vec<f32> = (1..=16).map(|e| median(&sweep_table()[e])).collect();
    let common = median(&medians);
    let failures: Vec<String> = medians
        .iter()
        .enumerate()
        .filter_map(|(i, &m)| {
            let diff = 20.0 * (m / common).log10();
            (diff.abs() > 6.0 || !diff.is_finite())
                .then(|| format!("exciter {}: median {m:.4} ({diff:+.1} dB)", i + 1))
        })
        .collect();
    assert!(
        failures.is_empty(),
        "exciter medians more than 6 dB from the common {common:.4}:\n{}",
        failures.join("\n")
    );
}

/// (pre-clamp peak, output RMS) of one note at `drive` times the default
/// drive: velocity 127, 1 s held + 1 s released, 48 kHz.
fn note_at_drive(profile: ModalProfileId, exciter: i32, note: u8, drive: f32) -> (f32, f32) {
    let mut voice = Voice::new();
    voice.note_on_with_controls(
        note,
        127.0,
        profile,
        0,
        1.0,
        0.0,
        0.0,
        exciter,
        VoiceControls::default(),
    );
    voice.drive_scale = drive;
    let mut sum = 0.0f64;
    for i in 0..96_000 {
        if i == 48_000 {
            voice.note_off();
        }
        let y = voice.process_sample(48_000);
        sum += (y * y) as f64;
    }
    (voice.pre_clamp_peak, (sum / 96_000.0).sqrt() as f32)
}

/// Output RMS (dB) of a held Pneumatic Jet note: 1 s at 48 kHz.
fn jet_note_db(
    profile: ModalProfileId,
    velocity: f32,
    air_pressure: f32,
    turbulence_chaos: f32,
) -> f32 {
    let mut voice = Voice::new();
    let controls = VoiceControls {
        air_pressure,
        turbulence_chaos,
        ..VoiceControls::default()
    };
    voice.note_on_with_controls(60, velocity, profile, 0, 1.0, 0.0, 0.0, 13, controls);
    let mut sum = 0.0f64;
    for _ in 0..48_000 {
        let y = voice.process_sample(48_000);
        sum += (y * y) as f64;
    }
    10.0 * (sum / 48_000.0).max(1e-24).log10() as f32
}

/// Prints a hash and the RMS of each object's default Pneumatic Jet note
/// at velocities 100 and 127 (`fix-pneumatic-jet-saturation`, to compare
/// before and after).
#[test]
#[ignore]
fn print_jet_default_notes() {
    for profile in ALL_PROFILES {
        for velocity in [100.0, 127.0] {
            let mut voice = Voice::new();
            voice.note_on_with_controls(
                60,
                velocity,
                profile,
                0,
                1.0,
                0.0,
                0.0,
                13,
                VoiceControls::default(),
            );
            let (mut hash, mut sum) = (0xcbf2_9ce4_8422_2325_u64, 0.0f64);
            for _ in 0..48_000 {
                let y = voice.process_sample(48_000);
                hash = (hash ^ y.to_bits() as u64).wrapping_mul(0x0100_0000_01b3);
                sum += (y * y) as f64;
            }
            let db = 10.0 * (sum / 48_000.0).max(1e-24).log10();
            println!("JET {profile:?} v{velocity}: {hash:016x} {db:.2} dB");
        }
    }
}

/// `fix-pneumatic-jet-saturation`: playing harder never silences the
/// jet. Its saturation `v² − chaos·v³` turned over at `2/(3·chaos)` and
/// was cut to zero past `1/chaos`, so high Air Pressure or velocity went
/// silent. "Never silences": not below −120 dB and no more than 6 dB
/// under the velocity-64 note (as built, the worst is Pipe at −3.3 dB,
/// from the voice's dynamics, not the jet).
#[test]
fn harder_playing_never_silences_the_jet() {
    let mut failures = Vec::new();
    for profile in ALL_PROFILES {
        for air in [0.1, 1.1, 2.1] {
            for chaos in [0.0, 0.6, 2.0] {
                let soft = jet_note_db(profile, 64.0, air, chaos);
                let hard = jet_note_db(profile, 127.0, air, chaos);
                if hard < -120.0 || hard < soft - 6.0 {
                    failures.push(format!(
                        "{profile:?} air {air} chaos {chaos}: v64 {soft:.1} dB, v127 {hard:.1} dB"
                    ));
                }
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn excess_drive_is_reduced_not_clipped() {
    let mut failures = Vec::new();
    for exciter in 1..=16 {
        let (loudest, _) = sweep_table()[exciter]
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(b.1))
            .unwrap();
        let (profile, note) = (ALL_PROFILES[loudest / 3], [36u8, 60, 84][loudest % 3]);
        // Judged on the peak: a governor acting above a threshold can
        // only pull a driven note down to about that threshold, so a
        // note quieter than it at default drive ends up louder on
        // average while its peak stays bounded (`resolve-exciter-tradeoffs`).
        // The bound is 5 dB (was 3): since the Gesture Modifiers shape the
        // hit envelopes, a default hit sits further under the threshold
        // (Hand Strike on Chain +3.2 dB, Wire Brush on Coil Spring +4.9 dB;
        // maintainer, `scope-gesture-modifiers`).
        let (default_peak, _) = note_at_drive(profile, exciter as i32, note, 1.0);
        let (peak, _) = note_at_drive(profile, exciter as i32, note, 4.0);
        let diff = 20.0 * (peak / default_peak).log10();
        if peak > 1.0 || !peak.is_finite() || diff.abs() > 5.0 || !diff.is_finite() {
            failures.push(format!(
                "exciter {exciter} {}: peak {peak:.2}, {diff:+.1} dB vs default drive",
                sweep_note_name(loudest)
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "12 dB of extra drive:\n{}",
        failures.join("\n")
    );
}

#[test]
fn contact_is_stable_without_the_governor() {
    use crate::dsp::ResonatorCore;
    let failures: Vec<String> = std::thread::scope(|scope| {
        let handles: Vec<_> = (1..=16)
            .map(|exciter| {
                scope.spawn(move || {
                    let mut failures = Vec::new();
                    for profile in ALL_PROFILES {
                        for note in [36u8, 60, 84] {
                            let mut voice = Voice::new();
                            voice.note_on_with_controls(
                                note,
                                127.0,
                                profile,
                                0,
                                1.0,
                                0.0,
                                0.0,
                                exciter,
                                VoiceControls::default(),
                            );
                            voice.drive_scale = 4.0;
                            voice.governor_enabled = false;
                            voice.set_rate(48_000.0);
                            let mut peak = 0.0f32;
                            for i in 0..96_000 {
                                if i == 48_000 {
                                    voice.note_off();
                                }
                                let excitation = voice.process_exciter();
                                let y = voice.resonator.process_sample(excitation, 48_000);
                                peak = if y.is_finite() {
                                    peak.max(y.abs())
                                } else {
                                    f32::INFINITY
                                };
                            }
                            if peak.is_nan() || peak >= 100.0 {
                                failures.push(format!(
                                    "exciter {exciter} {profile:?} note {note}: {peak:.3e}"
                                ));
                            }
                        }
                    }
                    failures
                })
            })
            .collect();
        handles
            .into_iter()
            .flat_map(|h| h.join().unwrap())
            .collect()
    });
    assert!(
        failures.is_empty(),
        "diverged at 12 dB extra drive, governor off:\n{}",
        failures.join("\n")
    );
}

/// Median and worst pre-clamp peak per exciter over every object at
/// C2/C4/C6 (velocity 127, default controls), how many of those notes
/// engage the drive governor and by how much, and the drive level that
/// would put the median at `DRIVE_LEVEL_TARGET`. Used to set
/// `EXCITER_DRIVE_LEVEL` (`resolve-exciter-tradeoffs`).
#[test]
#[ignore]
fn print_exciter_overdrive() {
    const DRIVE_LEVEL_TARGET: f32 = 0.35;
    let rows: Vec<String> = std::thread::scope(|scope| {
        let handles: Vec<_> = (1..=16)
                .map(|exciter| {
                    scope.spawn(move || {
                        let mut notes: Vec<(f32, f32, String)> = Vec::new();
                        for profile in ALL_PROFILES {
                            for note in [36u8, 60, 84] {
                                let (peak, gain) = sweep_note(profile, exciter, note);
                                notes.push((peak, gain, format!("{profile:?} {note}")));
                            }
                        }
                        notes.sort_by(|a, b| a.0.total_cmp(&b.0));
                        let median = notes[notes.len() / 2].0;
                        let (worst, _, at) = notes.last().unwrap();
                        let engaged: Vec<f32> = notes
                            .iter()
                            .filter(|n| n.1 < 0.999)
                            .map(|n| 20.0 * n.1.log10())
                            .collect();
                        let deepest = engaged.iter().copied().fold(0.0f32, f32::min);
                        format!(
                            "OVERDRIVE exciter {exciter:2}: median {median:8.4}, worst {worst:8.3} ({at}), \
                             governor on {} notes (deepest {deepest:+.1} dB), level {:.4e}",
                            engaged.len(),
                            super::EXCITER_DRIVE_LEVEL[exciter as usize] * DRIVE_LEVEL_TARGET / median
                        )
                    })
                })
                .collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });
    println!("{}", rows.join("\n"));
}

// --- Mallet and grinder contact (stabilize-mallet-and-grinding-contact) ---

/// Pre-clamp peaks of `exciter` over every object at C2/C4/C6
/// (velocity 127, default controls), sorted.
fn sweep_peaks(exciter: i32) -> Vec<f32> {
    let mut peaks = sweep_table()[exciter as usize].clone();
    peaks.sort_by(f32::total_cmp);
    peaks
}

#[test]
fn mallet_and_grinder_play_at_a_struck_exciter_level() {
    let median = |peaks: &[f32]| peaks[peaks.len() / 2];
    let target = 0.5 * (median(&sweep_peaks(5)) + median(&sweep_peaks(6)));
    for exciter in [4, 10] {
        let peaks = sweep_peaks(exciter);
        let diff = 20.0 * (median(&peaks) / target).log10();
        let worst = *peaks.last().unwrap();
        assert!(
            worst <= 0.9,
            "exciter {exciter}: worst pre-clamp peak {worst:.3}"
        );
        // HeavyGrinding's steady, low-frequency force moves IndustrialCog
        // C2's low modes ~40x more than its median note, so a single
        // trim can't lift its median without overdriving that note. Its
        // level is left to the per-voice drive governor
        // (`resolve-exciter-tradeoffs`); only HardMallet is held to the
        // struck target here.
        if exciter == 10 {
            continue;
        }
        assert!(
            diff.abs() <= 6.0,
            "exciter {exciter}: median {:.4} is {diff:+.1} dB from the struck target {target:.4}",
            median(&peaks)
        );
    }
}

/// Largest |resonator output| for one note driven `drive` times harder
/// than default (velocity 127, 1 s held + 1 s released, 48 kHz).
fn resonator_peak_at_drive(profile: ModalProfileId, exciter: i32, note: u8, drive: f32) -> f32 {
    use crate::dsp::ResonatorCore;
    let mut voice = Voice::new();
    voice.note_on_with_controls(
        note,
        127.0,
        profile,
        0,
        1.0,
        0.0,
        0.0,
        exciter,
        VoiceControls::default(),
    );
    voice.drive_scale = drive;
    voice.set_rate(48_000.0);
    let mut peak = 0.0f32;
    for i in 0..96_000 {
        if i == 48_000 {
            voice.note_off();
        }
        let excitation = voice.process_exciter();
        let y = voice.resonator.process_sample(excitation, 48_000);
        if !y.is_finite() {
            return f32::INFINITY;
        }
        peak = peak.max(y.abs());
    }
    peak
}

#[test]
fn mallet_and_grinder_contact_is_stable_far_above_default_drive() {
    let mut failures = Vec::new();
    for exciter in [4, 10] {
        for profile in ALL_PROFILES {
            for note in [36, 60, 84] {
                let peak = resonator_peak_at_drive(profile, exciter, note, 16.0);
                if peak.is_nan() || peak >= 100.0 {
                    failures.push(format!(
                        "exciter {exciter} {profile:?} note {note}: {peak:.3e}"
                    ));
                }
            }
        }
    }
    assert!(
        failures.is_empty(),
        "diverged at 16x drive:\n{}",
        failures.join("\n")
    );
}

#[test]
fn strikes_come_to_rest() {
    use crate::dsp::ResonatorCore;
    for exciter in [4, 5] {
        let mut voice = Voice::new();
        voice.note_on_with_controls(
            60,
            100.0,
            ModalProfileId::Pipe,
            0,
            1.0,
            0.0,
            0.0,
            exciter,
            VoiceControls::default(),
        );
        voice.set_rate(48_000.0);
        let mut last_force_at = 0;
        for i in 0..96_000 {
            let excitation = voice.process_exciter();
            voice.resonator.process_sample(excitation, 48_000);
            if excitation != 0.0 {
                last_force_at = i;
            }
        }
        assert!(
            last_force_at < 24_000,
            "exciter {exciter} still applies force at {:.3} s",
            last_force_at as f32 / 48_000.0
        );
    }
}

// --- Global exciter controls (h06-wire-global-exciter-controls) ---

fn with_globals(pressure: f32, speed: f32, roughness: f32) -> VoiceControls {
    VoiceControls {
        exciter_pressure: pressure,
        exciter_speed: speed,
        exciter_roughness: roughness,
        ..VoiceControls::default()
    }
}

/// A rendered note: its output, pre-clamp peak and the lowest gain the
/// drive governor applied.
struct GlobalsRender {
    output: Vec<f32>,
    peak: f32,
    lowest_governor_gain: f32,
}

/// Render `note` on `profile` with `exciter` at `velocity`: one second
/// held, one released, 48 kHz. With `globals` off the voice ignores the
/// global Pressure, Speed and Roughness, as it did before they were
/// connected.
fn render_globals(
    profile: ModalProfileId,
    exciter: i32,
    note: u8,
    velocity: f32,
    controls: VoiceControls,
    globals: bool,
) -> GlobalsRender {
    let mut voice = Voice::new();
    voice.global_controls_enabled = globals;
    voice.note_on_with_controls(note, velocity, profile, 0, 1.0, 0.0, 0.0, exciter, controls);
    let mut lowest_governor_gain = 1.0f32;
    let output = (0..96_000)
        .map(|i| {
            if i == 48_000 {
                voice.note_off();
            }
            let y = voice.process_sample(48_000);
            lowest_governor_gain = lowest_governor_gain.min(voice.governor_gain);
            y
        })
        .collect();
    GlobalsRender {
        output,
        peak: voice.pre_clamp_peak,
        lowest_governor_gain,
    }
}

fn render_pipe_c4(exciter: i32, controls: VoiceControls) -> GlobalsRender {
    render_globals(ModalProfileId::Pipe, exciter, 60, 100.0, controls, true)
}

fn bits(xs: &[f32]) -> Vec<u32> {
    xs.iter().map(|x| x.to_bits()).collect()
}

#[test]
fn default_global_controls_are_bit_identical() {
    for exciter in 1..=16 {
        let render = |globals| {
            render_globals(
                ModalProfileId::Pipe,
                exciter,
                60,
                100.0,
                VoiceControls::default(),
                globals,
            )
            .output
        };
        assert!(
            bits(&render(true)) == bits(&render(false)),
            "exciter {exciter}: the default controls change the output"
        );
    }
}

#[test]
fn pressure_scales_the_exciter_force() {
    for exciter in [2, 1] {
        let renders: Vec<GlobalsRender> = [0.25, 0.5, 0.75]
            .iter()
            .map(|&p| render_pipe_c4(exciter, with_globals(p, 0.5, 0.3)))
            .collect();
        for pair in renders.windows(2) {
            let (lower, higher) = (&pair[0], &pair[1]);
            let rises = higher.peak > lower.peak * 1.1;
            let governed = higher.lowest_governor_gain < 1.0;
            assert!(
                rises || governed,
                "exciter {exciter}: peak {:.4} → {:.4} without the governor acting",
                lower.peak,
                higher.peak
            );
        }
    }
}

#[test]
fn pressure_automation_reaches_a_held_note() {
    // A Bow note held at Pressure 0.5; at 0.5 s Pressure moves to 0.1 in
    // one voice and is re-sent unchanged in the other. 50 ms later the
    // first must be quieter.
    let render = |pressure_after: f32| {
        let mut voice = Voice::new();
        voice.note_on_with_controls(
            60,
            100.0,
            ModalProfileId::Pipe,
            0,
            1.0,
            0.0,
            0.0,
            1,
            VoiceControls::default(),
        );
        (0..48_000)
            .map(|i| {
                if i == 24_000 {
                    voice.update_live_controls(
                        0.5,
                        0.5,
                        0.5,
                        1.0,
                        0.0,
                        0.0,
                        0.1,
                        0.3,
                        pressure_after,
                        48_000,
                    );
                }
                voice.process_sample(48_000)
            })
            .collect::<Vec<f32>>()
    };
    let unchanged = render(0.5);
    let lowered = render(0.1);
    // The 10 ms ending 50 ms after the change.
    let window = 24_000 + 1_920..24_000 + 2_400;
    let (before, after) = (rms(&unchanged[window.clone()]), rms(&lowered[window]));
    assert!(
        after < before * 0.9,
        "50 ms after Pressure 0.5 → 0.1: RMS {after:.4e}, unchanged {before:.4e}"
    );
}

#[test]
fn speed_changes_a_friction_exciter() {
    let slow = render_pipe_c4(1, with_globals(0.5, 0.25, 0.3));
    let fast = render_pipe_c4(1, with_globals(0.5, 0.75, 0.3));
    assert!(
        bits(&slow.output) != bits(&fast.output),
        "Bow: Speed 0.25 and 0.75 render the same"
    );
}

#[test]
fn roughness_changes_a_noisy_exciter() {
    let smooth = render_pipe_c4(10, with_globals(0.5, 0.5, 0.0));
    let rough = render_pipe_c4(10, with_globals(0.5, 0.5, 1.0));
    assert!(
        bits(&smooth.output) != bits(&rough.output),
        "HeavyGrinding: Roughness 0 and 1 render the same"
    );
}

#[test]
fn scaled_exciter_controls_stay_in_range() {
    use super::{apply_global_exciter_controls, global_control_ranges as r};
    use nih_plug::prelude::Param;
    let params = crate::params::CorrosionParams::default();
    type Field = fn(&VoiceControls) -> f32;
    let fields: [(&str, Field, (f32, f32), &nih_plug::prelude::FloatParam); 15] = [
        (
            "bow_speed",
            |c| c.bow_speed,
            r::BOW_SPEED,
            &params.bow_speed,
        ),
        (
            "spread_duration",
            |c| c.spread_duration,
            r::SPREAD_DURATION,
            &params.spread_duration,
        ),
        (
            "drop_envelope_spread",
            |c| c.drop_envelope_spread,
            r::DROP_ENVELOPE_SPREAD,
            &params.drop_envelope_spread,
        ),
        (
            "scrape_speed",
            |c| c.scrape_speed,
            r::SCRAPE_SPEED,
            &params.scrape_speed,
        ),
        (
            "grind_speed",
            |c| c.grind_speed,
            r::GRIND_SPEED,
            &params.grind_speed,
        ),
        (
            "drag_speed",
            |c| c.drag_speed,
            r::DRAG_SPEED,
            &params.drag_speed,
        ),
        (
            "pull_speed",
            |c| c.pull_speed,
            r::PULL_SPEED,
            &params.pull_speed,
        ),
        (
            "flow_rate",
            |c| c.flow_rate,
            r::FLOW_RATE,
            &params.flow_rate,
        ),
        (
            "rosin_grip",
            |c| c.rosin_grip,
            r::ROSIN_GRIP,
            &params.rosin_grip,
        ),
        (
            "amplitude_randomization",
            |c| c.amplitude_randomization,
            r::AMPLITUDE_RANDOMIZATION,
            &params.amplitude_randomization,
        ),
        (
            "internal_rattle",
            |c| c.internal_rattle,
            r::INTERNAL_RATTLE,
            &params.internal_rattle,
        ),
        (
            "surface_grit",
            |c| c.surface_grit,
            r::SURFACE_GRIT,
            &params.surface_grit,
        ),
        (
            "slip_stochasticity",
            |c| c.slip_stochasticity,
            r::SLIP_STOCHASTICITY,
            &params.slip_stochasticity,
        ),
        (
            "turbulence_chaos",
            |c| c.turbulence_chaos,
            r::TURBULENCE_CHAOS,
            &params.turbulence_chaos,
        ),
        (
            "mass_variance",
            |c| c.mass_variance,
            r::MASS_VARIANCE,
            &params.mass_variance,
        ),
    ];
    for (name, _, range, param) in &fields {
        let host = (param.preview_plain(0.0), param.preview_plain(1.0));
        assert_eq!(
            *range, host,
            "{name}: range differs from its host parameter"
        );
    }
    // Each field at its minimum, default and maximum, under every corner
    // of Speed and Roughness.
    for (name, get, (min, max), _) in &fields {
        for start in [*min, get(&VoiceControls::default()), *max] {
            for speed in [0.0, 1.0] {
                for roughness in [0.0, 1.0] {
                    let mut controls = with_globals(0.5, speed, roughness);
                    set_field(&mut controls, name, start);
                    let scaled = get(&apply_global_exciter_controls(controls));
                    assert!(
                        (*min..=*max).contains(&scaled),
                        "{name} from {start} at Speed {speed}, Roughness {roughness}: \
                             {scaled} outside {min}..={max}"
                    );
                }
            }
        }
    }
}

fn set_field(controls: &mut VoiceControls, name: &str, value: f32) {
    let field = match name {
        "bow_speed" => &mut controls.bow_speed,
        "spread_duration" => &mut controls.spread_duration,
        "drop_envelope_spread" => &mut controls.drop_envelope_spread,
        "scrape_speed" => &mut controls.scrape_speed,
        "grind_speed" => &mut controls.grind_speed,
        "drag_speed" => &mut controls.drag_speed,
        "pull_speed" => &mut controls.pull_speed,
        "flow_rate" => &mut controls.flow_rate,
        "rosin_grip" => &mut controls.rosin_grip,
        "amplitude_randomization" => &mut controls.amplitude_randomization,
        "internal_rattle" => &mut controls.internal_rattle,
        "surface_grit" => &mut controls.surface_grit,
        "slip_stochasticity" => &mut controls.slip_stochasticity,
        "turbulence_chaos" => &mut controls.turbulence_chaos,
        "mass_variance" => &mut controls.mass_variance,
        _ => unreachable!("{name}"),
    };
    *field = value;
}

#[test]
fn maximum_global_controls_do_not_overdrive_the_voice() {
    let failures: Vec<String> = std::thread::scope(|scope| {
        let handles: Vec<_> = (1..=16)
            .map(|exciter| {
                scope.spawn(move || {
                    let mut failures = Vec::new();
                    for (index, &profile) in ALL_PROFILES.iter().enumerate() {
                        for (n, note) in [36u8, 60, 84].into_iter().enumerate() {
                            let peak = render_globals(
                                profile,
                                exciter,
                                note,
                                127.0,
                                with_globals(1.0, 1.0, 1.0),
                                true,
                            )
                            .peak;
                            if peak > 1.0 || !peak.is_finite() {
                                failures.push(format!(
                                    "exciter {exciter} {}: {peak:.3}",
                                    sweep_note_name(index * 3 + n)
                                ));
                            }
                        }
                    }
                    failures
                })
            })
            .collect();
        handles
            .into_iter()
            .flat_map(|h| h.join().unwrap())
            .collect()
    });
    assert!(
        failures.is_empty(),
        "pre-clamp peak over 1.0 at Pressure, Speed and Roughness 1:\n{}",
        failures.join("\n")
    );
}

// --- Unsoundable modes (h11-prune-unsoundable-modes) ---

/// RMS of a HandStrike note at velocity 100 (one second held, one
/// released, 48 kHz), and how many modes its bank holds.
fn strike_rms(
    profile: ModalProfileId,
    note: u8,
    size: f32,
    mode_count_scale: f32,
    prune: bool,
) -> (f32, usize) {
    let mut voice = Voice::new();
    voice.resonator.prune_enabled = prune;
    voice.note_on_with_controls(
        note,
        100.0,
        profile,
        0,
        size,
        0.0,
        0.0,
        2,
        VoiceControls {
            mode_count_scale,
            ..VoiceControls::default()
        },
    );
    let modes = voice.resonator.modes.len();
    let output: Vec<f32> = (0..96_000)
        .map(|i| {
            if i == 48_000 {
                voice.note_off();
            }
            voice.process_sample(48_000)
        })
        .collect();
    (rms(&output), modes)
}

#[test]
fn pruning_does_not_change_how_loud_notes_are() {
    let mut failures = Vec::new();
    let mut pruned_any = false;
    let mut largest = (0.0f32, String::new());
    for profile in ALL_PROFILES {
        for note in [36u8, 60, 84] {
            for size in [1.0, 0.05] {
                let (full, full_modes) = strike_rms(profile, note, size, 2.0, false);
                let (kept, kept_modes) = strike_rms(profile, note, size, 2.0, true);
                pruned_any |= kept_modes < full_modes;
                // A note pitched above the band (C6 at the smallest
                // size is about 21 kHz) is silent with the full bank
                // too; it must stay silent.
                if full < 1e-7 {
                    if kept >= 1e-7 {
                        failures.push(format!(
                            "{profile:?} note {note} size {size}: silent bank now sounds"
                        ));
                    }
                    continue;
                }
                let diff = 20.0 * (kept / full).log10();
                if diff.abs() > largest.0.abs() {
                    largest = (
                            diff,
                            format!("{profile:?} note {note} size {size}, {kept_modes} of {full_modes} kept"),
                        );
                }
                if diff.abs() > 0.5 || !diff.is_finite() {
                    failures.push(format!(
                        "{profile:?} note {note} size {size}: {diff:+.2} dB \
                             ({kept_modes} of {full_modes} modes kept)"
                    ));
                }
            }
        }
    }
    println!(
        "PRUNE LEVEL largest change {:+.3} dB: {}",
        largest.0, largest.1
    );
    assert!(pruned_any, "no bank lost a mode, so nothing was compared");
    assert!(
        failures.is_empty(),
        "pruned vs full bank, HandStrike at velocity 100, Render:\n{}",
        failures.join("\n")
    );
}

// --- Strike position (h09-route-envelope-to-strike-position) ---

/// A held Bow note on Pipe C4 at velocity 127, peak level 1: per sample,
/// (effective strike position, envelope offset, output) over `seconds`.
fn strike_track(controls: VoiceControls, seconds: f32) -> Vec<(f32, f32, f32)> {
    let mut voice = Voice::new();
    voice.note_on_with_controls(
        60,
        127.0,
        ModalProfileId::Pipe,
        0,
        1.0,
        0.0,
        0.0,
        1,
        VoiceControls {
            velocity_to_peak: 1.0,
            ..controls
        },
    );
    (0..(seconds * 48_000.0) as usize)
        .map(|_| {
            let y = voice.process_sample(48_000);
            (
                voice.resonator.effective_strike_position(),
                voice.resonator.strike_envelope_offset(),
                y,
            )
        })
        .collect()
}

/// A held Bow note on Pipe C4 in Render quality (the largest bank)
/// with `controls`, the weights' recurrence on or off.
fn render_quality_voice(controls: VoiceControls, recurrence: bool) -> Voice {
    let mut voice = Voice::new();
    voice.note_on_with_controls(
        60,
        127.0,
        ModalProfileId::Pipe,
        0,
        1.0,
        0.0,
        0.0,
        1,
        VoiceControls {
            mode_count_scale: 2.0,
            ..controls
        },
    );
    voice.resonator.set_weight_recurrence(recurrence);
    voice
}

fn wandering() -> VoiceControls {
    VoiceControls {
        // The full range: a depth of 0.5.
        position_wander: 1.0,
        position_wander_rate: 5.0,
        ..VoiceControls::default()
    }
}

/// Spec "Wandering weights stay accurate": every mode's weight within
/// 1e-5 of `sin(n·π·p)` in double precision, at every sample of two
/// seconds of a 5 Hz wander over the whole string (the fundamental's
/// lock minimum applied as the voice applies it).
#[test]
fn wandering_weights_stay_accurate() {
    let anchor = wandering().fundamental_anchor;
    let mut voice = render_quality_voice(wandering(), true);
    let modes = voice.resonator.strike_weights().len();
    // Pipe's bank is small (9 modes in Render); the bus test
    // `moving_weights_are_accurate_at_the_largest_bank` covers 96.
    assert!(modes >= 9, "Render Pipe holds {modes} modes");
    let (mut worst, mut low, mut high) = (0.0f64, 1.0f32, 0.0f32);
    for _ in 0..96_000 {
        voice.process_sample(48_000);
        let p = voice.resonator.effective_strike_position();
        (low, high) = (low.min(p), high.max(p));
        for (i, &w) in voice.resonator.strike_weights().iter().enumerate() {
            let mut expected = ((i + 1) as f64 * std::f64::consts::PI * f64::from(p)).sin();
            if i == 0 && anchor > 0.0 {
                expected = expected.max(f64::from(anchor));
            }
            worst = worst.max((f64::from(w) - expected).abs());
        }
    }
    assert!(
        low < 0.05 && high > 0.95,
        "the wander covered {low}..{high}"
    );
    assert!(
        worst <= 1e-5,
        "worst weight error {worst:.2e} over {modes} modes"
    );
}

/// Spec "Still position is unchanged": with no wander and no Position
/// Envelope the output is bit-identical to the old weights.
#[test]
fn still_position_weights_are_bit_identical() {
    let render = |recurrence: bool| {
        let mut voice = render_quality_voice(VoiceControls::default(), recurrence);
        (0..48_000)
            .map(|_| voice.process_sample(48_000).to_bits())
            .collect::<Vec<_>>()
    };
    assert_eq!(render(true), render(false));
}

/// Spec "Wandering output barely moves": against the old weights, the
/// difference stays 80 dB under the note.
#[test]
fn wandering_output_barely_moves() {
    let render = |recurrence: bool| {
        let mut voice = render_quality_voice(wandering(), recurrence);
        (0..96_000)
            .map(|_| voice.process_sample(48_000))
            .collect::<Vec<_>>()
    };
    let (new, old) = (render(true), render(false));
    let rms = |xs: &mut dyn Iterator<Item = f32>| {
        let (sum, n) = xs.fold((0.0f64, 0usize), |(s, n), x| {
            (s + f64::from(x).powi(2), n + 1)
        });
        (sum / n as f64).sqrt()
    };
    let level = rms(&mut old.iter().copied());
    let diff = rms(&mut new.iter().zip(&old).map(|(a, b)| a - b));
    let db = 20.0 * (diff.max(1e-30) / level).log10();
    assert!(db <= -80.0, "difference {db:.1} dB under the note");
}

#[test]
fn force_envelope_moves_the_strike_position() {
    let track = strike_track(
        VoiceControls {
            strike_position: 0.2,
            position_envelope: 1.0,
            position_wander: 0.0,
            ..VoiceControls::default()
        },
        1.0,
    );
    for (i, &(position, offset, _)) in track.iter().enumerate() {
        let expected = (0.2 + offset).clamp(0.0, 1.0);
        assert!(
            (position - expected).abs() < 1e-6,
            "sample {i}: position {position}, expected 0.2 + {offset}"
        );
    }
    let (low, high) = track.iter().fold((1.0f32, 0.0f32), |(lo, hi), &(p, _, _)| {
        (lo.min(p), hi.max(p))
    });
    assert!(low < 0.21, "the position starts at {low}, not 0.2");
    assert!(
        (high - 0.7).abs() < 0.01,
        "at the envelope's peak the position is {high}, not 0.7"
    );
}

#[test]
fn position_envelope_is_audible_without_wander() {
    let render = |amount: f32| {
        strike_track(
            VoiceControls {
                strike_position: 0.2,
                position_envelope: amount,
                position_wander: 0.0,
                ..VoiceControls::default()
            },
            1.0,
        )
        .into_iter()
        .map(|(_, _, y)| y.to_bits())
        .collect::<Vec<u32>>()
    };
    assert!(
        render(0.0) != render(1.0),
        "Position Envelope 0 and 1 render the same at Wander 0"
    );
}

#[test]
fn zero_position_envelope_leaves_the_position_alone() {
    // At Position Envelope 0 the envelope offset is exactly 0 on every
    // sample. The effective position is `clamp(base + offset + wander)`,
    // and `base + 0.0` is `base` bit for bit, so the position and the
    // output are what they were before the routing existed
    // (`h09-route-envelope-to-strike-position`, "Zero is neutral").
    // Checked for every envelope family, with and without wander, and
    // after Position Envelope is automated up and back to 0 on a held
    // note (the offset must be cleared, not left at its last value).
    for exciter in [1, 2, 13] {
        for wander in [0.0, 0.3] {
            let mut voice = Voice::new();
            voice.note_on_with_controls(
                60,
                127.0,
                ModalProfileId::Pipe,
                0,
                1.0,
                0.0,
                0.0,
                exciter,
                VoiceControls {
                    strike_position: 0.3,
                    position_wander: wander,
                    position_envelope: 0.0,
                    ..VoiceControls::default()
                },
            );
            let live = |voice: &mut Voice, amount: f32| {
                voice.update_live_controls(
                    0.5, 0.5, 0.3, 1.0, wander, amount, 0.1, 0.3, 0.5, 48_000,
                );
            };
            for i in 0..48_000 {
                if i == 12_000 {
                    live(&mut voice, 1.0);
                    voice.process_sample(48_000);
                    assert!(voice.resonator.strike_envelope_offset() > 0.0);
                    live(&mut voice, 0.0);
                }
                voice.process_sample(48_000);
                assert_eq!(
                    voice.resonator.strike_envelope_offset().to_bits(),
                    0.0f32.to_bits(),
                    "exciter {exciter}, wander {wander}, sample {i}"
                );
            }
        }
    }
}

#[test]
fn wander_period_follows_wander_rate() {
    // Wander 0.2 around 0.25 at 2 Hz: the wander component (position
    // minus base and envelope offset) crosses zero upward every 0.5 s,
    // with Position Envelope 0 and 1. The range stays inside 0..1, so no
    // clamp distorts it.
    for amount in [0.0, 1.0] {
        let track = strike_track(
            VoiceControls {
                strike_position: 0.25,
                position_wander: 0.2,
                position_wander_rate: 2.0,
                position_envelope: amount,
                ..VoiceControls::default()
            },
            2.0,
        );
        let wander: Vec<f32> = track.iter().map(|&(p, o, _)| p - 0.25 - o).collect();
        let rises: Vec<usize> = (1..wander.len())
            .filter(|&i| wander[i - 1] < 0.0 && wander[i] >= 0.0)
            .collect();
        assert!(rises.len() >= 3, "amount {amount}: {} rises", rises.len());
        for pair in rises.windows(2) {
            let period = (pair[1] - pair[0]) as f32 / 48_000.0;
            assert!(
                (period - 0.5).abs() < 0.002,
                "Position Envelope {amount}: wander period {period:.4} s, expected 0.5 s"
            );
        }
    }
}
