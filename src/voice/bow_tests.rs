//! `bow-stick-slip`: measurements of a held Bow note (does the contact
//! stick, does it slip once per period, is the note pitched) and the
//! `bow-exciter` spec scenarios.

use super::*;
use crate::dsp::ModalProfileId;
use crate::presets::factory::measure::{cents, note_hz, Spectrum};

/// A held Bow note: the voice's output and, per sample, whether the bow's
/// contact stuck.
pub(super) struct BowNote {
    pub output: Vec<f32>,
    pub sticking: Vec<bool>,
    pub rate: u32,
}

/// Render a Bow note on `profile` at `note`, velocity 100, held `seconds`,
/// with the bow configured by `setup` before the note.
pub(super) fn bow_note_with(
    profile: ModalProfileId,
    note: u8,
    controls: VoiceControls,
    seconds: f32,
    rate: u32,
    setup: impl FnOnce(&mut crate::dsp::exciters::bow::BowExciter),
) -> BowNote {
    let mut voice = Voice::new();
    setup(&mut voice.bow_exciter);
    voice.note_on_with_controls(
        note,
        100.0,
        profile,
        0,
        1.0,
        0.0,
        0.0,
        ExciterType::Bow.to_int(),
        controls,
    );
    let frames = (seconds * rate as f32) as usize;
    let mut output = Vec::with_capacity(frames);
    let mut sticking = Vec::with_capacity(frames);
    for _ in 0..frames {
        output.push(voice.process_sample(rate));
        sticking.push(voice.bow_exciter.is_sticking());
    }
    BowNote {
        output,
        sticking,
        rate,
    }
}

/// What the spec measures on a held Bow note.
#[derive(Clone, Copy, Debug)]
pub(super) struct BowAnalysis {
    /// Share of samples in the window where the contact stuck.
    pub stick_fraction: f32,
    /// Slips (stick → slip transitions) per second in the window.
    pub slips_per_second: f32,
    /// Median interval between slips × the fundamental: 1 is one slip per
    /// period (NaN with fewer than two slips).
    pub slip_interval_periods: f32,
    /// The note's fundamental: the lowest spectral peak within 20 dB of the
    /// strongest above 0.9 × the played pitch's lowest octave considered.
    pub fundamental_hz: f32,
    /// The strongest peak's distance from the played pitch, folded to the
    /// nearest octave, in cents.
    pub strongest_cents: f32,
    /// The strongest peak below 0.9 × the fundamental, relative to the
    /// fundamental's peak, in dB (−200 when there is none).
    pub subharmonic_db: f32,
    /// RMS of the analysed window, dBFS.
    pub level_db: f32,
}

/// Analyse `note` (played pitch `midi`) over `from..to` seconds for the
/// contact, and over a 2^15-sample spectrum starting at `from`.
pub(super) fn analyse(note: &BowNote, midi: u8, from: f32, to: f32) -> BowAnalysis {
    let rate = note.rate as f32;
    let (a, b) = (
        (from * rate) as usize,
        ((to * rate) as usize).min(note.output.len()),
    );
    let window = &note.sticking[a..b];
    let stick_fraction = window.iter().filter(|&&s| s).count() as f32 / window.len() as f32;
    let slips: Vec<usize> = (1..window.len())
        .filter(|&i| window[i - 1] && !window[i])
        .collect();
    let slips_per_second = slips.len() as f32 / ((b - a) as f32 / rate);

    // The spectrum's helper is rated at 48 kHz: resample the window's
    // frequencies by the rate instead of the signal.
    let len = 1 << 15;
    let spectrum = Spectrum::of(&note.output, a, len);
    let to_hz = rate / crate::presets::factory::measure::SAMPLE_RATE as f32;
    let played = note_hz(midi);
    let strongest = spectrum.strongest_peak() * to_hz;
    let octaves = cents(strongest, played) / 1200.0;
    let strongest_cents = (octaves - octaves.round()) * 1200.0;
    let peaks: Vec<f32> = spectrum
        .peaks(20.0, 20.0, 5.0)
        .into_iter()
        .map(|f| f * to_hz)
        .collect();
    let fundamental_hz = peaks.first().copied().unwrap_or(strongest);
    let power_at = |hz: f32| {
        let k = ((hz / to_hz) / spectrum.bin_hz).round() as usize;
        spectrum.power[k.saturating_sub(2)..(k + 3).min(spectrum.power.len())]
            .iter()
            .copied()
            .fold(0.0, f64::max)
    };
    let fundamental_power = power_at(fundamental_hz);
    let sub_hi = ((0.9 * fundamental_hz / to_hz) / spectrum.bin_hz) as usize;
    let sub_lo = ((20.0 / to_hz) / spectrum.bin_hz) as usize;
    let sub_power = spectrum.power[sub_lo.min(sub_hi)..sub_hi]
        .iter()
        .copied()
        .fold(0.0, f64::max);
    let subharmonic_db = if sub_power > 0.0 {
        (10.0 * (sub_power / fundamental_power.max(1e-30)).log10()) as f32
    } else {
        -200.0
    };
    let slip_interval_periods = if slips.len() >= 2 {
        let mut gaps: Vec<usize> = slips.windows(2).map(|w| w[1] - w[0]).collect();
        gaps.sort_unstable();
        gaps[gaps.len() / 2] as f32 / rate * fundamental_hz
    } else {
        f32::NAN
    };
    let p = note.output[a..b]
        .iter()
        .map(|&x| (x as f64) * (x as f64))
        .sum::<f64>()
        / (b - a) as f64;
    BowAnalysis {
        stick_fraction,
        slips_per_second,
        slip_interval_periods,
        fundamental_hz,
        strongest_cents,
        subharmonic_db,
        level_db: (10.0 * p.max(1e-24).log10()) as f32,
    }
}

pub(super) const OBJECTS: [(ModalProfileId, &str); 4] = [
    (ModalProfileId::TautCable, "Taut Cable"),
    (ModalProfileId::Pipe, "Pipe"),
    (ModalProfileId::IBeam, "I-Beam"),
    (ModalProfileId::Plate, "Plate"),
];
pub(super) const NOTES: [(u8, &str); 3] = [(36, "C2"), (48, "C3"), (60, "C4")];

fn print_table_with(
    title: &str,
    controls: VoiceControls,
    setup: impl Fn(&mut crate::dsp::exciters::bow::BowExciter),
) {
    println!("{title}");
    println!(
        "| Object | Note | Stick % | Slips/s | Slip interval (periods) | f0 Hz | Strongest (cents) | Subharmonic dB | Level dBFS |"
    );
    println!("|---|---|---|---|---|---|---|---|---|");
    for (profile, object) in OBJECTS {
        for (midi, name) in NOTES {
            let note = bow_note_with(profile, midi, controls, 2.0, 48_000, &setup);
            let m = analyse(&note, midi, 1.0, 1.5);
            println!(
                "| {object} | {name} | {:.1} | {:.0} | {:.3} | {:.1} | {:+.0} | {:.1} | {:.1} |",
                100.0 * m.stick_fraction,
                m.slips_per_second,
                m.slip_interval_periods,
                m.fundamental_hz,
                m.strongest_cents,
                m.subharmonic_db,
                m.level_db
            );
        }
    }
}

/// Task 1.2: the contact and pitch measures of a held Bow note at the
/// default controls, for the change's design.
#[test]
#[ignore = "measurement table; run with --ignored --nocapture"]
fn print_bow_stick_fraction() {
    print_table_with("Default Bow controls", VoiceControls::default(), |_| {});
}

/// Task 1.3 exploration: the stick-slip bow's force ratio and speed scale.
#[test]
#[ignore = "exploration table; run with --ignored --nocapture"]
fn explore_bow_stick_slip() {
    let ratios = [0.05f32, 0.1, 0.2, 0.4, 0.7, 1.0, 1.5, 2.5, 4.0];
    for (profile, object) in [
        (ModalProfileId::TautCable, "Taut Cable"),
        (ModalProfileId::Plate, "Plate"),
    ] {
        for speed_ref in [2.0e-3f32] {
            println!("{object} C3, speed ref {speed_ref}");
            println!("| ratio | Stick % | Slips/s | Slip periods | f0 | Sub dB | Level |");
            for r in ratios {
                let note = bow_note_with(profile, 48, VoiceControls::default(), 2.0, 48_000, |b| {
                    b.stick_slip_enabled = true;
                    b.force_ratio_override = Some(r);
                    b.surface_speed_ref = speed_ref;
                });
                let m = analyse(&note, 48, 1.0, 1.5);
                println!(
                    "| {r} | {:.1} | {:.0} | {:.3} | {:.1} | {:.1} | {:.1} |",
                    100.0 * m.stick_fraction,
                    m.slips_per_second,
                    m.slip_interval_periods,
                    m.fundamental_hz,
                    m.subharmonic_db,
                    m.level_db
                );
            }
        }
    }
}

#[test]
#[ignore = "exploration; run with --ignored --nocapture"]
fn explore_bow_trace() {
    for governor in [true, false] {
        let mut voice = Voice::new();
        voice.bow_exciter.stick_slip_enabled = true;
        voice.bow_exciter.force_ratio_override = Some(0.2);
        voice.note_on_with_controls(
            48,
            100.0,
            ModalProfileId::TautCable,
            0,
            1.0,
            0.0,
            0.0,
            ExciterType::Bow.to_int(),
            VoiceControls {
                strike_position: 0.12,
                ..VoiceControls::default()
            },
        );
        voice.governor_enabled = governor;
        let mut line = String::new();
        let mut gains = Vec::new();
        for i in 0..48_000 + 1100 {
            voice.process_sample(48_000);
            if i >= 48_000 {
                line.push(if voice.bow_exciter.is_sticking() {
                    '#'
                } else {
                    '.'
                });
                gains.push(voice.governor_gain);
            }
        }
        println!(
            "governor {governor}: gain min {:.3} max {:.3}, v_rel {:.2e}",
            gains.iter().copied().fold(f32::MAX, f32::min),
            gains.iter().copied().fold(f32::MIN, f32::max),
            voice.bow_exciter.v_rel
        );
        for chunk in line.as_bytes().chunks(200) {
            println!("{}", std::str::from_utf8(chunk).unwrap());
        }
    }
}

#[test]
#[ignore = "exploration; run with --ignored --nocapture"]
fn explore_bow_modes() {
    for (profile, name) in OBJECTS {
        let mut voice = Voice::new();
        voice.note_on_with_controls(
            48,
            100.0,
            profile,
            0,
            1.0,
            0.0,
            0.0,
            ExciterType::Bow.to_int(),
            VoiceControls::default(),
        );
        for _ in 0..100 {
            voice.process_sample(48_000);
        }
        let modes = voice.resonator.debug_modes();
        println!("{name} C3: {} modes", modes.len());
        let total: f32 = modes.iter().map(|m| m.1 * m.2).sum();
        for (i, (f, w, g, d)) in modes.iter().enumerate().take(24) {
            println!(
                "{i:3} {f:8.1} Hz  w {w:+.3}  g {g:.3e}  w·g/Σ {:+.3}  decay {d:.2} s",
                w * g / total
            );
        }
    }
}

#[test]
#[ignore = "exploration; run with --ignored --nocapture"]
fn explore_bow_position_and_modes() {
    for (profile, object) in [
        (ModalProfileId::TautCable, "Taut Cable"),
        (ModalProfileId::Pipe, "Pipe"),
        (ModalProfileId::Plate, "Plate"),
    ] {
        for (pos, scale) in [(0.5f32, 1.0f32), (0.12, 1.0), (0.12, 4.0)] {
            println!("{object} C3, position {pos}, mode scale {scale}");
            println!("| ratio | Stick % | Slips/s | Slip periods | f0 | Sub dB | Level |");
            for r in [0.1f32, 0.2, 0.4, 0.7, 1.0, 1.5, 2.5] {
                let controls = VoiceControls {
                    strike_position: pos,
                    mode_count_scale: scale,
                    ..VoiceControls::default()
                };
                let note = bow_note_with(profile, 48, controls, 2.0, 48_000, |b| {
                    b.stick_slip_enabled = true;
                    b.force_ratio_override = Some(r);
                });
                let m = analyse(&note, 48, 1.0, 1.5);
                println!(
                    "| {r} | {:.1} | {:.0} | {:.3} | {:.1} | {:.1} | {:.1} |",
                    100.0 * m.stick_fraction,
                    m.slips_per_second,
                    m.slip_interval_periods,
                    m.fundamental_hz,
                    m.subharmonic_db,
                    m.level_db
                );
            }
        }
    }
}

#[test]
#[ignore = "exploration; run with --ignored --nocapture"]
fn explore_bow_hair() {
    for (profile, object) in OBJECTS {
        for pos in [0.5f32, 0.12] {
            for hair in [0.0f32, 3.0, 6.0] {
                println!("{object} C3, position {pos}, hair {hair}");
                println!("| ratio | Stick % | Slips/s | Slip periods | f0 | Sub dB | Level |");
                for r in [0.1f32, 0.2, 0.4, 0.7, 1.0, 2.0] {
                    let controls = VoiceControls {
                        strike_position: pos,
                        ..VoiceControls::default()
                    };
                    let note = bow_note_with(profile, 48, controls, 2.0, 48_000, |b| {
                        b.stick_slip_enabled = true;
                        b.force_ratio_override = Some(r);
                        b.hair_ratio = hair;
                    });
                    let m = analyse(&note, 48, 1.0, 1.5);
                    println!(
                        "| {r} | {:.1} | {:.0} | {:.3} | {:.1} | {:.1} | {:.1} |",
                        100.0 * m.stick_fraction,
                        m.slips_per_second,
                        m.slip_interval_periods,
                        m.fundamental_hz,
                        m.subharmonic_db,
                        m.level_db
                    );
                }
            }
        }
    }
}

/// Task 1.3: the 1.2 table with the stick-slip contact switched on.
#[test]
#[ignore = "measurement table; run with --ignored --nocapture"]
fn print_bow_stick_fraction_stick_slip() {
    print_table_with(
        "Stick-slip, default controls",
        VoiceControls::default(),
        |b| {
            b.stick_slip_enabled = true;
        },
    );
    print_table_with(
        "Stick-slip, default controls, hair 3",
        VoiceControls::default(),
        |b| {
            b.stick_slip_enabled = true;
            b.hair_ratio = 3.0;
        },
    );
}
