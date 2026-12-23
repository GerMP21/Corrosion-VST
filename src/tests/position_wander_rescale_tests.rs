
use crate::offline::{OfflineNote, PresetRenderer};
use crate::presets::Preset;
use nih_plug::prelude::Plugin;
use nih_plug::wrapper::state::{ParamValue, PluginState};

fn bowed_plate(wander: f32) -> Preset {
    let mut preset = Preset::from_params("Wander", &crate::CorrosionParams::default());
    preset.exciter = 1;
    preset.object = crate::params::Object::Plate;
    preset.extra.position_wander = wander;
    preset.extra.position_wander_rate = 3.0;
    preset
}

fn render(preset: &Preset) -> Vec<(u32, u32)> {
    PresetRenderer::new(preset)
        .render(&[OfflineNote::on(0, 48, 0.8)], 48_000, 48_000)
        .output
        .iter()
        .map(|&(l, r)| (l.to_bits(), r.to_bits()))
        .collect()
}

/// Spec "The top of the range acts".
#[test]
fn the_top_of_the_wander_range_acts() {
    assert_ne!(render(&bowed_plate(0.9)), render(&bowed_plate(1.0)));
}

/// A preset as written before this change: no marker.
fn old_preset_json(wander: f32) -> String {
    let mut json = serde_json::to_value(bowed_plate(wander)).unwrap();
    json["extra"]
        .as_object_mut()
        .unwrap()
        .remove("position_wander_full_range");
    json.to_string()
}

/// Spec "An old preset keeps its sound": its value is doubled (capped at
/// 1), which is the depth it had; new presets round-trip unchanged.
#[test]
fn an_old_preset_is_doubled_and_a_new_one_round_trips() {
    for (old, expected) in [(0.3, 0.6), (0.8, 1.0), (0.0, 0.0)] {
        let loaded = Preset::from_json_str(&old_preset_json(old)).unwrap();
        assert_eq!(loaded.extra.position_wander, expected, "old {old}");
        assert!(loaded.extra.position_wander_full_range);
    }
    let new = serde_json::to_string(&bowed_plate(0.3)).unwrap();
    assert!(new.contains("position_wander_full_range"), "{new}");
    let loaded = Preset::from_json_str(&new).unwrap();
    assert_eq!(loaded.extra.position_wander, 0.3);
}

/// An old preset's kit pads are doubled too.
#[test]
fn an_old_presets_pads_are_doubled() {
    let mut json: serde_json::Value = serde_json::from_str(&old_preset_json(0.2)).unwrap();
    json["kit"] = serde_json::json!({"pads": [
        {"key": 36, "tune": 0, "level_db": 0.0, "values": {"position_wander": 0.8, "size": 1.0}}
    ]});
    let loaded = Preset::from_json_str(&json.to_string()).unwrap();
    let pad = loaded.kit.unwrap().pads[0].clone();
    assert_eq!(pad.values["position_wander"], 1.0);
    assert_eq!(pad.values["size"], 1.0);
}

/// Spec "An old project keeps its sound" and "New presets round-trip"
/// for host state.
#[test]
fn an_old_project_is_doubled_and_a_new_one_is_left_alone() {
    let kit = r#"{"pads":[{"key":36,"tune":0,"level_db":0.0,"values":{"position_wander":0.8}}]}"#;
    let state = |marker: bool| PluginState {
        version: String::new(),
        params: [
            ("position_wander".to_string(), ParamValue::F32(0.3)),
            ("diode_asymmetry".to_string(), ParamValue::F32(0.25)),
        ]
        .into_iter()
        .collect(),
        fields: {
            let mut fields = std::collections::BTreeMap::new();
            fields.insert("kit".to_string(), kit.to_string());
            // Only the wander migration is under test here.
            fields.insert(
                "gesture-modifiers-all-families".to_string(),
                "true".to_string(),
            );
            if marker {
                fields.insert("position-wander-full-range".to_string(), "true".to_string());
            }
            fields
        },
    };
    let mut old = state(false);
    crate::Corrosion::filter_state(&mut old);
    assert!(matches!(old.params["position_wander"], ParamValue::F32(v) if v == 0.6));
    let pads: crate::kit::KitState = serde_json::from_str(&old.fields["kit"]).unwrap();
    assert_eq!(pads.pads[0].values["position_wander"], 1.0);
    assert_eq!(old.fields["position-wander-full-range"], "true");

    let mut new = state(true);
    crate::Corrosion::filter_state(&mut new);
    assert!(matches!(new.params["position_wander"], ParamValue::F32(v) if v == 0.3));
    assert_eq!(new.fields["kit"], kit);
}
