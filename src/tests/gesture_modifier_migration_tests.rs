
use crate::presets::Preset;
use nih_plug::prelude::Plugin;
use nih_plug::wrapper::state::{ParamValue, PluginState};

/// The six modifiers off their neutral values.
fn with_exciter(exciter: i32) -> Preset {
    let mut preset = Preset::from_params("Gestures", &crate::CorrosionParams::default());
    preset.exciter = exciter;
    preset.extra.env_amount = 0.4;
    preset.extra.velocity_to_peak = 0.5;
    preset.extra.global_time_scale = 2.0;
    preset.extra.velocity_to_level = 1.0;
    preset.extra.velocity_to_time = 0.15;
    preset.extra.curve_tension = 0.6;
    preset
}

/// A preset as written before this change: no marker.
fn old_json(preset: &Preset) -> serde_json::Value {
    let mut json = serde_json::to_value(preset).unwrap();
    json["extra"]
        .as_object_mut()
        .unwrap()
        .remove("gesture_modifiers_all_families");
    json
}

fn modifiers(p: &Preset) -> [f32; 6] {
    let e = &p.extra;
    [
        e.env_amount,
        e.velocity_to_peak,
        e.global_time_scale,
        e.velocity_to_level,
        e.velocity_to_time,
        e.curve_tension,
    ]
}

const NEUTRAL: [f32; 6] = [1.0, 1.0, 1.0, 0.0, 0.0, 0.0];
const SET: [f32; 6] = [0.4, 0.5, 2.0, 1.0, 0.15, 0.6];

/// Spec "Old Hit preset": Hit and Specialty presets get the neutral
/// values and the marker.
#[test]
fn an_old_hit_or_specialty_preset_loads_neutral() {
    for exciter in [2, 5, 8, 13, 16] {
        let json = old_json(&with_exciter(exciter)).to_string();
        let loaded = Preset::from_json_str(&json).unwrap();
        assert_eq!(modifiers(&loaded), NEUTRAL, "exciter {exciter}");
        assert!(loaded.extra.gesture_modifiers_all_families);
    }
}

/// Spec "Old friction preset", and new presets round-trip unchanged.
#[test]
fn an_old_friction_preset_and_a_new_preset_keep_their_values() {
    for exciter in [1, 9, 12] {
        let json = old_json(&with_exciter(exciter)).to_string();
        let loaded = Preset::from_json_str(&json).unwrap();
        assert_eq!(modifiers(&loaded), SET, "exciter {exciter}");
    }
    let new = serde_json::to_string(&with_exciter(2)).unwrap();
    assert!(new.contains("gesture_modifiers_all_families"), "{new}");
    assert_eq!(modifiers(&Preset::from_json_str(&new).unwrap()), SET);
}

/// An old preset's kit pads are migrated by their own exciter (a pad
/// without one plays the default, Hand Strike).
#[test]
fn an_old_presets_pads_follow_their_own_exciter() {
    let mut json = old_json(&with_exciter(1));
    json["kit"] = serde_json::json!({"pads": [
        {"key": 36, "tune": 0, "level_db": 0.0, "values": {"velocity_to_level": 1.0}},
        {"key": 38, "tune": 0, "level_db": 0.0, "values": {"exciter": 13.0, "curve_tension": 0.6}},
        {"key": 40, "tune": 0, "level_db": 0.0, "values": {"exciter": 1.0, "curve_tension": 0.6}}
    ]});
    let loaded = Preset::from_json_str(&json.to_string()).unwrap();
    let pads = loaded.kit.unwrap().pads;
    assert_eq!(pads[0].values["velocity_to_level"], 0.0);
    assert_eq!(pads[0].values["velocity_to_peak"], 1.0);
    assert_eq!(pads[1].values["curve_tension"], 0.0);
    assert_eq!(pads[2].values["curve_tension"], 0.6);
    assert!(!pads[2].values.contains_key("velocity_to_level"));
}

fn state(exciter: i32, marker: bool) -> PluginState {
    PluginState {
        version: String::new(),
        params: [
            ("exciter".to_string(), ParamValue::I32(exciter)),
            ("curve_tension".to_string(), ParamValue::F32(0.6)),
            ("velocity_to_level".to_string(), ParamValue::F32(1.0)),
        ]
        .into_iter()
        .collect(),
        fields: {
            let mut fields = std::collections::BTreeMap::new();
            fields.insert("kit".to_string(), r#"{"pads":[]}"#.to_string());
            fields.insert("position-wander-full-range".to_string(), "true".to_string());
            if marker {
                fields.insert(
                    "gesture-modifiers-all-families".to_string(),
                    "true".to_string(),
                );
            }
            fields
        },
    }
}

fn f32_param(state: &PluginState, id: &str) -> f32 {
    match state.params[id] {
        ParamValue::F32(v) => v,
        ref other => panic!("{id}: {other:?}"),
    }
}

/// Spec "Old project restored by the host".
#[test]
fn an_old_specialty_project_loads_neutral() {
    let mut old = state(13, false);
    crate::Corrosion::filter_state(&mut old);
    assert_eq!(f32_param(&old, "curve_tension"), 0.0);
    assert_eq!(f32_param(&old, "velocity_to_level"), 0.0);
    assert_eq!(f32_param(&old, "velocity_to_peak"), 1.0);
    assert_eq!(old.fields["gesture-modifiers-all-families"], "true");
}

#[test]
fn an_old_friction_project_and_a_new_project_keep_their_values() {
    for (exciter, marker) in [(1, false), (13, true)] {
        let mut s = state(exciter, marker);
        crate::Corrosion::filter_state(&mut s);
        assert_eq!(f32_param(&s, "curve_tension"), 0.6, "exciter {exciter}");
        assert_eq!(f32_param(&s, "velocity_to_level"), 1.0, "exciter {exciter}");
    }
}
