
use super::{exciter_pressure_param, exciter_roughness_param, exciter_speed_param};
use nih_plug::prelude::Param;

#[test]
fn parameter_names_are_unique() {
    // `m01-m04-m05-clarify-parameters` (M4): hosts list parameters by
    // display name, so no two may share one.
    use nih_plug::prelude::Params;
    let params = super::CorrosionParams::default();
    let mut seen = std::collections::BTreeMap::new();
    let mut duplicates = Vec::new();
    for (id, ptr, _) in params.param_map() {
        // SAFETY: the pointers come from `params`, alive for this loop.
        let name = unsafe { ptr.name() }.to_string();
        if let Some(other) = seen.insert(name.clone(), id.clone()) {
            duplicates.push(format!("{name:?} ({other}, {id})"));
        }
    }
    assert!(duplicates.is_empty(), "shared names: {duplicates:?}");
}

/// clap-validator's `param-conversions` (`extend-ci-windows-linux-macos`):
/// a value shown as text, read back and shown again must give the same
/// text, for every parameter. The CLAP wrapper passes normalized values.
#[test]
fn parameter_text_round_trips() {
    use nih_plug::prelude::Params;
    let params = super::CorrosionParams::default();
    // A grid plus the value clap-validator reported, and a few odd ones.
    let mut values: Vec<f32> = (0..=400).map(|i| i as f32 / 400.0).collect();
    values.extend([
        0.117_164_69,
        0.333_333_34,
        0.666_666_7,
        0.123_456_79,
        0.987_654_3,
    ]);
    // And pseudo-random ones, as clap-validator draws.
    let mut state = 0x2545_f491_4f6c_dd1d_u64;
    values.extend((0..20_000).map(|_| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state >> 40) as f32 / (1u64 << 24) as f32
    }));
    let mut failures = Vec::new();
    for (id, ptr, _) in params.param_map() {
        for &v in &values {
            // SAFETY: the pointers come from `params`, alive for this loop.
            let first = unsafe { ptr.normalized_value_to_string(v, true) };
            let Some(back) = (unsafe { ptr.string_to_normalized_value(&first) }) else {
                failures.push(format!("{id}: {first:?} does not parse"));
                break;
            };
            let second = unsafe { ptr.normalized_value_to_string(back, true) };
            if first != second {
                failures.push(format!("{id}: {v} -> {first:?} -> {back} -> {second:?}"));
                break;
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} parameters do not round-trip:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[test]
fn output_is_shown_in_decibels() {
    // M5: Output displays dB, and −inf at zero gain.
    let output = super::CorrosionParams::default().output;
    let shown =
        |gain: f32| output.normalized_value_to_string(output.preview_normalized(gain), true);
    let db = |text: String| -> f32 { text.trim_end_matches(" dB").parse().unwrap() };
    assert!(shown(1.0).ends_with(" dB"), "{}", shown(1.0));
    assert!(db(shown(1.0)).abs() < 0.01, "{}", shown(1.0));
    assert!((db(shown(0.5)) + 6.02).abs() < 0.01, "{}", shown(0.5));
    assert!(shown(0.0).to_lowercase().contains("inf"), "{}", shown(0.0));
}

#[test]
fn output_accepts_typed_decibels() {
    let output = super::CorrosionParams::default().output;
    let normalized = output.string_to_normalized_value("-6").expect("parses");
    let gain = output.preview_plain(normalized);
    assert!((gain - 0.501).abs() < 0.001, "gain {gain}");
}

#[test]
fn output_taper_reaches_the_useful_range() {
    // M5: 0 dB between 50 % and 65 % of the travel, −20 to +6 dB over at
    // least 15 %, and +40 dB still the maximum.
    use nih_plug::util::db_to_gain;
    let output = super::CorrosionParams::default().output;
    let at = |db: f32| output.preview_normalized(db_to_gain(db));
    let unity = at(0.0);
    let span = at(6.0) - at(-20.0);
    println!(
        "0 dB at {unity:.3}, -20..+6 dB spans {span:.3}, -10 dB at {:.3}",
        at(-10.0)
    );
    assert!((0.50..=0.65).contains(&unity), "0 dB at {unity}");
    assert!(span >= 0.15, "-20..+6 dB spans {span}");
    assert!((output.preview_plain(1.0) - db_to_gain(40.0)).abs() < 1e-3);
}

#[test]
fn global_exciter_controls_show_their_factor() {
    let text = |param: &nih_plug::prelude::FloatParam, value: f32| {
        param.normalized_value_to_string(param.preview_normalized(value), false)
    };
    let pressure = exciter_pressure_param(0.5);
    let speed = exciter_speed_param(0.5);
    let roughness = exciter_roughness_param(0.3);
    assert_eq!(text(&pressure, 0.5), "+0.0 dB");
    assert_eq!(text(&pressure, 1.0), "+12.0 dB");
    assert_eq!(text(&speed, 0.5), "×1.00");
    assert_eq!(text(&speed, 1.0), "×2.00");
    assert_eq!(text(&roughness, 0.3), "×1.00");
    assert_eq!(text(&roughness, 0.0), "×0.00");
}

#[test]
fn global_exciter_controls_parse_what_they_show() {
    let parse = |param: &nih_plug::prelude::FloatParam, text: &str| {
        param
            .string_to_normalized_value(text)
            .map(|n| param.preview_plain(n))
    };
    let close = |got: Option<f32>, want: f32| got.is_some_and(|v| (v - want).abs() < 1e-4);
    let pressure = exciter_pressure_param(0.5);
    let speed = exciter_speed_param(0.5);
    let roughness = exciter_roughness_param(0.3);
    // ×4 is +12.04 dB, so +12.0 dB lands just below the maximum.
    assert!(close(parse(&pressure, "+12.0 dB"), 0.998_289));
    assert!(close(parse(&pressure, "0 dB"), 0.5));
    assert!(close(parse(&pressure, "0.25"), 0.25));
    assert!(close(parse(&speed, "×2.00"), 1.0));
    assert!(close(parse(&speed, "x0.5"), 0.0));
    assert!(close(parse(&speed, "0.75"), 0.75));
    assert!(close(parse(&roughness, "×1.00"), 0.3));
    assert!(close(parse(&roughness, "x2"), 0.6));
    assert!(close(parse(&roughness, "0.9"), 0.9));
}
