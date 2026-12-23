use super::Corrosion;
use nih_plug::prelude::{Param, Plugin, PluginState};
use nih_plug::wrapper::state::ParamValue;

fn state(params: &[(&str, f32)]) -> PluginState {
    PluginState {
        version: "0.2.0".into(),
        params: params
            .iter()
            .map(|&(id, v)| (id.to_string(), ParamValue::F32(v)))
            .collect(),
        fields: Default::default(),
    }
}

fn f32_param(state: &PluginState, id: &str) -> f32 {
    match state.params.get(id) {
        Some(&ParamValue::F32(v)) => v,
        other => panic!("{id}: {other:?}"),
    }
}

#[test]
fn old_host_state_keeps_its_wander() {
    let mut saved = state(&[("position_envelope", 0.5), ("position_wander", 0.3)]);
    Corrosion::filter_state(&mut saved);
    assert!((f32_param(&saved, "position_wander_rate") - 2.55).abs() < 1e-5);
    assert_eq!(f32_param(&saved, "position_envelope"), 0.0);
    // Old state also predates the wander's half-value depth, so its
    // value is doubled (the same depth; `fix-internals-wiki-findings`).
    assert_eq!(f32_param(&saved, "position_wander"), 0.6);
}

#[test]
fn current_host_state_is_left_alone() {
    let mut saved = state(&[("position_envelope", 0.5), ("position_wander_rate", 1.5)]);
    Corrosion::filter_state(&mut saved);
    assert_eq!(f32_param(&saved, "position_wander_rate"), 1.5);
    assert_eq!(f32_param(&saved, "position_envelope"), 0.5);
}

#[test]
fn old_host_state_keeps_its_onset_level() {
    // `m01-m04-m05-clarify-parameters` (M1): Onset used to set the onset
    // stage's level too (clamped to 0–1).
    let mut saved = state(&[("mseg_onset", 0.4)]);
    Corrosion::filter_state(&mut saved);
    assert_eq!(f32_param(&saved, "mseg_onset"), 0.4);
    assert_eq!(f32_param(&saved, "mseg_onset_level"), 0.4);
}

#[test]
fn old_host_state_keeps_its_release_snap() {
    let mut old = state(&[("exciter_pressure", 0.4)]);
    Corrosion::filter_state(&mut old);
    assert_eq!(f32_param(&old, "release_snap"), 1.0);
    let mut current = state(&[("release_snap", 0.3)]);
    Corrosion::filter_state(&mut current);
    assert_eq!(f32_param(&current, "release_snap"), 0.3);
}

#[test]
fn current_host_onset_level_is_left_alone() {
    let mut saved = state(&[("mseg_onset", 0.4), ("mseg_onset_level", 0.2)]);
    Corrosion::filter_state(&mut saved);
    assert_eq!(f32_param(&saved, "mseg_onset_level"), 0.2);
}

#[test]
fn old_project_keeps_its_output_gain() {
    // The host stores Output's plain value, the gain, so the taper change
    // keeps a saved project's level (`m01-m04-m05-clarify-parameters`).
    let mut saved = state(&[("output", 2.0)]);
    Corrosion::filter_state(&mut saved);
    assert_eq!(f32_param(&saved, "output"), 2.0);
    let params = crate::params::CorrosionParams::default();
    let restored = params
        .output
        .preview_plain(params.output.preview_normalized(2.0));
    assert!((restored - 2.0).abs() < 1e-4, "restored gain {restored}");
}

#[test]
fn old_host_state_loads_the_old_clipper() {
    // `add-asymmetric-diode-stage`: state saved before Diode Asymmetry
    // gets the hard, symmetric knee closest to the old clipper.
    let mut saved = state(&[("diode_softness", 0.7)]);
    Corrosion::filter_state(&mut saved);
    assert_eq!(f32_param(&saved, "diode_softness"), 0.0);
    assert_eq!(f32_param(&saved, "diode_asymmetry"), 0.0);
}

#[test]
fn current_host_diode_state_is_left_alone() {
    let mut saved = state(&[("diode_softness", 0.7), ("diode_asymmetry", 0.4)]);
    Corrosion::filter_state(&mut saved);
    assert_eq!(f32_param(&saved, "diode_softness"), 0.7);
    assert_eq!(f32_param(&saved, "diode_asymmetry"), 0.4);
}

#[test]
fn host_state_without_position_envelope_is_left_alone() {
    let mut saved = state(&[("position_wander", 0.3)]);
    Corrosion::filter_state(&mut saved);
    assert!(!saved.params.contains_key("position_wander_rate"));
}

/// The loaded preset's name survives a project round trip
/// (`show-loaded-preset-name`).
#[test]
fn the_loaded_preset_name_is_saved_with_the_project() {
    use nih_plug::prelude::Params;
    let params = crate::params::CorrosionParams::default();
    let named = crate::presets::LoadedPreset {
        folder: vec!["User".into(), "Basses".into()],
        name: "Deep Sub".into(),
    };
    *params.loaded_preset.write().unwrap() = Some(named.clone());
    let mut saved = state(&[("size", 2.0)]);
    saved.fields = params.serialize_fields();
    Corrosion::filter_state(&mut saved);
    let restored = crate::params::CorrosionParams::default();
    restored.deserialize_fields(&saved.fields);
    assert_eq!(*restored.loaded_preset.read().unwrap(), Some(named));
}

/// A project from before the name was saved clears it, even when it is
/// restored over an instance with a preset loaded.
#[test]
fn old_host_state_has_no_loaded_preset() {
    use nih_plug::prelude::Params;
    let mut saved = state(&[("size", 2.0)]);
    Corrosion::filter_state(&mut saved);
    let params = crate::params::CorrosionParams::default();
    *params.loaded_preset.write().unwrap() = Some(Default::default());
    params.deserialize_fields(&saved.fields);
    assert_eq!(*params.loaded_preset.read().unwrap(), None);
}
