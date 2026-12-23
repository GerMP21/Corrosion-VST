
use super::{Corrosion, LIMITER_THRESHOLD};
use crate::params::{limiter_mode_param, CorrosionParams};
use nih_plug::prelude::{FloatParam, FloatRange};
use std::sync::Arc;

const SAMPLE_RATE: u32 = 48_000;

/// A full-velocity C4 through the whole plugin path (voices, master
/// drive, post chain, output gain, limiter; `process_block`) at `ceiling`,
/// output `gain` and
/// limiter `mode`: half a second, 48 kHz.
fn render(ceiling: f32, gain: f32, mode: i32) -> Vec<(f32, f32)> {
    let params = CorrosionParams {
        analog_ceiling: FloatParam::new(
            "Analog Ceiling",
            ceiling,
            FloatRange::Linear { min: 0.5, max: 1.0 },
        ),
        limiter_mode: limiter_mode_param(mode),
        output: crate::params::float_param_for_test("Output", gain, 0.0, 100.0),
        // The patch these ceilings were measured on: the default before
        // `default-patch-decay` (BODY 2.62).
        body: crate::params::body_param(2.62),
        ..CorrosionParams::default()
    };
    crate::offline::PresetRenderer::from_params(params)
        .render(
            &[crate::offline::OfflineNote::on(0, 60, 1.0)],
            SAMPLE_RATE,
            SAMPLE_RATE as usize / 2,
        )
        .output
}

fn peak(frames: &[(f32, f32)]) -> f32 {
    frames
        .iter()
        .fold(0.0f32, |m, &(l, r)| m.max(l.abs()).max(r.abs()))
}

#[test]
fn hard_mode_stays_under_a_low_ceiling() {
    let peak = peak(&render(0.5, 4.0, 0));
    assert!(peak <= 0.5, "Hard, ceiling 0.5, gain 4: peak {peak:.4}");
}

#[test]
fn both_limiter_modes_reach_the_same_ceiling() {
    for (mode, name) in [(0, "Hard"), (1, "Lookahead")] {
        let peak = peak(&render(0.7, 4.0, mode));
        assert!(
            (0.65..=0.7).contains(&peak),
            "{name}, ceiling 0.7: peak {peak:.4}, expected 0.65..=0.7"
        );
    }
}

#[test]
fn factory_preset_is_bit_identical_at_the_default_ceiling() {
    let path = &super::c5_measurements::legacy_preset_paths()[0];
    let preset = crate::presets::Preset::load(path).expect("load preset");
    assert_eq!(preset.extra.analog_ceiling, LIMITER_THRESHOLD);
    assert_eq!(preset.extra.limiter_mode, 0);
    let mut plugin = Corrosion {
        params: Arc::new(preset.into_params()),
        ..Corrosion::default()
    };
    let (mode, threshold) = plugin.configure_output_limiters(SAMPLE_RATE);
    let block = super::BlockSetup {
        sample_rate: SAMPLE_RATE,
        width: 1.0,
        limiter_mode: mode,
        limiter_threshold: threshold,
    };
    // Frames after output gain, before the limiter. Output ×4 so the
    // clamp is exercised, not just passed through.
    let frames = super::c5_measurements::render_preset_frames(path, 2.5, 4.0);
    let mut over = 0;
    for &(l, r) in &frames {
        let (ol, or) = plugin.limit_frame(l, r, &block);
        let fixed = (
            l.clamp(-LIMITER_THRESHOLD, LIMITER_THRESHOLD),
            r.clamp(-LIMITER_THRESHOLD, LIMITER_THRESHOLD),
        );
        assert_eq!(
            (ol.to_bits(), or.to_bits()),
            (fixed.0.to_bits(), fixed.1.to_bits()),
            "{}: output differs from a fixed {LIMITER_THRESHOLD} clamp",
            path.display()
        );
        if l.abs() > LIMITER_THRESHOLD || r.abs() > LIMITER_THRESHOLD {
            over += 1;
        }
    }
    assert!(over > 0, "{}: no sample reached the clamp", path.display());
}
