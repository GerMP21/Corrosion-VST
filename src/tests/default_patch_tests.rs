
use crate::offline::{OfflineNote, PresetRenderer};
use crate::presets::Preset;
use nih_plug::prelude::Plugin;
use nih_plug::wrapper::state::{ParamValue, PluginState};

const RATE: u32 = 48_000;

/// 100 ms RMS levels (dB) of a new instance's note held 4 s.
fn default_note_envelope(note: u8) -> Vec<f32> {
    let notes = [
        OfflineNote::on(0, note, 100.0 / 127.0),
        OfflineNote::off(4 * RATE as usize, note),
    ];
    let out = PresetRenderer::from_params(crate::CorrosionParams::default())
        .render(&notes, RATE, 4 * RATE as usize)
        .output;
    out.chunks(RATE as usize / 10)
        .map(|c| {
            let p = c
                .iter()
                .map(|(l, r)| (0.5 * (l + r)) as f64)
                .map(|m| m * m)
                .sum::<f64>()
                / c.len() as f64;
            (10.0 * p.max(1e-24).log10()) as f32
        })
        .collect()
}

/// Spec "Default patch held" and "across the keyboard": at 1 s the note
/// is at least 6 dB under its loudest 100 ms, and no 1 s span of the
/// first 3 s stays within 1 dB.
#[test]
fn the_default_note_decays_from_its_strike() {
    let mut failures = Vec::new();
    for note in [36u8, 48, 60, 72] {
        let env = default_note_envelope(note);
        let loudest = env.iter().copied().fold(f32::MIN, f32::max);
        let drop = loudest - env[10];
        let flattest = (0..=20)
            .map(|s| {
                let w = &env[s..s + 10];
                w.iter().copied().fold(f32::MIN, f32::max)
                    - w.iter().copied().fold(f32::MAX, f32::min)
            })
            .fold(f32::MAX, f32::min);
        if drop < 6.0 || flattest <= 1.0 {
            failures.push(format!(
                "note {note}: {drop:.1} dB down at 1 s, flattest 1 s span {flattest:.1} dB"
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Spec "Old preset without the field": a preset file missing BODY and
/// Output loads with the old defaults and renders as one that stores
/// them.
#[test]
fn a_preset_without_body_or_output_keeps_the_old_defaults() {
    let mut stored = Preset::from_params("Old", &crate::CorrosionParams::default());
    stored.body = 2.62;
    stored.output = 1.0;
    let mut json = serde_json::to_value(&stored).unwrap();
    let object = json.as_object_mut().unwrap();
    object.remove("body");
    object.remove("output");
    let loaded = Preset::from_json_str(&json.to_string()).expect("loads");
    assert_eq!((loaded.body, loaded.output), (2.62, 1.0));
    let notes = [
        OfflineNote::on(0, 60, 0.8),
        OfflineNote::off(RATE as usize, 60),
    ];
    let render = |p: &Preset| crate::offline::render_preset(p, &notes, RATE, 1.5);
    assert_eq!(render(&loaded), render(&stored));
}

fn state(params: &[(&str, ParamValue)]) -> PluginState {
    PluginState {
        version: String::new(),
        params: params
            .iter()
            .map(|(id, v)| (id.to_string(), v.clone()))
            .collect(),
        fields: Default::default(),
    }
}

/// Spec "Old project": host state without BODY or Output gets the old
/// defaults; stored values and an empty state are left alone.
#[test]
fn a_project_without_body_or_output_keeps_the_old_defaults() {
    let mut old = state(&[("exciter", ParamValue::I32(2))]);
    crate::Corrosion::filter_state(&mut old);
    assert!(matches!(old.params["body"], ParamValue::F32(v) if v == 2.62));
    assert!(matches!(old.params["output"], ParamValue::F32(v) if v == 1.0));
    let mut kept = state(&[
        ("body", ParamValue::F32(1.0)),
        ("output", ParamValue::F32(3.0)),
    ]);
    crate::Corrosion::filter_state(&mut kept);
    assert!(matches!(kept.params["body"], ParamValue::F32(v) if v == 1.0));
    assert!(matches!(kept.params["output"], ParamValue::F32(v) if v == 3.0));
    let mut empty = state(&[]);
    crate::Corrosion::filter_state(&mut empty);
    assert!(empty.params.is_empty());
}
