
use super::{apply_drive, handle_note_event, resolve_macro_bias, Corrosion, LIMITER_THRESHOLD};
use crate::dsp::{FemBodyResonator, LadderFilter, LorenzDrive};
use crate::presets::Preset;
use nih_plug::prelude::NoteEvent;
use std::sync::Arc;

const SAMPLE_RATE: u32 = 48_000;

/// One preset's measurements: post-chain output peak/RMS and limiter hits
/// (through the real chain), plus body-vs-dry energies from a replica of
/// the pre-C5 mono routing.
pub(crate) struct PresetMeasurement {
    pub name: String,
    pub peak: f32,
    pub rms: f32,
    pub limiter_hits: usize,
    /// Old routing: E(0.7·body) / E(0.3·dry).
    pub old_body_to_dry: f32,
    /// New parallel routing: BODY (0–5) whose body/dry energy ratio
    /// matches `old_body_to_dry`, before clamping to the BODY range.
    pub implied_body: f32,
}

pub(crate) fn measure_preset(path: &std::path::Path) -> PresetMeasurement {
    let preset = Preset::load(path).expect("load preset");
    let name = preset.name.clone();
    let mut plugin = Corrosion {
        params: Arc::new(preset.into_params()),
        ..Corrosion::default()
    };
    let params = plugin.params.clone();
    let bias = resolve_macro_bias(&params);
    let body_amount = super::body_mix(params.body.value());
    plugin.apply_post_chain_params(SAMPLE_RATE, None, &bias, body_amount);

    // Replica of the pre-C5 mono filter → drive → body path.
    let sr = SAMPLE_RATE as f32;
    let biased_cutoff =
        (params.filter_cutoff.value() * bias.filter_cutoff_factor).clamp(20.0, 20_000.0);
    let mut filter = LadderFilter::new();
    filter.set_sample_rate(sr);
    filter.set_parameters(
        biased_cutoff,
        params.filter_resonance.value(),
        params.component_tolerance.value(),
    );
    let mut drive = LorenzDrive::new();
    drive.set_sample_rate(sr);
    drive.set_parameters(
        (params.drive_amount.value() + bias.drive_amount_offset).clamp(0.0, 5.0),
        params.bias_starvation.value(),
        (params.chaos_depth.value() + bias.chaos_depth_offset).clamp(0.0, 1.0),
    );
    let mut body = FemBodyResonator::new();
    body.set_sample_rate(sr);
    body.set_parameters(
        params.chassis_material.value(),
        params.chassis_volume.value().max(body_amount),
    );
    // Old body output carried a (0.5 + 0.5·volume) gain the new routing drops.
    let old_body_gain = 0.5 + 0.5 * params.chassis_volume.value().max(body_amount);

    handle_note_event(
        &mut plugin,
        NoteEvent::NoteOn {
            timing: 0,
            voice_id: None,
            channel: 0,
            note: 60,
            velocity: 1.0,
        },
    );

    let master_drive = (params.drive.value() + bias.drive_offset).clamp(0.0, 5.0);
    let width = params.width.value();
    let output = params.output.value();
    let total = SAMPLE_RATE as usize * 2;
    let (mut peak, mut sum_sq, mut hits) = (0.0_f32, 0.0_f64, 0usize);
    let (mut e_dry, mut e_old_body, mut e_driven, mut e_new_body) =
        (0.0_f64, 0.0_f64, 0.0_f64, 0.0_f64);
    for i in 0..total {
        if i == total / 2 {
            handle_note_event(
                &mut plugin,
                NoteEvent::NoteOff {
                    timing: 0,
                    voice_id: None,
                    channel: 0,
                    note: 60,
                    velocity: 0.0,
                },
            );
        }
        let (l, r) = plugin
            .voice_manager
            .process_sample_stereo(SAMPLE_RATE, width);
        let l = apply_drive(l, master_drive);
        let r = apply_drive(r, master_drive);

        let mono = (l + r) * 0.5;
        let driven = drive.process(filter.process(mono));
        let bodied = body.process(driven);
        e_dry += 0.09 * ((l * l + r * r) as f64);
        e_old_body += 0.49 * 2.0 * (bodied * bodied) as f64;
        e_driven += 2.0 * (driven * driven) as f64;
        let unity_body = bodied / old_body_gain;
        e_new_body += 2.0 * (unity_body * unity_body) as f64;

        let (pl, pr) = plugin.post_chain.process(l, r);
        for x in [pl * output, pr * output] {
            if x.abs() > LIMITER_THRESHOLD {
                hits += 1;
            }
            let x = x.clamp(-LIMITER_THRESHOLD, LIMITER_THRESHOLD);
            peak = peak.max(x.abs());
            sum_sq += (x * x) as f64;
        }
    }
    let old_body_to_dry = (e_old_body / e_dry.max(1e-30)) as f32;
    // amount² · E(new body) / E(driven) = old ratio → BODY = 5 · amount.
    let amount = ((old_body_to_dry as f64) * e_driven / e_new_body.max(1e-30)).sqrt();
    PresetMeasurement {
        name,
        peak,
        rms: (sum_sq / (2 * total) as f64).sqrt() as f32,
        limiter_hits: hits,
        old_body_to_dry,
        implied_body: (5.0 * amount) as f32,
    }
}

/// Render one preset through the plugin's output path with BODY forced
/// to `body` (0–5) and its output scaled by `output_scale`: note 60 at
/// full velocity, released at 1 s, 2 s total. Returns (peak, rms, limiter
/// hits).
pub(crate) fn render_preset(
    path: &std::path::Path,
    body: f32,
    output_scale: f32,
) -> (f32, f32, usize) {
    frame_stats(&render_preset_frames(path, body, output_scale))
}

/// (peak, rms, limiter hits) of rendered frames, after the hard limiter.
fn frame_stats(frames: &[(f32, f32)]) -> (f32, f32, usize) {
    let (mut peak, mut sum_sq, mut hits) = (0.0_f32, 0.0_f64, 0usize);
    for x in frames.iter().flat_map(|&(l, r)| [l, r]) {
        if x.abs() > LIMITER_THRESHOLD {
            hits += 1;
        }
        let x = x.clamp(-LIMITER_THRESHOLD, LIMITER_THRESHOLD);
        peak = peak.max(x.abs());
        sum_sq += (x * x) as f64;
    }
    (
        peak,
        (sum_sq / (2 * frames.len()) as f64).sqrt() as f32,
        hits,
    )
}

/// The stereo output frames (after `output`, before the limiter) of the
/// note pattern `render_preset` measures: note on, note off at 1 s, 2 s total.
pub(crate) fn render_preset_frames(
    path: &std::path::Path,
    body: f32,
    output_scale: f32,
) -> Vec<(f32, f32)> {
    render_frames(Preset::load(path).expect("load preset"), body, output_scale)
}

/// `preset` with BODY set to `body` (0–5) and its output scaled by
/// `output_scale`, rendered by the offline renderer (the plugin's own
/// output path, H13). Returns the frames before the output limiter, so
/// the level checks can count limiter hits.
fn render_frames(mut preset: Preset, body: f32, output_scale: f32) -> Vec<(f32, f32)> {
    preset.body = body;
    preset.output *= output_scale;
    let notes = [
        crate::offline::OfflineNote::on(0, 60, 1.0),
        crate::offline::OfflineNote::off(SAMPLE_RATE as usize, 60),
    ];
    crate::offline::render_preset_pre_limiter(&preset, &notes, SAMPLE_RATE, 2.0)
}

/// The default patch: BODY whose default-note peak (the
/// `hosted_normalized_note_velocity_reaches_output_chain` setup: note 60,
/// velocity 1, 4096 samples) matches the pre-C5 peak of 0.118.
#[test]
#[ignore]
fn c5_default_body() {
    // Through the plugin's own output path (`process_block`, H13); the
    // default output is 1, so the pre-limiter frames are the post chain's.
    let peak_at = |amount: f32| {
        let mut params = crate::params::CorrosionParams::default();
        params.body = crate::params::float_param_for_test("Body", amount * 5.0, 0.0, 5.0);
        crate::offline::PresetRenderer::from_params(params)
            .render(
                &[crate::offline::OfflineNote::on(0, 60, 1.0)],
                SAMPLE_RATE,
                4_096,
            )
            .pre_limiter
            .iter()
            .fold(0.0_f32, |m, &(l, r)| m.max(l.abs()).max(r.abs()))
    };
    let (mut lo, mut hi) = (0.0_f32, 1.0_f32);
    for _ in 0..16 {
        let mid = 0.5 * (lo + hi);
        if peak_at(mid) < 0.118 {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let amount = 0.5 * (lo + hi);
    println!(
        "DEFAULT body {:.2} → peak {:.4} (BODY 0 peak {:.4}, BODY 5 peak {:.4})",
        amount * 5.0,
        peak_at(amount),
        peak_at(0.0),
        peak_at(1.0)
    );
}

/// Each factory preset rendered with its stored BODY and output:
/// (name, BODY 0–5, stored output, peak, rms, limiter hits).
fn preset_levels() -> Vec<(String, f32, f32, f32, f32, usize)> {
    factory_preset_paths()
        .into_iter()
        .map(|path| {
            let preset = Preset::load(&path).unwrap();
            let (peak, rms, hits) = render_preset(&path, preset.body, 1.0);
            (preset.name, preset.body, preset.output, peak, rms, hits)
        })
        .collect()
}

fn median(mut xs: Vec<f32>) -> f32 {
    xs.sort_by(f32::total_cmp);
    xs[xs.len() / 2]
}

/// The light level pass for the placeholder presets
/// (`normalize-object-loudness`, design Decision 4). Keeps each preset's
/// output unless it hits the limiter (trimmed in 5 % steps until it
/// doesn't) or its RMS is more than 12 dB below the median (raised to
/// 12 dB below). Prints the seeder's `PRESET_LEVELS` table.
///
/// An output above 1 is a raise from an earlier pass, so it starts from
/// 1 again and the floor rule re-derives it (`resolve-exciter-tradeoffs`:
/// the raises compensated for exciters that are now at a common level).
#[test]
#[ignore]
fn preset_levels_table() {
    let levels: Vec<_> = preset_levels()
        .into_iter()
        .map(|(name, body, output, peak, rms, hits)| {
            if output > 1.0 {
                let path = factory_preset_paths()
                    .into_iter()
                    .find(|p| Preset::load(p).unwrap().name == name)
                    .unwrap();
                let (peak, rms, hits) = render_preset(&path, body, 1.0 / output);
                (name, body, 1.0, peak, rms, hits)
            } else {
                (name, body, output, peak, rms, hits)
            }
        })
        .collect();
    let floor = median(levels.iter().map(|l| l.4).collect()) * 10f32.powf(-12.0 / 20.0);
    println!("LEVELS // median floor {floor:.5}");
    for (name, body, output, peak0, rms0, hits0) in levels {
        let path = factory_preset_paths()
            .into_iter()
            .find(|p| Preset::load(p).unwrap().name == name)
            .unwrap();
        let stored = Preset::load(&path).unwrap().output;
        // `render_preset` scales the stored output; start from `output`.
        let mut scale = output / stored;
        if rms0 < floor {
            scale *= floor / rms0.max(1e-9);
        }
        let mut result = render_preset(&path, body, scale);
        let mut steps = 0;
        while result.2 > 0 && steps < 200 {
            scale *= 0.95;
            result = render_preset(&path, body, scale);
            steps += 1;
        }
        let out = ((stored * scale) * 1000.0).round() / 1000.0;
        println!(
                "LEVELS (\"{name}\", {body:.2}, {out:.3}), // rms {:.5} (was {rms0:.5}), peak {:.4} (was {peak0:.4}), hits {} (was {hits0})",
                result.1, result.0, result.2
            );
    }
}

/// The factory presets' levels are sane: a held middle C at full
/// velocity keeps at most 1 % of its samples above the limiter threshold
/// and sits no more than 12 dB below the median RMS.
///
/// The note is held, not released at 1 s as in the placeholder bank's
/// pass: releasing Bow, Stiff Point Scrape or Corrugated Drag snaps the
/// resonator free, up to +37 dB over the held note
/// (`reorganize-factory-presets` design, Measurements; a Release Snap
/// control is proposed in `docs/BACKLOG.md`).
#[test]
#[ignore]
fn preset_levels_are_sane() {
    // Kits are silent on C4; their pads are levelled one by one
    // (`presets::factory::tests::every_drum_pad_meets_the_quality_floor`).
    let levels: Vec<(String, f32, f32, usize)> = factory_preset_paths()
        .into_iter()
        .map(|path| Preset::load(&path).unwrap())
        .filter(|preset| preset.play_mode != crate::params::PlayMode::Kit.to_int())
        .map(|preset| {
            let notes = [crate::offline::OfflineNote::on(0, 60, 1.0)];
            let frames =
                crate::offline::render_preset_pre_limiter(&preset, &notes, SAMPLE_RATE, 2.0);
            let (peak, rms, hits) = frame_stats(&frames);
            (preset.name, peak, rms, hits)
        })
        .collect();
    let samples = 2 * 2 * SAMPLE_RATE as usize;
    let median_rms = median(levels.iter().map(|l| l.2).collect());
    let mut failures = Vec::new();
    for (name, peak, rms, hits) in &levels {
        let below = 20.0 * (rms / median_rms).log10();
        println!(
            "SANE {name}: rms {rms:.5} ({below:+.1} dB vs median), peak {peak:.4}, hits {hits}"
        );
        if *hits as f32 > 0.01 * samples as f32 {
            failures.push(format!("{name}: {hits} limiter hits (> 1 %)"));
        }
        if below < -12.0 - 0.1 {
            failures.push(format!("{name}: {below:+.1} dB below the median"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Every preset file under `presets/factory`, in all its folders, sorted.
pub(crate) fn factory_preset_paths() -> Vec<std::path::PathBuf> {
    preset_paths_under(concat!(env!("CARGO_MANIFEST_DIR"), "/presets/factory"))
}

/// The 50 presets of the old placeholder bank, kept as test fixtures
/// (`tests/fixtures/presets/legacy`), sorted.
pub(crate) fn legacy_preset_paths() -> Vec<std::path::PathBuf> {
    preset_paths_under(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/presets/legacy"
    ))
}

fn preset_paths_under(dir: &str) -> Vec<std::path::PathBuf> {
    fn walk(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for entry in std::fs::read_dir(dir).expect("read preset folder") {
            let path = entry.expect("dir entry").path();
            if path.is_dir() {
                walk(&path, out);
            } else if path.extension().is_some_and(|e| e == "corrosion-preset") {
                out.push(path);
            }
        }
    }
    let mut paths = Vec::new();
    walk(std::path::Path::new(dir), &mut paths);
    paths.sort();
    paths
}

#[test]
#[ignore]
fn c5_preset_measurements() {
    println!("| preset | peak | rms | limiter hits | old body/dry | implied BODY |");
    println!("|---|---|---|---|---|---|");
    for path in factory_preset_paths() {
        let m = measure_preset(&path);
        println!(
            "| {} | {:.4} | {:.5} | {} | {:.3} | {:.2} |",
            m.name, m.peak, m.rms, m.limiter_hits, m.old_body_to_dry, m.implied_body
        );
    }
}

/// C6 audition numbers for the factory presets that use Space = Spring:
/// level, and for the spring's own contribution (render minus the same
/// render with space amount 0) its L/R balance and correlation and its
/// share of the output, plus the spring's first-echo delay.
#[test]
#[ignore]
fn c6_spring_preset_measurements() {
    let spring_presets: Vec<_> = legacy_preset_paths()
        .into_iter()
        .filter(|p| Preset::load(p).unwrap().into_params().space_mode.value() == 2)
        .collect();
    assert_eq!(spring_presets.len(), 2, "expected two Spring presets");
    println!("| preset | peak | rms | limiter hits | spring/output (dB) | spring side/mid (dB) | spring L/R corr | first echo (ms) |");
    println!("|---|---|---|---|---|---|---|---|");
    for path in spring_presets {
        let preset = Preset::load(&path).unwrap();
        let frames = render_preset_frames(&path, preset.body, 1.0);
        let (peak, rms, hits) = frame_stats(&frames);
        let mut dry_preset = Preset::load(&path).unwrap();
        dry_preset.extra.space_amount = 0.0;
        let dry = render_frames(dry_preset, preset.body, 1.0);
        let wet: Vec<(f32, f32)> = frames
            .iter()
            .zip(&dry)
            .map(|(&(l, r), &(dl, dr))| (l - dl, r - dr))
            .collect();
        let energy =
            |xs: &[(f32, f32)]| -> f64 { xs.iter().map(|&(l, r)| (l * l + r * r) as f64).sum() };
        let spring_share_db = 10.0 * (energy(&wet) / energy(&frames).max(1e-30)).log10();

        let (mut e_mid, mut e_side, mut lr, mut ll, mut rr) = (0.0f64, 0.0, 0.0, 0.0, 0.0);
        for &(l, r) in &wet {
            let (l, r) = (l as f64, r as f64);
            e_mid += (0.5 * (l + r)).powi(2);
            e_side += (0.5 * (l - r)).powi(2);
            lr += l * r;
            ll += l * l;
            rr += r * r;
        }
        let side_mid_db = 10.0 * (e_side / e_mid.max(1e-30)).log10();
        let corr = lr / (ll * rr).sqrt().max(1e-30);

        // First-echo delay: an impulse through this preset's post chain,
        // with the spring on minus off. The two are identical until the
        // spring's first echo returns.
        let impulse_mid = |space_amount: f32| -> Vec<f32> {
            let mut p = Preset::load(&path).unwrap();
            p.extra.space_amount = space_amount;
            let mut plugin = Corrosion {
                params: Arc::new(p.into_params()),
                ..Corrosion::default()
            };
            let params = plugin.params.clone();
            let bias = resolve_macro_bias(&params);
            plugin.apply_post_chain_params(SAMPLE_RATE, None, &bias, preset.body / 5.0);
            (0..SAMPLE_RATE as usize / 4)
                .map(|i| {
                    let x = if i == 0 { 0.1 } else { 0.0 };
                    let (l, r) = plugin.post_chain.process(x, x);
                    0.5 * (l + r)
                })
                .collect()
        };
        let space_amount = preset.extra.space_amount;
        let first_echo = impulse_mid(space_amount)
            .iter()
            .zip(&impulse_mid(0.0))
            .position(|(a, b)| a != b)
            .expect("spring never echoed");
        let echo_ms = first_echo as f32 * 1_000.0 / SAMPLE_RATE as f32;
        println!(
                "| {} | {peak:.4} | {rms:.5} | {hits} | {spring_share_db:.1} | {side_mid_db:.1} | {corr:.3} | {echo_ms:.1} |",
                preset.name
            );
    }
}
