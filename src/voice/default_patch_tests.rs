
use super::*;
use crate::dsp::ModalProfileId;

const RATE: u32 = 48_000;

/// 100 ms RMS levels (dB) of `samples`.
fn envelope_db(samples: &[f32]) -> Vec<f32> {
    samples
        .chunks(RATE as usize / 10)
        .map(|c| {
            let p = c.iter().map(|&x| (x as f64) * (x as f64)).sum::<f64>() / c.len() as f64;
            (10.0 * p.max(1e-24).log10()) as f32
        })
        .collect()
}

/// The voice's output for a note held 4 s.
fn voice_note(
    profile: ModalProfileId,
    note: u8,
    velocity: f32,
    controls: VoiceControls,
    governor: bool,
) -> Vec<f32> {
    let mut voice = Voice::new();
    voice.note_on_with_controls(
        note,
        velocity,
        profile,
        0,
        1.0,
        0.0,
        0.0,
        ExciterType::HandStrike.to_int(),
        controls,
    );
    voice.governor_enabled = governor;
    (0..4 * RATE as usize)
        .map(|_| voice.process_sample(RATE))
        .collect()
}

/// The spec's measures on 100 ms levels: loudest, the drop at 1 s after
/// the onset, and the flattest 1 s span (max − min) in the first 3 s.
pub(crate) fn spec_measures(env: &[f32]) -> (f32, f32, f32) {
    let loudest = env.iter().copied().fold(f32::MIN, f32::max);
    let drop = loudest - env[10];
    let flattest = (0..=20)
        .map(|s| {
            let w = &env[s..s + 10];
            w.iter().copied().fold(f32::MIN, f32::max) - w.iter().copied().fold(f32::MAX, f32::min)
        })
        .fold(f32::MAX, f32::min);
    (loudest, drop, flattest)
}

fn row(name: &str, samples: &[f32]) {
    let env = envelope_db(samples);
    let (loudest, drop, flat) = spec_measures(&env);
    let every = |step: usize| {
        env.iter()
            .step_by(step)
            .map(|d| format!("{d:6.1}"))
            .collect::<Vec<_>>()
            .join("")
    };
    println!(
        "{name:28} loud {loudest:6.1}  drop@1s {drop:5.1}  flattest1s {flat:4.1} | {}",
        every(5)
    );
}

/// The default note's 100 ms envelope (dB, every 0.5 s shown) at the
/// voice and through the plugin, with the candidates for what holds it.
#[test]
#[ignore = "measurement table; run with --release -- --ignored --nocapture"]
fn print_default_patch_envelope() {
    let d = VoiceControls::default();
    println!("voice output, Hand Strike, C4 held 4 s (columns every 0.5 s)");
    for v in [25.0, 64.0, 100.0, 127.0] {
        row(
            &format!("Pipe vel {v}"),
            &voice_note(ModalProfileId::Pipe, 60, v, d, true),
        );
    }
    row(
        "Pipe vel 100, no governor",
        &voice_note(ModalProfileId::Pipe, 60, 100.0, d, false),
    );
    row(
        "Pipe vel 127, no governor",
        &voice_note(ModalProfileId::Pipe, 60, 127.0, d, false),
    );
    let flesh = VoiceControls {
        flesh_stiffness: 0.8,
        ..d
    };
    row(
        "Pipe vel 100, Flesh 0.8",
        &voice_note(ModalProfileId::Pipe, 60, 100.0, flesh, true),
    );
    let damp = VoiceControls {
        res_damping: 1.0,
        ..d
    };
    row(
        "Pipe vel 100, Damping 1",
        &voice_note(ModalProfileId::Pipe, 60, 100.0, damp, true),
    );
    for (name, p) in [
        ("I-Beam vel 100", ModalProfileId::IBeam),
        ("Taut Cable vel 100", ModalProfileId::TautCable),
        ("Plate vel 100", ModalProfileId::Plate),
    ] {
        row(name, &voice_note(p, 60, 100.0, d, true));
    }
    println!("plugin output, default patch, held 4 s");
    let preset = crate::presets::Preset::from_params("Default", &crate::CorrosionParams::default());
    for (note, vel) in [
        (36u8, 100.0f32),
        (48, 100.0),
        (60, 100.0),
        (60, 127.0),
        (72, 100.0),
    ] {
        let notes = [
            crate::offline::OfflineNote::on(0, note, vel / 127.0),
            crate::offline::OfflineNote::off(4 * RATE as usize, note),
        ];
        let out = crate::offline::render_preset(&preset, &notes, RATE, 4.0);
        let mono: Vec<f32> = out.iter().map(|(l, r)| 0.5 * (l + r)).collect();
        row(&format!("plugin note {note} vel {vel}"), &mono);
    }
    println!("plugin output, C4 vel 100, one control changed");
    let c4 = [
        crate::offline::OfflineNote::on(0, 60, 100.0 / 127.0),
        crate::offline::OfflineNote::off(4 * RATE as usize, 60),
    ];
    let pre = crate::offline::render_preset_pre_limiter(&preset, &c4, RATE, 4.0);
    row(
        "pre-limiter",
        &pre.iter().map(|(l, r)| 0.5 * (l + r)).collect::<Vec<_>>(),
    );
    for (name, values) in [
        ("Body 0", vec![("body", 0.0f32)]),
        ("Output -12 dB", vec![("output", 0.2512)]),
        ("Output -24 dB", vec![("output", 0.0631)]),
        ("Ceiling 1.0", vec![("analog_ceiling", 1.0)]),
        ("Diode Softness 0", vec![("diode_softness", 0.0)]),
        ("Damping 1", vec![("res_damping", 1.0)]),
        ("Rust 0.3", vec![("rust", 0.3)]),
        ("Sludge 0.3", vec![("sludge", 0.3)]),
        (
            "Plate",
            vec![("object", crate::Object::Plate.to_int() as f32)],
        ),
        ("Quality Render", vec![("quality_mode", 3.0)]),
        ("Body 1.0", vec![("body", 1.0)]),
        ("Body 0.5", vec![("body", 0.5)]),
    ] {
        let p = crate::guide::clip_plan::with_values(&preset, &values);
        let out = crate::offline::render_preset(&p, &c4, RATE, 4.0);
        row(
            name,
            &out.iter().map(|(l, r)| 0.5 * (l + r)).collect::<Vec<_>>(),
        );
    }
    // The body's own output on the dry note (Body 0 render as its
    // input): how often its ±1 clamp holds, per 0.5 s.
    let dry = crate::guide::clip_plan::with_values(&preset, &[("body", 0.0)]);
    let input = crate::offline::render_preset_pre_limiter(&dry, &c4, RATE, 4.0);
    let mut body = crate::dsp::FemBodyResonator::new();
    body.set_sample_rate(RATE as f32);
    body.set_parameters(0.5, 0.5);
    let wet: Vec<f32> = input
        .iter()
        .map(|(l, r)| body.process(0.5 * (l + r)))
        .collect();
    let clamped: Vec<String> = wet
        .chunks(RATE as usize / 2)
        .map(|c| {
            format!(
                "{:5.1}%",
                100.0 * c.iter().filter(|x| x.abs() >= 1.0).count() as f32 / c.len() as f32
            )
        })
        .collect();
    row("body wet alone (×1)", &wet);
    println!(
        "body output at its ±1 clamp, per 0.5 s: {}",
        clamped.join(" ")
    );
    for scale in [0.3f32, 0.1, 0.03] {
        let mut body = crate::dsp::FemBodyResonator::new();
        body.set_sample_rate(RATE as f32);
        body.set_parameters(0.5, 0.5);
        let wet: Vec<f32> = input
            .iter()
            .map(|(l, r)| body.process(scale * 0.5 * (l + r)))
            .collect();
        let hits = wet.iter().filter(|x| x.abs() >= 1.0).count();
        row(&format!("body wet, input x{scale}"), &wet);
        println!("  clamp hits {hits}");
        let mix: Vec<f32> = input
            .iter()
            .zip(&wet)
            .map(|((l, r), w)| 0.5 * (l + r) + w * 0.524 / scale)
            .collect();
        row(&format!("  dry + wet/{scale} at Body 2.62"), &mix);
    }
    println!("plugin output, Body 0 and Output +20 dB, held 4 s");
    let p = crate::guide::clip_plan::with_values(&preset, &[("body", 0.0), ("output", 10.0)]);
    for (note, vel) in [
        (36u8, 100.0f32),
        (48, 100.0),
        (60, 100.0),
        (72, 100.0),
        (36, 127.0),
        (60, 127.0),
    ] {
        let notes = [
            crate::offline::OfflineNote::on(0, note, vel / 127.0),
            crate::offline::OfflineNote::off(4 * RATE as usize, note),
        ];
        let r = crate::offline::PresetRenderer::new(&p).render(&notes, RATE, 4 * RATE as usize);
        let peak = r
            .pre_limiter
            .iter()
            .map(|(l, r)| l.abs().max(r.abs()))
            .fold(0.0f32, f32::max);
        row(
            &format!("note {note} vel {vel} (peak {peak:.2})"),
            &r.output
                .iter()
                .map(|(l, r)| 0.5 * (l + r))
                .collect::<Vec<_>>(),
        );
    }
}
