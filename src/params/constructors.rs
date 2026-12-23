//! One constructor per parameter, shared by the live parameters
//! (`CorrosionParams::default`) and `Preset::into_params`, so a value read from a
//! preset displays like the live one.

use super::*;

/// Create a float parameter with deterministic string roundtrips.
///
/// CLAP hosts and validators are allowed to convert normalized values to text,
/// parse that text back, and compare the displayed result. Rust's default float
/// formatting can expose last-digit `f32` rounding differences in that path, so
/// parameters that need plain numeric display use a fixed decimal precision.
fn display_float_param(name: &'static str, value: f32, min: f32, max: f32) -> FloatParam {
    significant_display(FloatParam::new(
        name,
        value,
        FloatRange::Linear { min, max },
    ))
}

/// Significant digits shown for a parameter without a formatter of its own.
/// An `f32` holds about seven; five leave room for the normalized-to-plain
/// conversion, so text read back shows the same text (clap-validator's
/// `param-conversions`, `extend-ci-windows-linux-macos`).
const SHOWN_SIGNIFICANT_DIGITS: i32 = 5;

/// `value` with [`SHOWN_SIGNIFICANT_DIGITS`] significant digits, without
/// trailing zeros: `1100.0438` shows as `1100`, `0.50075006` as `0.50075`.
pub(crate) fn significant_text(value: f32) -> String {
    if value == 0.0 || !value.is_finite() {
        return if value.is_finite() {
            "0".into()
        } else {
            value.to_string()
        };
    }
    let magnitude = value.abs().log10().floor() as i32;
    let decimals = (SHOWN_SIGNIFICANT_DIGITS - 1 - magnitude).max(0) as usize;
    let mut text = format!("{value:.decimals$}");
    if text.contains('.') {
        text = text.trim_end_matches('0').trim_end_matches('.').to_string();
    }
    if text == "-0" {
        text = "0".into();
    }
    text
}

/// Show `param` with [`significant_text`] and read plain numbers back.
fn significant_display(param: FloatParam) -> FloatParam {
    param
        .with_value_to_string(Arc::new(significant_text))
        .with_string_to_value(Arc::new(|string| string.trim().parse().ok()))
}

/// Build the "Size" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn size_param(value: f32) -> FloatParam {
    significant_display(FloatParam::new(
        "Size",
        value.clamp(0.05, 10.0),
        FloatRange::Linear {
            min: 0.05,
            max: 10.0,
        },
    ))
}

/// Build the "Rust" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn rust_param(value: f32) -> FloatParam {
    significant_display(FloatParam::new(
        "Rust",
        value.clamp(0.0, 5.0),
        FloatRange::Linear { min: 0.0, max: 5.0 },
    ))
}

/// Build the "Damage" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn damage_param(value: f32) -> FloatParam {
    significant_display(FloatParam::new(
        "Damage",
        value.clamp(0.0, 10.0),
        FloatRange::Linear {
            min: 0.0,
            max: 10.0,
        },
    ))
}

/// Build the "Drive" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn drive_param(value: f32) -> FloatParam {
    significant_display(FloatParam::new(
        "Drive",
        value.clamp(0.0, 5.0),
        FloatRange::Linear { min: 0.0, max: 5.0 },
    ))
}

/// Build the "Width" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn width_param(value: f32) -> FloatParam {
    significant_display(FloatParam::new(
        "Width",
        value.clamp(-2.0, 3.0),
        FloatRange::Linear {
            min: -2.0,
            max: 3.0,
        },
    ))
}

/// Build the "Body" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn body_param(value: f32) -> FloatParam {
    significant_display(FloatParam::new(
        "Body",
        value.clamp(0.0, 5.0),
        FloatRange::Linear { min: 0.0, max: 5.0 },
    ))
}

/// The UI Scale choices as (index, label, scale factor), in size order:
/// 50 to 150 % in 5 % steps (maintainer, 2026-11-13). The indices are what
/// projects and presets store, so they never change: 0–4 were the original
/// five sizes, 80–95 % were added as 5–8, and the other steps as 9–20.
pub const UI_SCALE_CHOICES: [(i32, &str, f32); 21] = [
    (0, "50%", 0.50),
    (9, "55%", 0.55),
    (10, "60%", 0.60),
    (11, "65%", 0.65),
    (12, "70%", 0.70),
    (1, "75%", 0.75),
    (5, "80%", 0.80),
    (6, "85%", 0.85),
    (7, "90%", 0.90),
    (8, "95%", 0.95),
    (2, "100%", 1.00),
    (13, "105%", 1.05),
    (14, "110%", 1.10),
    (15, "115%", 1.15),
    (16, "120%", 1.20),
    (3, "125%", 1.25),
    (17, "130%", 1.30),
    (18, "135%", 1.35),
    (19, "140%", 1.40),
    (20, "145%", 1.45),
    (4, "150%", 1.50),
];

/// The highest UI Scale index.
const UI_SCALE_MAX_INDEX: i32 = 20;

/// Build the "UI Scale" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn ui_scale_param(value: i32) -> IntParam {
    IntParam::new(
        "UI Scale",
        value.clamp(0, UI_SCALE_MAX_INDEX),
        IntRange::Linear {
            min: 0,
            max: UI_SCALE_MAX_INDEX,
        },
    )
    .with_value_to_string(Arc::new(|value| {
        UI_SCALE_CHOICES
            .iter()
            .find(|(index, _, _)| *index == value)
            .map_or("100%", |(_, name, _)| name)
            .to_string()
    }))
    .with_string_to_value(Arc::new(|string| {
        let string = string.trim();
        UI_SCALE_CHOICES
            .iter()
            .find(|(_, name, _)| *name == string)
            .map(|(index, _, _)| *index)
    }))
}

/// Build the "Attack" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn env_attack_param(value: f32) -> FloatParam {
    significant_display(FloatParam::new(
        "Attack",
        value.clamp(0.001, 2.0),
        FloatRange::Linear {
            min: 0.001,
            max: 2.0,
        },
    ))
}

/// Build the "Decay" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn env_decay_param(value: f32) -> FloatParam {
    significant_display(FloatParam::new(
        "Decay",
        value.clamp(0.01, 5.0),
        FloatRange::Linear {
            min: 0.01,
            max: 5.0,
        },
    ))
}

/// Build the "Sustain" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn env_sustain_param(value: f32) -> FloatParam {
    significant_display(FloatParam::new(
        "Sustain",
        value.clamp(0.0, 1.0),
        FloatRange::Linear { min: 0.0, max: 1.0 },
    ))
}

/// Build the "Release" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn env_release_param(value: f32) -> FloatParam {
    significant_display(FloatParam::new(
        "Release",
        value.clamp(0.01, 5.0),
        FloatRange::Linear {
            min: 0.01,
            max: 5.0,
        },
    ))
}

/// Build the "Onset Time" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn mseg_onset_param(value: f32) -> FloatParam {
    significant_display(FloatParam::new(
        "Onset Time",
        value.clamp(0.001, 1.0),
        FloatRange::Linear {
            min: 0.001,
            max: 1.0,
        },
    ))
}

/// Build the "MSEG Attack" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn mseg_attack_param(value: f32) -> FloatParam {
    significant_display(FloatParam::new(
        "MSEG Attack",
        value.clamp(0.001, 2.0),
        FloatRange::Linear {
            min: 0.001,
            max: 2.0,
        },
    ))
}

/// Build the "Hold" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn mseg_hold_param(value: f32) -> FloatParam {
    significant_display(FloatParam::new(
        "Hold",
        value.clamp(0.0, 2.0),
        FloatRange::Linear { min: 0.0, max: 2.0 },
    ))
}

/// Build the "MSEG Decay" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn mseg_decay_param(value: f32) -> FloatParam {
    significant_display(FloatParam::new(
        "MSEG Decay",
        value.clamp(0.01, 5.0),
        FloatRange::Linear {
            min: 0.01,
            max: 5.0,
        },
    ))
}

/// Build the "MSEG Sustain" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn mseg_sustain_param(value: f32) -> FloatParam {
    significant_display(FloatParam::new(
        "MSEG Sustain",
        value.clamp(0.0, 1.0),
        FloatRange::Linear { min: 0.0, max: 1.0 },
    ))
}

/// Build the "MSEG Release" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn mseg_release_param(value: f32) -> FloatParam {
    significant_display(FloatParam::new(
        "MSEG Release",
        value.clamp(0.01, 5.0),
        FloatRange::Linear {
            min: 0.01,
            max: 5.0,
        },
    ))
}

/// Build the "Release Snap" parameter, shared by the live parameters and
/// `Preset::into_params` (`add-release-snap`).
pub(crate) fn release_snap_param(value: f32) -> FloatParam {
    significant_display(FloatParam::new(
        "Release Snap",
        value.clamp(0.0, 1.0),
        FloatRange::Linear { min: 0.0, max: 1.0 },
    ))
}

/// Build the "Env Amount" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn env_amount_param(value: f32) -> FloatParam {
    significant_display(FloatParam::new(
        "Env Amount",
        value.clamp(0.0, 1.0),
        FloatRange::Linear { min: 0.0, max: 1.0 },
    ))
}

/// Build the "Velocity To Peak" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn velocity_to_peak_param(value: f32) -> FloatParam {
    significant_display(FloatParam::new(
        "Velocity To Peak",
        value.clamp(0.0, 1.0),
        FloatRange::Linear { min: 0.0, max: 1.0 },
    ))
}

/// Build the "Loop Mode" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn loop_mode_param(value: i32) -> IntParam {
    IntParam::new(
        "Loop Mode",
        value.clamp(0, 2),
        IntRange::Linear { min: 0, max: 2 },
    )
}

/// Build the "Loop Start Stage" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn loop_start_stage_param(value: i32) -> IntParam {
    IntParam::new(
        "Loop Start Stage",
        value.clamp(0, 5),
        IntRange::Linear { min: 0, max: 5 },
    )
}

/// Build the "Loop End Stage" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn loop_end_stage_param(value: i32) -> IntParam {
    IntParam::new(
        "Loop End Stage",
        value.clamp(0, 5),
        IntRange::Linear { min: 0, max: 5 },
    )
}

/// Build the "Global Time Scale" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn global_time_scale_param(value: f32) -> FloatParam {
    significant_display(FloatParam::new(
        "Global Time Scale",
        value.clamp(0.1, 10.0),
        FloatRange::Linear {
            min: 0.1,
            max: 10.0,
        },
    ))
}

/// Build the "Velocity To Level" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn velocity_to_level_param(value: f32) -> FloatParam {
    significant_display(FloatParam::new(
        "Velocity To Level",
        value.clamp(0.0, 1.0),
        FloatRange::Linear { min: 0.0, max: 1.0 },
    ))
}

/// Build the "Velocity To Time" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn velocity_to_time_param(value: f32) -> FloatParam {
    significant_display(FloatParam::new(
        "Velocity To Time",
        value.clamp(0.0, 1.0),
        FloatRange::Linear { min: 0.0, max: 1.0 },
    ))
}

/// Build the "Curve Tension" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn curve_tension_param(value: f32) -> FloatParam {
    significant_display(FloatParam::new(
        "Curve Tension",
        value.clamp(-1.0, 1.0),
        FloatRange::Linear {
            min: -1.0,
            max: 1.0,
        },
    ))
}

/// Build the "Hand Mass" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn hand_mass_param(value: f32) -> FloatParam {
    display_float_param("Hand Mass", value.clamp(0.4, 3.0), 0.4, 3.0)
}

/// Build the "Flesh Stiffness" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn flesh_stiffness_param(value: f32) -> FloatParam {
    display_float_param("Flesh Stiffness", value.clamp(0.05, 0.8), 0.05, 0.8)
}

/// Build the "Flesh Damping" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn flesh_damping_param(value: f32) -> FloatParam {
    display_float_param("Flesh Damping", value.clamp(0.3, 1.8), 0.3, 1.8)
}

/// Build the "Mute Decay" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn mute_decay_param(value: f32) -> FloatParam {
    display_float_param("Mute Decay", value.clamp(0.85, 0.999), 0.85, 0.999)
}

/// Build the "Mallet Mass" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn mallet_mass_param(value: f32) -> FloatParam {
    display_float_param("Mallet Mass", value.clamp(0.4, 3.5), 0.4, 3.5)
}

/// Build the "Felt Softness" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn felt_softness_param(value: f32) -> FloatParam {
    display_float_param("Felt Softness", value.clamp(0.1, 1.3), 0.1, 1.3)
}

/// Build the "Core Hardness" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn core_hardness_param(value: f32) -> FloatParam {
    display_float_param("Core Hardness", value.clamp(0.5, 4.5), 0.5, 4.5)
}

/// Build the "Compression Curve" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn compression_curve_param(value: f32) -> FloatParam {
    display_float_param("Compression Curve", value.clamp(2.0, 5.0), 2.0, 5.0)
}

/// Build the "Material Stiffness" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn material_stiffness_param(value: f32) -> FloatParam {
    display_float_param("Material Stiffness", value.clamp(0.5, 5.0), 0.5, 5.0)
}

/// Build the "Impact Damping" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn impact_damping_param(value: f32) -> FloatParam {
    display_float_param("Impact Damping", value.clamp(0.1, 1.3), 0.1, 1.3)
}

/// Build the "Stick Mass" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn stick_mass_param(value: f32) -> FloatParam {
    display_float_param("Stick Mass", value.clamp(0.05, 1.25), 0.05, 1.25)
}

/// Build the "Tip Stiffness" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn tip_stiffness_param(value: f32) -> FloatParam {
    display_float_param("Tip Stiffness", value.clamp(0.8, 6.8), 0.8, 6.8)
}

/// Build the "Restitution Bounciness" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn restitution_bounciness_param(value: f32) -> FloatParam {
    display_float_param("Restitution Bounciness", value.clamp(0.2, 0.9), 0.2, 0.9)
}

/// Build the "Micro Bounce Limit" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn micro_bounce_limit_param(value: f32) -> FloatParam {
    display_float_param("Micro Bounce Limit", value.clamp(2.0, 8.0), 2.0, 8.0)
}

/// Build the "Wire Density" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn wire_density_param(value: f32) -> FloatParam {
    display_float_param("Wire Density", value.clamp(10.0, 130.0), 10.0, 130.0)
}

/// Build the "Spread Duration" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn spread_duration_param(value: f32) -> FloatParam {
    display_float_param("Spread Duration", value.clamp(10.0, 250.0), 10.0, 250.0)
}

/// Build the "Brush Wire Stiffness" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn brush_wire_stiffness_param(value: f32) -> FloatParam {
    display_float_param("Brush Wire Stiffness", value.clamp(0.0, 1.0), 0.0, 1.0)
}

/// Build the "Amplitude Randomization" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn amplitude_randomization_param(value: f32) -> FloatParam {
    display_float_param("Amplitude Randomization", value.clamp(0.0, 1.0), 0.0, 1.0)
}

/// Build the "Pipe Mass" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn pipe_mass_param(value: f32) -> FloatParam {
    display_float_param("Pipe Mass", value.clamp(0.4, 2.6), 0.4, 2.6)
}

/// Build the "Metal Stiffness" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn metal_stiffness_param(value: f32) -> FloatParam {
    display_float_param("Metal Stiffness", value.clamp(0.5, 5.5), 0.5, 5.5)
}

/// Build the "Pipe Pitch" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn pipe_pitch_param(value: f32) -> FloatParam {
    display_float_param("Pipe Pitch", value.clamp(0.5, 2.5), 0.5, 2.5)
}

/// Build the "Pipe Ring Decay" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn pipe_ring_decay_param(value: f32) -> FloatParam {
    display_float_param("Pipe Ring Decay", value.clamp(0.96, 0.999), 0.96, 0.999)
}

/// Build the "Link Count" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn link_count_param(value: f32) -> FloatParam {
    display_float_param("Link Count", value.clamp(3.0, 15.0), 3.0, 15.0)
}

/// Build the "Chain Mass" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn chain_mass_param(value: f32) -> FloatParam {
    display_float_param("Chain Mass", value.clamp(0.2, 1.4), 0.2, 1.4)
}

/// Build the "Drop Envelope Spread" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn drop_envelope_spread_param(value: f32) -> FloatParam {
    display_float_param(
        "Drop Envelope Spread",
        value.clamp(40.0, 400.0),
        40.0,
        400.0,
    )
}

/// Build the "Internal Rattle" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn internal_rattle_param(value: f32) -> FloatParam {
    display_float_param("Internal Rattle", value.clamp(0.0, 1.0), 0.0, 1.0)
}

/// Build the "Rattle Color" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn rattle_color_param(value: f32) -> FloatParam {
    display_float_param("Rattle Color", value.clamp(0.0, 1.0), 0.0, 1.0)
}

/// Build the "Bow Pressure" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn bow_pressure_param(value: f32) -> FloatParam {
    display_float_param("Bow Pressure", value.clamp(0.2, 2.0), 0.2, 2.0)
}

/// Build the "Bow Speed" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn bow_speed_param(value: f32) -> FloatParam {
    display_float_param("Bow Speed", value.clamp(0.1, 2.0), 0.1, 2.0)
}

/// Build the "Rosin Grip" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn rosin_grip_param(value: f32) -> FloatParam {
    display_float_param("Rosin Grip", value.clamp(0.05, 1.5), 0.05, 1.5)
}

/// Build the "Slip Curve" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn slip_curve_param(value: f32) -> FloatParam {
    display_float_param("Slip Curve", value.clamp(0.05, 1.5), 0.05, 1.5)
}

/// Build the "Scrape Speed" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn scrape_speed_param(value: f32) -> FloatParam {
    display_float_param("Scrape Speed", value.clamp(0.1, 2.5), 0.1, 2.5)
}

/// Build the "Point Pressure" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn point_pressure_param(value: f32) -> FloatParam {
    display_float_param("Point Pressure", value.clamp(0.1, 1.5), 0.1, 1.5)
}

/// Build the "Chatter Pitch" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn chatter_pitch_param(value: f32) -> FloatParam {
    display_float_param("Chatter Pitch", value.clamp(0.1, 1.5), 0.1, 1.5)
}

/// Build the "Chatter Damping" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn chatter_damping_param(value: f32) -> FloatParam {
    display_float_param("Chatter Damping", value.clamp(0.1, 0.9), 0.1, 0.9)
}

/// Build the "Grind Speed" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn grind_speed_param(value: f32) -> FloatParam {
    display_float_param("Grind Speed", value.clamp(0.1, 2.5), 0.1, 2.5)
}

/// Build the "Grind Pressure" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn grind_pressure_param(value: f32) -> FloatParam {
    display_float_param("Grind Pressure", value.clamp(0.1, 1.9), 0.1, 1.9)
}

/// Build the "Surface Grit" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn surface_grit_param(value: f32) -> FloatParam {
    display_float_param("Surface Grit", value.clamp(0.0, 1.0), 0.0, 1.0)
}

/// Build the "Grit Color" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn grit_color_param(value: f32) -> FloatParam {
    display_float_param("Grit Color", value.clamp(0.0, 1.0), 0.0, 1.0)
}

/// Build the "Drag Speed" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn drag_speed_param(value: f32) -> FloatParam {
    display_float_param("Drag Speed", value.clamp(0.1, 2.5), 0.1, 2.5)
}

/// Build the "Ridge Spacing" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn ridge_spacing_param(value: f32) -> FloatParam {
    display_float_param("Ridge Spacing", value.clamp(0.01, 0.2), 0.01, 0.2)
}

/// Build the "Ridge Depth" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn ridge_depth_param(value: f32) -> FloatParam {
    display_float_param("Ridge Depth", value.clamp(0.0, 2.0), 0.0, 2.0)
}

/// Build the "Exciter Mass" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn drag_exciter_mass_param(value: f32) -> FloatParam {
    display_float_param("Exciter Mass", value.clamp(0.2, 2.0), 0.2, 2.0)
}

/// Build the "Pull Speed" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn pull_speed_param(value: f32) -> FloatParam {
    display_float_param("Pull Speed", value.clamp(0.05, 1.55), 0.05, 1.55)
}

/// Build the "Break Threshold" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn break_threshold_param(value: f32) -> FloatParam {
    display_float_param("Break Threshold", value.clamp(0.1, 1.6), 0.1, 1.6)
}

/// Build the "Slip Stochasticity" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn slip_stochasticity_param(value: f32) -> FloatParam {
    display_float_param("Slip Stochasticity", value.clamp(0.0, 1.0), 0.0, 1.0)
}

/// Build the "Creak Sharpness" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn creak_sharpness_param(value: f32) -> FloatParam {
    display_float_param("Creak Sharpness", value.clamp(0.2, 1.4), 0.2, 1.4)
}

/// Build the "Air Pressure" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn air_pressure_param(value: f32) -> FloatParam {
    display_float_param("Air Pressure", value.clamp(0.1, 2.1), 0.1, 2.1)
}

/// Build the "Nozzle Width" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn nozzle_width_param(value: f32) -> FloatParam {
    display_float_param("Nozzle Width", value.clamp(0.1, 1.6), 0.1, 1.6)
}

/// Build the "Turbulence Chaos" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn turbulence_chaos_param(value: f32) -> FloatParam {
    display_float_param("Turbulence Chaos", value.clamp(0.0, 2.0), 0.0, 2.0)
}

/// Build the "Mains Frequency" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn mains_frequency_param(value: f32) -> FloatParam {
    display_float_param("Mains Frequency", value.clamp(40.0, 120.0), 40.0, 120.0)
}

/// Build the "Coil Proximity" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn coil_proximity_param(value: f32) -> FloatParam {
    display_float_param("Coil Proximity", value.clamp(0.0, 2.0), 0.0, 2.0)
}

/// Build the "Voltage Sag" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn voltage_sag_param(value: f32) -> FloatParam {
    display_float_param("Voltage Sag", value.clamp(0.0, 2.0), 0.0, 2.0)
}

/// Build the "Pull Distance" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn pull_distance_param(value: f32) -> FloatParam {
    display_float_param("Pull Distance", value.clamp(0.1, 1.5), 0.1, 1.5)
}

/// Build the "Hook Stiffness" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn hook_stiffness_param(value: f32) -> FloatParam {
    display_float_param("Hook Stiffness", value.clamp(0.2, 2.2), 0.2, 2.2)
}

/// Build the "Snap Force" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn snap_force_param(value: f32) -> FloatParam {
    display_float_param("Snap Force", value.clamp(0.1, 2.0), 0.1, 2.0)
}

/// Build the "Flow Rate" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn flow_rate_param(value: f32) -> FloatParam {
    display_float_param("Flow Rate", value.clamp(0.1, 3.1), 0.1, 3.1)
}

/// Build the "Particle Mass" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn particle_mass_param(value: f32) -> FloatParam {
    display_float_param("Particle Mass", value.clamp(0.05, 1.0), 0.05, 1.0)
}

/// Build the "Mass Variance" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn mass_variance_param(value: f32) -> FloatParam {
    display_float_param("Mass Variance", value.clamp(0.0, 2.0), 0.0, 2.0)
}

/// Build the "Strike Position" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn strike_position_param(value: f32) -> FloatParam {
    significant_display(FloatParam::new(
        "Strike Position",
        value.clamp(0.0, 1.0),
        FloatRange::Linear { min: 0.0, max: 1.0 },
    ))
}

/// Build the "Coupling Stiffness" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn coupling_stiffness_param(value: f32) -> FloatParam {
    significant_display(FloatParam::new(
        "Coupling Stiffness",
        value.clamp(0.0, 1.0),
        FloatRange::Linear { min: 0.0, max: 1.0 },
    ))
}

/// Build the "Position Wander" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn position_wander_param(value: f32) -> FloatParam {
    significant_display(FloatParam::new(
        "Position Wander",
        value.clamp(0.0, 1.0),
        FloatRange::Linear { min: 0.0, max: 1.0 },
    ))
}

/// Build the "Position Envelope" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn position_envelope_param(value: f32) -> FloatParam {
    significant_display(FloatParam::new(
        "Position Envelope",
        value.clamp(0.0, 1.0),
        FloatRange::Linear { min: 0.0, max: 1.0 },
    ))
}

/// Build the "Fundamental Anchor" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn fundamental_anchor_param(value: f32) -> FloatParam {
    significant_display(FloatParam::new(
        "Fundamental Anchor",
        value.clamp(0.0, 1.0),
        FloatRange::Linear { min: 0.0, max: 1.0 },
    ))
}

/// Build the "Damping" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn res_damping_param(value: f32) -> FloatParam {
    significant_display(FloatParam::new(
        "Damping",
        value.clamp(0.0, 1.0),
        FloatRange::Linear { min: 0.0, max: 1.0 },
    ))
}

/// Build the "Resonator Brightness" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn res_brightness_param(value: f32) -> FloatParam {
    significant_display(FloatParam::new(
        "Resonator Brightness",
        value.clamp(0.0, 1.0),
        FloatRange::Linear { min: 0.0, max: 1.0 },
    ))
}

/// Build the "Thickness" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn thickness_param(value: f32) -> FloatParam {
    significant_display(FloatParam::new(
        "Thickness",
        value.clamp(0.0, 1.0),
        FloatRange::Linear { min: 0.0, max: 1.0 },
    ))
}

/// Build the "Heat" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn heat_param(value: f32) -> FloatParam {
    significant_display(FloatParam::new(
        "Heat",
        value.clamp(0.0, 1.0),
        FloatRange::Linear { min: 0.0, max: 1.0 },
    ))
}

/// Build the "Sludge" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn sludge_param(value: f32) -> FloatParam {
    significant_display(FloatParam::new(
        "Sludge",
        value.clamp(0.0, 1.0),
        FloatRange::Linear { min: 0.0, max: 1.0 },
    ))
}

/// Build the "Pipe Diameter" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn pipe_diameter_param(value: f32) -> FloatParam {
    significant_display(FloatParam::new(
        "Pipe Diameter",
        value.clamp(0.0, 1.0),
        FloatRange::Linear { min: 0.0, max: 1.0 },
    ))
}

/// Build the "Plate Aspect" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn plate_aspect_param(value: f32) -> FloatParam {
    significant_display(FloatParam::new(
        "Plate Aspect",
        value.clamp(0.1, 4.0),
        FloatRange::Linear { min: 0.1, max: 4.0 },
    ))
}

/// Build the "Plate Stiffness" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn plate_stiffness_param(value: f32) -> FloatParam {
    significant_display(FloatParam::new(
        "Plate Stiffness",
        value.clamp(0.25, 3.0),
        FloatRange::Linear {
            min: 0.25,
            max: 3.0,
        },
    ))
}

/// Build the "Tank Volume" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn tank_volume_param(value: f32) -> FloatParam {
    significant_display(FloatParam::new(
        "Tank Volume",
        value.clamp(0.0, 1.0),
        FloatRange::Linear { min: 0.0, max: 1.0 },
    ))
}

/// Build the "Cavity Mix" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn tank_cavity_mix_param(value: f32) -> FloatParam {
    significant_display(FloatParam::new(
        "Cavity Mix",
        value.clamp(0.0, 1.0),
        FloatRange::Linear { min: 0.0, max: 1.0 },
    ))
}

/// Build the "Link Mass" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn chain_link_mass_param(value: f32) -> FloatParam {
    significant_display(FloatParam::new(
        "Link Mass",
        value.clamp(0.1, 1.0),
        FloatRange::Linear { min: 0.1, max: 1.0 },
    ))
}

/// Build the "Instability" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn chain_instability_param(value: f32) -> FloatParam {
    significant_display(FloatParam::new(
        "Instability",
        value.clamp(0.0, 1.0),
        FloatRange::Linear { min: 0.0, max: 1.0 },
    ))
}

/// Build the "Shear Density" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn beam_shear_param(value: f32) -> FloatParam {
    significant_display(FloatParam::new(
        "Shear Density",
        value.clamp(0.0, 1.0),
        FloatRange::Linear { min: 0.0, max: 1.0 },
    ))
}

/// Build the "Braid Stiffness" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn cable_braid_param(value: f32) -> FloatParam {
    significant_display(FloatParam::new(
        "Braid Stiffness",
        value.clamp(0.0, 1.0),
        FloatRange::Linear { min: 0.0, max: 1.0 },
    ))
}

/// Build the "Tension Drop" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn cable_tension_drop_param(value: f32) -> FloatParam {
    significant_display(FloatParam::new(
        "Tension Drop",
        value.clamp(0.0, 1.0),
        FloatRange::Linear { min: 0.0, max: 1.0 },
    ))
}

/// Build the "Dispersion Chirp" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn spring_dispersion_param(value: f32) -> FloatParam {
    significant_display(FloatParam::new(
        "Dispersion Chirp",
        value.clamp(0.0, 1.0),
        FloatRange::Linear { min: 0.0, max: 1.0 },
    ))
}

/// Build the "Spring Slosh" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn spring_slosh_param(value: f32) -> FloatParam {
    significant_display(FloatParam::new(
        "Spring Slosh",
        value.clamp(0.0, 1.0),
        FloatRange::Linear { min: 0.0, max: 1.0 },
    ))
}

/// Build the "Metal Thinness" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn sheet_thinness_param(value: f32) -> FloatParam {
    significant_display(FloatParam::new(
        "Metal Thinness",
        value.clamp(0.0, 1.0),
        FloatRange::Linear { min: 0.0, max: 1.0 },
    ))
}

/// Build the "Tooth Dissonance" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn cog_dissonance_param(value: f32) -> FloatParam {
    significant_display(FloatParam::new(
        "Tooth Dissonance",
        value.clamp(0.0, 1.0),
        FloatRange::Linear { min: 0.0, max: 1.0 },
    ))
}

/// Build the "Filter Cutoff" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn filter_cutoff_param(value: f32) -> FloatParam {
    significant_display(FloatParam::new(
        "Filter Cutoff",
        value.clamp(20.0, 20000.0),
        FloatRange::Skewed {
            min: 20.0,
            max: 20000.0,
            factor: 0.5,
        },
    ))
}

/// Build the "Filter Resonance" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn filter_resonance_param(value: f32) -> FloatParam {
    significant_display(FloatParam::new(
        "Filter Resonance",
        value.clamp(0.0, 1.0),
        FloatRange::Linear { min: 0.0, max: 1.0 },
    ))
}

/// Build the "Component Tolerance" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn component_tolerance_param(value: f32) -> FloatParam {
    significant_display(FloatParam::new(
        "Component Tolerance",
        value.clamp(0.0, 1.0),
        FloatRange::Linear { min: 0.0, max: 1.0 },
    ))
}

/// Build the "Drive Amount" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn drive_amount_param(value: f32) -> FloatParam {
    significant_display(FloatParam::new(
        "Drive Amount",
        value.clamp(0.0, 5.0),
        FloatRange::Linear { min: 0.0, max: 5.0 },
    ))
}

/// Build the "Bias Starvation" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn bias_starvation_param(value: f32) -> FloatParam {
    significant_display(FloatParam::new(
        "Bias Starvation",
        value.clamp(0.0, 1.0),
        FloatRange::Linear { min: 0.0, max: 1.0 },
    ))
}

/// Build the "Chaos Depth" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn chaos_depth_param(value: f32) -> FloatParam {
    significant_display(FloatParam::new(
        "Chaos Depth",
        value.clamp(0.0, 1.0),
        FloatRange::Linear { min: 0.0, max: 1.0 },
    ))
}

/// Build the "Spread Width" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn spread_width_param(value: f32) -> FloatParam {
    significant_display(FloatParam::new(
        "Spread Width",
        value.clamp(0.0, 1.0),
        FloatRange::Linear { min: 0.0, max: 1.0 },
    ))
}

/// Build the "Listener Proximity" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn listener_proximity_param(value: f32) -> FloatParam {
    significant_display(FloatParam::new(
        "Listener Proximity",
        value.clamp(0.0, 1.0),
        FloatRange::Linear { min: 0.0, max: 1.0 },
    ))
}

/// Build the "Chassis Material" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn chassis_material_param(value: f32) -> FloatParam {
    significant_display(FloatParam::new(
        "Chassis Material",
        value.clamp(0.0, 1.0),
        FloatRange::Linear { min: 0.0, max: 1.0 },
    ))
}

/// Build the "Chassis Volume" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn chassis_volume_param(value: f32) -> FloatParam {
    significant_display(FloatParam::new(
        "Chassis Volume",
        value.clamp(0.0, 1.0),
        FloatRange::Linear { min: 0.0, max: 1.0 },
    ))
}

/// Build the "Space Mode" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn space_mode_param(value: i32) -> IntParam {
    IntParam::new(
        "Space Mode",
        value.clamp(0, 3),
        IntRange::Linear { min: 0, max: 3 },
    )
}

/// Build the "Space Amount" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn space_amount_param(value: f32) -> FloatParam {
    significant_display(FloatParam::new(
        "Space Amount",
        value.clamp(0.0, 1.0),
        FloatRange::Linear { min: 0.0, max: 1.0 },
    ))
}

/// Build the "Factory Size" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn factory_size_param(value: f32) -> FloatParam {
    significant_display(FloatParam::new(
        "Factory Size",
        value.clamp(0.0, 1.0),
        FloatRange::Linear { min: 0.0, max: 1.0 },
    ))
}

/// Build the "Machinery Clutter" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn machinery_clutter_param(value: f32) -> FloatParam {
    significant_display(FloatParam::new(
        "Machinery Clutter",
        value.clamp(0.0, 1.0),
        FloatRange::Linear { min: 0.0, max: 1.0 },
    ))
}

/// Build the "Wall Impedance" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn wall_impedance_param(value: f32) -> FloatParam {
    significant_display(FloatParam::new(
        "Wall Impedance",
        value.clamp(0.0, 1.0),
        FloatRange::Linear { min: 0.0, max: 1.0 },
    ))
}

/// Build the "Spring Tension" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn spring_tension_param(value: f32) -> FloatParam {
    significant_display(FloatParam::new(
        "Spring Tension",
        value.clamp(0.0, 1.0),
        FloatRange::Linear { min: 0.0, max: 1.0 },
    ))
}

/// Build the "Spring Wire Stiffness" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn wire_stiffness_param(value: f32) -> FloatParam {
    significant_display(FloatParam::new(
        "Spring Wire Stiffness",
        value.clamp(0.0, 1.0),
        FloatRange::Linear { min: 0.0, max: 1.0 },
    ))
}

/// Build the "Spring Tank Size" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn spring_tank_size_param(value: f32) -> FloatParam {
    significant_display(FloatParam::new(
        "Spring Tank Size",
        value.clamp(0.0, 1.0),
        FloatRange::Linear { min: 0.0, max: 1.0 },
    ))
}

/// Build the "Delay Time" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn delay_time_param(value: f32) -> FloatParam {
    significant_display(FloatParam::new(
        "Delay Time",
        value.clamp(0.0, 1.0),
        FloatRange::Linear { min: 0.0, max: 1.0 },
    ))
}

/// Build the "Machinery Movement" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn machinery_movement_param(value: f32) -> FloatParam {
    significant_display(FloatParam::new(
        "Machinery Movement",
        value.clamp(0.0, 1.0),
        FloatRange::Linear { min: 0.0, max: 1.0 },
    ))
}

/// Build the "High Frequency Damping" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn high_frequency_damping_param(value: f32) -> FloatParam {
    significant_display(FloatParam::new(
        "High Frequency Damping",
        value.clamp(0.0, 1.0),
        FloatRange::Linear { min: 0.0, max: 1.0 },
    ))
}

/// Build the "Analog Ceiling" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn analog_ceiling_param(value: f32) -> FloatParam {
    significant_display(FloatParam::new(
        "Analog Ceiling",
        value.clamp(0.5, 1.0),
        FloatRange::Linear { min: 0.5, max: 1.0 },
    ))
}

/// Build the "Diode Softness" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn diode_softness_param(value: f32) -> FloatParam {
    significant_display(FloatParam::new(
        "Diode Softness",
        value.clamp(0.0, 1.0),
        FloatRange::Linear { min: 0.0, max: 1.0 },
    ))
}

/// Build the "Mass" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn macro_mass_param(value: f32) -> FloatParam {
    significant_display(FloatParam::new(
        "Mass",
        value.clamp(0.0, 1.0),
        FloatRange::Linear { min: 0.0, max: 1.0 },
    ))
}

/// Build the "Corrosion" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn macro_corrosion_param(value: f32) -> FloatParam {
    significant_display(FloatParam::new(
        "Corrosion",
        value.clamp(0.0, 1.0),
        FloatRange::Linear { min: 0.0, max: 1.0 },
    ))
}

/// Build the "Violence" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn macro_violence_param(value: f32) -> FloatParam {
    significant_display(FloatParam::new(
        "Violence",
        value.clamp(0.0, 1.0),
        FloatRange::Linear { min: 0.0, max: 1.0 },
    ))
}

/// Build the "Macro Brightness" parameter, shared by the live parameters and
/// `Preset::into_params` (`m10-m18-tidy-dead-code-and-docs`).
pub(crate) fn macro_brightness_param(value: f32) -> FloatParam {
    significant_display(FloatParam::new(
        "Macro Brightness",
        value.clamp(0.0, 1.0),
        FloatRange::Linear { min: 0.0, max: 1.0 },
    ))
}
