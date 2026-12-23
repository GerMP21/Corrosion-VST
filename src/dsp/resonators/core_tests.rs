
use super::*;
use crate::dsp::ModalProfileId;

const PROFILES: [ModalProfileId; 9] = [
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
/// QualityMode Eco / Normal / High / Render mode-count scales.
const QUALITY_SCALES: [f32; 4] = [0.5, 1.0, 1.5, 2.0];
const DAMAGE: [f32; 3] = [0.0, 0.5, 1.0];
const FIXTURE: &str = include_str!("../../../tests/fixtures/mode_bank_hashes.txt");

/// Builds a note-on bank the way `Voice::note_on_with_controls` does,
/// with every transform engaged so they all reach the fingerprint.
fn note_on_bank(profile: ModalProfileId, scale: f32, damage: f32) -> ModalResonator {
    ModalResonator::with_algorithm_controls_and_note(
        profile,
        crate::dsp::SizeScale::new(1.2),
        crate::dsp::RustAmount::new(0.4),
        crate::dsp::DamageAmount::new(damage),
        crate::dsp::ThicknessAmount::new(0.3),
        crate::dsp::HeatAmount::new(0.2),
        crate::dsp::SludgeAmount::new(0.1),
        261.63,
        0.45,
        0.6,
        CharacterParams::default(),
        scale,
    )
}

/// FNV-1a over the mode count and every mode's spec and base values.
fn bank_hash(resonator: &ModalResonator) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    let mut feed = |bits: u32| {
        for byte in bits.to_le_bytes() {
            hash ^= byte as u64;
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
    };
    feed(resonator.modes.len() as u32);
    for mode in &resonator.modes {
        for value in [
            mode.spec.frequency_hz,
            mode.spec.decay_seconds,
            mode.spec.gain,
            mode.base_frequency_hz,
            mode.base_decay_seconds,
            mode.base_gain,
        ] {
            feed(value.to_bits());
        }
    }
    hash
}

fn current_fingerprints() -> Vec<String> {
    let mut lines = Vec::new();
    for profile in PROFILES {
        for scale in QUALITY_SCALES {
            for damage in DAMAGE {
                let bank = note_on_bank(profile, scale, damage);
                lines.push(format!(
                    "{profile:?} scale={scale} damage={damage} modes={} {:#018x}",
                    bank.modes.len(),
                    bank_hash(&bank)
                ));
            }
        }
    }
    lines
}

/// `MAX_MODES` must cover every bank a note-on can build. The transform
/// truncates at `MAX_MODES`, so checking the final bank would pass
/// vacuously; check the generator's raw count and the untruncated
/// damage expansion instead.
#[test]
fn note_on_banks_fit_max_modes() {
    let extremes = [0.0, 1.0, 2.0];
    let mut raw = Vec::new();
    for profile in PROFILES {
        for scale in [0.25, 0.5, 1.0, 1.5, 2.0, 4.0, 100.0] {
            for value in extremes {
                let character = CharacterParams {
                    pipe_diameter: value,
                    plate_aspect: value,
                    plate_stiffness: value,
                    tank_volume: value,
                    tank_cavity_mix: value,
                    chain_link_mass: value,
                    chain_instability: value,
                    beam_shear: value,
                    cable_braid: value,
                    cable_tension_drop: value,
                    spring_dispersion: value,
                    spring_slosh: value,
                    sheet_thinness: value,
                    cog_dissonance: value,
                };
                ModalResonator::generate_algorithm_modes_into(
                    profile,
                    crate::dsp::SizeScale::new(1.0),
                    261.63,
                    character,
                    scale,
                    &mut raw,
                );
                let name = format!("{profile:?} scale={scale} character={value}");
                assert!(
                    raw.len() <= MAX_RAW_MODES,
                    "{name}: {} raw modes > {MAX_RAW_MODES}",
                    raw.len()
                );
                let mode_count = raw.len().max(1);
                let damaged: usize = raw
                    .iter()
                    .enumerate()
                    .map(|(index, mode)| {
                        mode.damaged(crate::dsp::DamageAmount::new(10.0), index, mode_count)
                            .count()
                    })
                    .sum();
                assert!(
                    damaged <= MAX_MODES,
                    "{name}: {damaged} damaged modes > MAX_MODES {MAX_MODES}"
                );
            }
        }
    }
}

#[test]
fn rebuilding_a_reused_resonator_matches_a_fresh_one() {
    // One long-lived resonator, rebuilt for every case in turn (growing
    // and shrinking the bank), must match a freshly built bank exactly.
    let mut reused = ModalResonator::with_profile(ModalProfileId::Pipe);
    for profile in PROFILES {
        for scale in QUALITY_SCALES {
            for damage in DAMAGE {
                reused.rebuild_in_place(
                    profile,
                    crate::dsp::SizeScale::new(1.2),
                    crate::dsp::RustAmount::new(0.4),
                    crate::dsp::DamageAmount::new(damage),
                    crate::dsp::ThicknessAmount::new(0.3),
                    crate::dsp::HeatAmount::new(0.2),
                    crate::dsp::SludgeAmount::new(0.1),
                    261.63,
                    0.45,
                    0.6,
                    CharacterParams::default(),
                    scale,
                    48_000,
                );
                let fresh = note_on_bank(profile, scale, damage);
                assert_eq!(
                    bank_hash(&reused),
                    bank_hash(&fresh),
                    "{profile:?} scale={scale} damage={damage}"
                );
                assert_eq!(
                    reused.interaction_bus.mode_coefficients,
                    fresh.interaction_bus.mode_coefficients
                );
            }
        }
    }
}

/// Note-on mode banks must not change when allocation is removed from the
/// note-on path (review C3). The fixture was captured from the allocating
/// implementation; regenerate it only for an intended sound change with
/// `CORROSION_UPDATE_GOLDEN=1 cargo test mode_banks_match_golden`.
/// Re-captured for `normalize-object-loudness`, which scales every bank's
/// gains to one strike level at note-on (the mode frequencies and decays
/// are unchanged).
/// Re-captured again for `resolve-exciter-tradeoffs`: the note-on level
/// estimate uses the modes' true `b0/ω` amplitude and the top-of-band
/// fade, so the normalized gains moved slightly.
/// Re-captured for `h11-prune-unsoundable-modes`: note-on drops modes at
/// or above 80 kHz or with a decay under 0.1 ms. Only the three Pipe
/// Render cases lose modes (24 → 18, 24 → 18, 12 → 9); the other 105
/// cases are unchanged.
/// Re-captured for `fix-rust-damage-heat-response`: Rust divides decays
/// and high-mode gains instead of multiplying by factors that reached
/// zero, Damage saturates, and Heat tilts the spectrum. Every case
/// builds its bank with Rust 0.4 and Heat 0.2, so all 108 cases change;
/// the mode counts are unchanged.
///
/// Linux only: the banks come from the platform's libm (trigonometry,
/// `exp`, `powf`), and macOS rounds differently (`extend-ci-windows-
/// linux-macos`, CI 2026-11-10). gnu and musl agree.
#[test]
#[cfg_attr(
    not(target_os = "linux"),
    ignore = "bank hashes depend on the platform libm; checked on Linux"
)]
fn mode_banks_match_golden_fixture() {
    let current = current_fingerprints();
    if std::env::var_os("CORROSION_UPDATE_GOLDEN").is_some() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/mode_bank_hashes.txt"
        );
        std::fs::write(path, current.join("\n") + "\n").expect("write fixture");
        return;
    }
    let golden: Vec<&str> = FIXTURE.lines().collect();
    assert_eq!(golden.len(), current.len(), "fixture case count changed");
    for (expected, actual) in golden.iter().zip(&current) {
        assert_eq!(*expected, actual.as_str());
    }
}

// --- Sample-rate-independent level (fix-resonator-sample-rate-gain) ---

const LEVEL_PROFILES: [ModalProfileId; 4] = [
    ModalProfileId::Tank,
    ModalProfileId::Pipe,
    ModalProfileId::Plate,
    ModalProfileId::IndustrialCog,
];

fn c4_bank(profile: ModalProfileId) -> ModalResonator {
    ModalResonator::with_algorithm_controls_and_note(
        profile,
        crate::dsp::SizeScale::new(1.0),
        crate::dsp::RustAmount::new(0.0),
        crate::dsp::DamageAmount::new(0.0),
        crate::dsp::ThicknessAmount::new(0.0),
        crate::dsp::HeatAmount::new(0.0),
        crate::dsp::SludgeAmount::new(0.0),
        261.63,
        0.5,
        0.5,
        CharacterParams::default(),
        1.0,
    )
}

/// Peak output of a 1 ms unit force pulse, over one second.
fn pulse_peak(profile: ModalProfileId, sample_rate: u32) -> f32 {
    let mut bank = c4_bank(profile);
    let pulse = (sample_rate as f32 * 0.001).round() as usize;
    (0..sample_rate as usize)
        .map(|i| {
            bank.process_sample(if i < pulse { 1.0 } else { 0.0 }, sample_rate)
                .abs()
        })
        .fold(0.0, f32::max)
}

/// RMS over the second half of a one-second sine drive at the bank's
/// lowest mode, at the frequency its f32 coefficients actually resonate
/// at for this sample rate, so the test measures gain, not tuning.
fn sine_rms(profile: ModalProfileId, sample_rate: u32) -> f32 {
    let mut bank = c4_bank(profile);
    let lowest = bank
        .modes
        .iter()
        .min_by(|a, b| a.spec.frequency_hz.total_cmp(&b.spec.frequency_hz))
        .map(|m| m.spec)
        .unwrap();
    let c = CoupledCoefficients::for_mode(lowest, sample_rate);
    let omega = (c.pole_im as f64).atan2(c.pole_re as f64);
    let f = (omega * sample_rate as f64 / std::f64::consts::TAU) as f32;
    let n = sample_rate as usize;
    let sum: f64 = (0..n)
        .map(|i| {
            let x = 0.01 * (std::f32::consts::TAU * f * i as f32 / sample_rate as f32).sin();
            let y = bank.process_sample(x, sample_rate);
            if i >= n / 2 {
                (y * y) as f64
            } else {
                0.0
            }
        })
        .sum();
    (sum / (n / 2) as f64).sqrt() as f32
}

fn db(ratio: f32) -> f32 {
    20.0 * ratio.log10()
}

#[test]
fn short_strike_level_does_not_depend_on_sample_rate() {
    for profile in LEVEL_PROFILES {
        let reference = pulse_peak(profile, 48_000);
        for sample_rate in [44_100, 96_000, 192_000] {
            let diff = db(pulse_peak(profile, sample_rate) / reference);
            assert!(
                diff.abs() <= 0.5,
                "{profile:?} at {sample_rate} Hz: {diff:+.2} dB vs 48 kHz"
            );
        }
    }
}

/// Includes 192 kHz since `normalize-object-loudness` moved the modes to
/// the coupled form. In the direct form, f32 rounding (a1 ≈ −2, a2 ≈ 1)
/// cost Tank's low, long-ringing 87 Hz cavity about 1.5 dB at 192 kHz.
#[test]
fn sustained_level_does_not_depend_on_sample_rate() {
    for profile in LEVEL_PROFILES {
        let reference = sine_rms(profile, 48_000);
        for sample_rate in [44_100, 96_000, 192_000] {
            let diff = db(sine_rms(profile, sample_rate) / reference);
            assert!(
                diff.abs() <= 0.5,
                "{profile:?} at {sample_rate} Hz: {diff:+.2} dB vs 48 kHz"
            );
        }
    }
}

/// 48 kHz output must not change (fix-resonator-sample-rate-gain). Only
/// the input gain picked up a sample-rate factor, so it is enough that
/// `b0` equals the mode gain exactly at 48 kHz, for every mode of every
/// object. (A render hash would also prove it, but libm differs between
/// the musl and glibc targets CI runs, so a hash isn't portable.)
#[test]
fn input_gain_is_unchanged_at_48k() {
    for profile in PROFILES {
        for mode in &c4_bank(profile).modes {
            let c = ResonatorCoefficients::for_mode(mode.spec, 48_000);
            assert_eq!(c.b0.to_bits(), mode.spec.gain.to_bits(), "{profile:?}");
        }
    }
}

// --- Loudness across objects, pitch, quality and damage
// (normalize-object-loudness) ---

fn level_bank(profile: ModalProfileId, note_hz: f32, scale: f32, damage: f32) -> ModalResonator {
    ModalResonator::with_algorithm_controls_and_note(
        profile,
        crate::dsp::SizeScale::new(1.0),
        crate::dsp::RustAmount::new(0.0),
        crate::dsp::DamageAmount::new(damage),
        crate::dsp::ThicknessAmount::new(0.0),
        crate::dsp::HeatAmount::new(0.0),
        crate::dsp::SludgeAmount::new(0.0),
        note_hz,
        0.5,
        0.5,
        CharacterParams::default(),
        scale,
    )
}

/// Peak of a bank's response to a one-sample unit impulse at 48 kHz,
/// over 1 s. (A 1 ms pulse would itself filter the strike: it nearly
/// cancels any mode near 1 kHz, the C6 fundamental.)
fn strike_peak(mut bank: ModalResonator) -> f32 {
    (0..48_000)
        .map(|i| {
            bank.process_sample(if i == 0 { 1.0 } else { 0.0 }, 48_000)
                .abs()
        })
        .fold(0.0, f32::max)
}

const C2: f32 = 65.41;
const C4: f32 = 261.63;
const C6: f32 = 1046.5;

#[test]
fn loudness_does_not_depend_on_pitch() {
    let mut failures = Vec::new();
    for profile in PROFILES {
        let c4 = strike_peak(level_bank(profile, C4, 1.0, 0.0));
        for (name, hz) in [("C2", C2), ("C6", C6)] {
            let diff = db(strike_peak(level_bank(profile, hz, 1.0, 0.0)) / c4);
            if diff.abs() > 3.0 || !diff.is_finite() {
                failures.push(format!("{profile:?} {name}: {diff:+.2} dB vs C4"));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn objects_are_comparably_loud() {
    let peaks: Vec<(ModalProfileId, f32)> = PROFILES
        .iter()
        .map(|&p| (p, strike_peak(level_bank(p, C4, 1.0, 0.0))))
        .collect();
    let (loud, max) = peaks
        .iter()
        .copied()
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .unwrap();
    let (quiet, min) = peaks
        .iter()
        .copied()
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .unwrap();
    let spread = db(max / min);
    assert!(
        spread <= 6.0,
        "{loud:?} {max:.3} vs {quiet:?} {min:.3}: {spread:.2} dB spread\n{peaks:?}"
    );
}

#[test]
fn quality_mode_and_damage_do_not_change_loudness() {
    let mut failures = Vec::new();
    for profile in PROFILES {
        let eco = strike_peak(level_bank(profile, C4, 0.5, 0.0));
        let render = strike_peak(level_bank(profile, C4, 2.0, 0.0));
        let diff = db(render / eco);
        if diff.abs() > 2.0 || !diff.is_finite() {
            failures.push(format!("{profile:?} Render vs Eco: {diff:+.2} dB"));
        }
        let clean = strike_peak(level_bank(profile, C4, 1.0, 0.0));
        let damaged = strike_peak(level_bank(profile, C4, 1.0, 1.0));
        let diff = db(damaged / clean);
        if diff.abs() > 2.0 || !diff.is_finite() {
            failures.push(format!("{profile:?} damage 1 vs 0: {diff:+.2} dB"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

// --- Contact prediction (stabilize-mallet-and-grinding-contact) ---

/// The displacement `contact_prediction` predicts for a force matches
/// what the next `process_sample` produces with that force, for a
/// coupled and an uncoupled strike position, on a static and a dynamic
/// (sheet-warp) object.
#[test]
fn contact_prediction_matches_the_next_sample() {
    for profile in [ModalProfileId::Pipe, ModalProfileId::SheetMetal] {
        for (position, coupling) in [(0.5, 1.0), (0.3, 0.6), (0.5, 0.0)] {
            let mut bank = level_bank(profile, C4, 1.0, 0.0);
            bank.set_interaction_params(position, coupling, 0.0, 0.0, 0.0, 48_000.0);
            for n in 0..2_000 {
                let force = if n < 48 {
                    0.3
                } else {
                    ((n as f32) * 0.37).sin() * 0.01
                };
                let prediction = bank.contact_prediction(48_000);
                bank.process_sample(force, 48_000);
                let actual = bank.get_displacement();
                let predicted = prediction.displacement(force);
                // f32 rounding: the two paths sum the same terms in a different order.
                let tolerance = 1e-4 * actual.abs().max(1e-3);
                assert!(
                        (predicted - actual).abs() <= tolerance,
                        "{profile:?} position {position} coupling {coupling} sample {n}: predicted {predicted} actual {actual}"
                    );
            }
        }
    }
}

/// Calling `contact_prediction` before `process_sample` doesn't change
/// the output: the per-sample preparation still runs exactly once.
#[test]
fn contact_prediction_does_not_change_the_output() {
    for profile in [
        ModalProfileId::Pipe,
        ModalProfileId::TautCable,
        ModalProfileId::SheetMetal,
    ] {
        let mut plain = level_bank(profile, C4, 1.0, 0.0);
        let mut predicted = level_bank(profile, C4, 1.0, 0.0);
        for bank in [&mut plain, &mut predicted] {
            bank.set_interaction_params(0.4, 0.8, 0.3, 2.55, 0.0, 48_000.0);
        }
        for n in 0..4_000 {
            let force = if n < 48 { 0.5 } else { 0.0 };
            let _ = predicted.contact_prediction(48_000);
            let a = plain.process_sample(force, 48_000);
            let b = predicted.process_sample(force, 48_000);
            assert_eq!(a.to_bits(), b.to_bits(), "{profile:?} sample {n}");
        }
    }
}

// --- Top of the band (resolve-exciter-tradeoffs) ---

/// A resonator holding one mode, with uncoupled (unit) strike weights.
fn single_mode_bank(frequency_hz: f32) -> ModalResonator {
    let mut bank = ModalResonator::default();
    bank.modes.clear();
    bank.modes
        .push(SecondOrderMode::new(crate::dsp::ModalModeSpec::new(
            frequency_hz,
            0.5,
            1.0,
        )));
    bank.interaction_bus.reset(1);
    bank.set_interaction_params(0.5, 0.0, 0.0, 0.0, 0.0, 48_000.0);
    bank
}

#[test]
fn ring_bound_rises_by_at_most_per_force() {
    // The voice's drive governor relies on `per_force` bounding how far
    // one sample's force can raise the ring bound.
    for profile in PROFILES {
        let mut bank = note_on_bank(profile, 1.0, 0.0);
        bank.set_ring_tracking(true, 1.5);
        for force in [1.0f32, -0.5, 0.25, 0.0, 2.0] {
            let before = bank.ring_bound(48_000);
            bank.process_sample(force, 48_000);
            let after = bank.ring_bound(48_000);
            assert!(
                after.level <= before.level + before.per_force * force.abs() + 1e-5,
                "{profile:?}: {before:?} + {force} -> {after:?}"
            );
        }
    }
}

#[test]
fn a_high_mode_keeps_its_level_at_every_sample_rate() {
    let peak_at = |sample_rate: u32| {
        let mut bank = single_mode_bank(15_000.0);
        // One sample at the reference rate's force × time.
        let impulse = sample_rate as f32 / 48_000.0;
        (0..sample_rate as usize / 50)
            .map(|n| {
                bank.process_sample(if n == 0 { impulse } else { 0.0 }, sample_rate)
                    .abs()
            })
            .fold(0.0, f32::max)
    };
    let reference = peak_at(48_000);
    for sample_rate in [44_100, 96_000] {
        let diff = db(peak_at(sample_rate) / reference);
        assert!(
            diff.abs() <= 1.0,
            "15 kHz mode at {sample_rate} Hz: {diff:+.2} dB vs 48 kHz"
        );
    }
}

/// A ringing mode bent from 16 kHz to 22 kHz over 100 ms fades without a
/// step: no sample-to-sample change exceeds twice the largest one in the
/// first 10 ms of the sweep.
#[test]
fn a_mode_swept_through_the_top_of_the_band_does_not_click() {
    let mut bank = single_mode_bank(16_000.0);
    bank.process_sample(1.0, 48_000);
    let mut previous = bank.process_sample(0.0, 48_000);
    let (mut early, mut largest) = (0.0f32, 0.0f32);
    for n in 0..4_800 {
        let factor = 1.0 + 0.375 * n as f32 / 4_800.0;
        bank.set_pitch_bend_factor(factor, 48_000);
        let y = bank.process_sample(0.0, 48_000);
        let step = (y - previous).abs();
        previous = y;
        if n < 480 {
            early = early.max(step);
        }
        largest = largest.max(step);
    }
    assert!(
        largest <= 2.0 * early,
        "largest step {largest:.4e} vs {early:.4e} in the first 10 ms"
    );
}

// --- Unsoundable modes (h11-prune-unsoundable-modes) ---

/// The spec's limits: the top of the audible band at the lowest pitch a
/// note can be tuned to (20 kHz / 0.25), and a 0.1 ms decay.
const SPEC_MAX_HZ: f32 = 80_000.0;
const SPEC_MIN_DECAY_S: f32 = 1e-4;

fn prune_bank(
    profile: ModalProfileId,
    note_hz: f32,
    size: f32,
    scale: f32,
    damage: f32,
) -> ModalResonator {
    ModalResonator::with_algorithm_controls_and_note(
        profile,
        crate::dsp::SizeScale::new(size),
        crate::dsp::RustAmount::new(0.0),
        crate::dsp::DamageAmount::new(damage),
        crate::dsp::ThicknessAmount::new(0.0),
        crate::dsp::HeatAmount::new(0.0),
        crate::dsp::SludgeAmount::new(0.0),
        note_hz,
        0.5,
        0.5,
        CharacterParams::default(),
        scale,
    )
}

/// The bank's modes that break the spec's limits, as (index, Hz, decay).
fn unsoundable(bank: &ModalResonator) -> Vec<(usize, f32, f32)> {
    bank.modes
        .iter()
        .enumerate()
        .filter(|(_, m)| {
            m.spec.frequency_hz >= SPEC_MAX_HZ || m.spec.decay_seconds < SPEC_MIN_DECAY_S
        })
        .map(|(i, m)| (i, m.spec.frequency_hz, m.spec.decay_seconds))
        .collect()
}

#[test]
fn small_high_pipe_has_only_soundable_modes() {
    let bank = prune_bank(ModalProfileId::Pipe, C6, 0.05, 2.0, 0.0);
    let bad = unsoundable(&bank);
    assert!(
        bad.is_empty(),
        "Pipe C6, smallest size, Render: {} of {} modes can't sound, e.g. {:?}",
        bad.len(),
        bank.modes.len(),
        &bad[..bad.len().min(3)]
    );
}

#[test]
fn every_bank_has_only_soundable_modes() {
    let mut failures = Vec::new();
    for profile in PROFILES {
        for (name, hz) in [("C2", C2), ("C4", C4), ("C6", C6)] {
            for scale in QUALITY_SCALES {
                for damage in [0.0, 1.0] {
                    let bank = prune_bank(profile, hz, 1.0, scale, damage);
                    let bad = unsoundable(&bank).len();
                    if bad > 0 {
                        failures.push(format!(
                            "{profile:?} {name} scale {scale} damage {damage}: {bad} of {}",
                            bank.modes.len()
                        ));
                    }
                }
            }
        }
    }
    assert!(
        failures.is_empty(),
        "banks with unsoundable modes:\n{}",
        failures.join("\n")
    );
}

#[test]
fn retuning_down_keeps_the_bank() {
    for profile in PROFILES {
        let mut bank = prune_bank(profile, C4, 1.0, 2.0, 0.0);
        let before: Vec<u32> = bank
            .modes
            .iter()
            .map(|m| m.base_frequency_hz.to_bits())
            .collect();
        bank.set_pitch_bend_factor(0.25, 48_000);
        let after: Vec<u32> = bank
            .modes
            .iter()
            .map(|m| m.base_frequency_hz.to_bits())
            .collect();
        assert_eq!(before, after, "{profile:?}: the bank changed on a retune");
        for mode in &bank.modes {
            let expected = mode.base_frequency_hz * 0.25;
            assert!(
                (mode.spec.frequency_hz - expected).abs() <= expected * 1e-6,
                "{profile:?}: {} Hz, expected {expected} Hz",
                mode.spec.frequency_hz
            );
        }
    }
}

/// Prints how many modes each object's bank holds that can never sound,
/// over C2/C4/C6 at every quality and damage 0 and 1.
#[test]
#[ignore]
fn print_unsoundable_mode_counts() {
    for profile in PROFILES {
        let (mut bad, mut total) = (0usize, 0usize);
        let mut worst = String::new();
        let mut worst_bad = 0usize;
        for (name, hz) in [("C2", C2), ("C4", C4), ("C6", C6)] {
            for scale in QUALITY_SCALES {
                for damage in [0.0, 1.0] {
                    let bank = prune_bank(profile, hz, 1.0, scale, damage);
                    let n = unsoundable(&bank).len();
                    bad += n;
                    total += bank.modes.len();
                    if n > worst_bad {
                        worst_bad = n;
                        worst = format!(
                            "{name} scale {scale} damage {damage}: {n} of {}",
                            bank.modes.len()
                        );
                    }
                }
            }
        }
        let small = prune_bank(profile, C6, 0.05, 2.0, 0.0);
        println!(
            "UNSOUNDABLE {profile:?}: {bad} of {total} modes over the sweep; worst {worst}; \
                 C6 smallest size Render: {} of {}",
            unsoundable(&small).len(),
            small.modes.len()
        );
    }
}

// --- Retune cost (h12-skip-redundant-mode-retunes) ---

/// A ringing bank's output over one second: struck once, then with
/// `bend` held, rebuilding every mode every sample unless `skip`.
/// TautCable's tension drop is 0, so only the bend sets its pitch.
fn bent_output(profile: ModalProfileId, bend: f32, skip: bool) -> Vec<u32> {
    let mut bank = ModalResonator::with_algorithm_controls_and_note(
        profile,
        crate::dsp::SizeScale::new(1.0),
        crate::dsp::RustAmount::new(0.0),
        crate::dsp::DamageAmount::new(0.5),
        crate::dsp::ThicknessAmount::new(0.0),
        crate::dsp::HeatAmount::new(0.0),
        crate::dsp::SludgeAmount::new(0.0),
        C4,
        0.5,
        0.5,
        CharacterParams {
            cable_tension_drop: 0.0,
            ..CharacterParams::default()
        },
        2.0,
    );
    bank.retune_skip_enabled = skip;
    bank.set_pitch_bend_factor(bend, 48_000);
    (0..48_000)
        .map(|i| {
            bank.process_sample(if i == 0 { 1.0 } else { 0.0 }, 48_000)
                .to_bits()
        })
        .collect()
}

#[test]
fn held_bend_is_bit_identical_to_rebuilding_every_sample() {
    // A constant pitch: every static object, and TautCable with its
    // tension drop at 0. SheetMetal's warp always moves its pitch, so
    // it's covered by `moving_dynamics_stay_in_tune`'s rule instead.
    let bend = 2.0f32.powf(2.0 / 12.0);
    for profile in PROFILES
        .into_iter()
        .filter(|&p| p != ModalProfileId::SheetMetal)
    {
        assert!(
            bent_output(profile, bend, true) == bent_output(profile, bend, false),
            "{profile:?}: a held +2-semitone bend changes the output"
        );
    }
}

#[test]
fn moving_dynamics_stay_in_tune() {
    // A struck TautCable: its pitch factor moves with the ring's
    // amplitude every sample. Every mode must stay within 0.05 cents of
    // `base × factor` at every sample.
    let tolerance = (0.05f64 / 1200.0 * std::f64::consts::LN_2) as f32;
    for profile in [ModalProfileId::TautCable, ModalProfileId::SheetMetal] {
        let mut bank = prune_bank(profile, C4, 1.0, 2.0, 0.0);
        let mut moved = 0usize;
        let mut last = bank.target_pitch_factor();
        for i in 0..48_000 {
            let factor = bank.target_pitch_factor();
            if factor != last {
                moved += 1;
                last = factor;
            }
            bank.process_sample(if i < 48 { 1.0 } else { 0.0 }, 48_000);
            for (index, mode) in bank.modes.iter().enumerate() {
                let target = mode.base_frequency_hz * factor;
                let cents_ln = (mode.spec.frequency_hz / target).ln().abs();
                assert!(
                    cents_ln <= tolerance,
                    "{profile:?} sample {i}, mode {index}: {} Hz vs {target} Hz ({:.4} cents)",
                    mode.spec.frequency_hz,
                    cents_ln / std::f32::consts::LN_2 * 1200.0
                );
                // The pole the mode actually rings at, which a small
                // retune rotates rather than rebuilds, must be in tune
                // too.
                let c = mode.coefficients;
                let angle = (c.pole_im as f64).atan2(c.pole_re as f64);
                let expected = std::f64::consts::TAU * target as f64 / 48_000.0;
                if expected < std::f64::consts::PI {
                    let pole_ln = (angle / expected).ln().abs() as f32;
                    assert!(
                        pole_ln <= tolerance,
                        "{profile:?} sample {i}, mode {index}: pole angle {angle} vs \
                             {expected} ({:.4} cents)",
                        pole_ln / std::f32::consts::LN_2 * 1200.0
                    );
                }
            }
        }
        assert!(
            moved > 1_000,
            "{profile:?}: the factor only moved {moved} times"
        );
    }
}

/// An empty bank is silent on both paths, and leaves nothing behind for
/// the bank that follows it.
#[test]
fn an_empty_bank_is_silent_and_leaves_the_next_note_alone() {
    let render = |resonator: &mut ModalResonator| -> Vec<u32> {
        (0..2_000)
            .map(|i| {
                let force = if i < 50 { 0.5 } else { 0.0 };
                resonator.process_sample(force, 48_000).to_bits()
            })
            .collect()
    };
    let mut resonator = ModalResonator::with_profile(ModalProfileId::Pipe);
    let modes = std::mem::take(&mut resonator.modes);
    for _ in 0..100 {
        assert_eq!(resonator.process_sample(0.5, 48_000), 0.0);
        assert_eq!(
            resonator.process_sample_stereo(0.5, 48_000, 1.0),
            (0.0, 0.0)
        );
    }
    resonator.modes = modes;
    let mut fresh = ModalResonator::with_profile(ModalProfileId::Pipe);
    assert_eq!(render(&mut resonator), render(&mut fresh));
}
