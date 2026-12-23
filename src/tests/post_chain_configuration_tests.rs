
use super::Corrosion;
use crate::offline::{OfflineNote, PresetRenderer};
use crate::presets::Preset;
use nih_plug::prelude::Plugin;
use std::sync::Arc;

const SR: u32 = 48_000;
const BLOCK: usize = crate::offline::OFFLINE_BLOCK_SIZE;

fn frame_bits(frames: &[(f32, f32)]) -> Vec<(u32, u32)> {
    frames
        .iter()
        .map(|&(l, r)| (l.to_bits(), r.to_bits()))
        .collect()
}

/// Spec "Steady settings are bit-identical": Space, BODY above 0, master
/// drive, Component Tolerance 0, 16 notes in 512-sample blocks.
#[test]
fn steady_settings_render_identically_without_per_block_reconfiguration() {
    let mut preset = Preset::from_params("Steady", &crate::CorrosionParams::default());
    preset.body = 2.0;
    preset.drive = 1.2;
    preset.extra.component_tolerance = 0.0;
    preset.extra.space_mode = 1;
    preset.extra.space_amount = 0.4;
    let notes: Vec<OfflineNote> = (52..68)
        .map(|note| OfflineNote::on(0, note, 0.85))
        .collect();
    let render = |every_block: bool| {
        let mut renderer = PresetRenderer::new(&preset);
        renderer.plugin_mut().reconfigure_every_block = every_block;
        renderer.render(&notes, SR, 24_000).output
    };
    assert_eq!(
        frame_bits(&render(false)),
        frame_bits(&render(true)),
        "the steady render moved without the per-block reconfiguration"
    );
}

/// A plugin whose post chain has been configured by one block at `rate`.
fn configured_at(rate: u32) -> Corrosion {
    let mut preset = Preset::from_params("Rate", &crate::CorrosionParams::default());
    preset.body = 2.0;
    preset.extra.space_mode = 3;
    preset.extra.space_amount = 0.5;
    preset.extra.component_tolerance = 0.0;
    let mut plugin = Corrosion {
        params: Arc::new(preset.into_params()),
        ..Corrosion::default()
    };
    plugin.reset();
    plugin.begin_block(rate, None);
    plugin
}

/// Spec "A rate change still takes effect": after a block at 96 kHz the
/// chain matches one configured at 96 kHz from new.
#[test]
fn a_rate_change_reconfigures_the_post_chain() {
    let mut changed = configured_at(SR);
    for _ in 0..3 {
        changed.begin_block(SR, None);
    }
    changed.begin_block(96_000, None);
    let mut fresh = configured_at(96_000);
    let run = |plugin: &mut Corrosion| {
        plugin.post_chain.reset();
        plugin.begin_block(96_000, None);
        (0..9_600)
            .map(|i| {
                let x = 0.4 * (std::f32::consts::TAU * 220.0 * i as f32 / 96_000.0).sin();
                plugin.post_chain.process(x, x)
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(frame_bits(&run(&mut changed)), frame_bits(&run(&mut fresh)));
}

/// The largest sample-to-sample step of the chain's left output around
/// a control change made between blocks, as the host automates: before
/// it (the last 0.5 s), in the second after it, and 3–4 s after it.
/// The plugin's own per-block configuration runs (`begin_block`).
fn steps_through_the_plugin(
    before: impl Fn(&mut Preset),
    after: impl Fn(&mut Preset),
) -> (f32, f32, f32) {
    let make = |f: &dyn Fn(&mut Preset)| {
        let mut preset = Preset::from_params("Glide", &crate::CorrosionParams::default());
        preset.body = 0.0;
        preset.extra.space_amount = 1.0;
        preset.extra.spread_width = 0.0;
        preset.extra.analog_ceiling = 1.0;
        preset.extra.diode_asymmetry = 0.0;
        f(&mut preset);
        Arc::new(preset.into_params())
    };
    let mut plugin = Corrosion {
        params: make(&before),
        ..Corrosion::default()
    };
    plugin.reset();
    let change_block = 141; // sample 72 192, 1.5 s in
    let mut out = Vec::new();
    for block in 0..516 {
        if block == change_block {
            plugin.params = make(&after);
        }
        plugin.begin_block(SR, None);
        for i in block * BLOCK..(block + 1) * BLOCK {
            let x = 0.5 * (std::f32::consts::TAU * 203.0 * i as f32 / SR as f32).sin();
            out.push(plugin.post_chain.process(x, x).0);
        }
    }
    let step = |xs: &[f32]| {
        xs.windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0.0, f32::max)
    };
    let at = change_block * BLOCK;
    (
        step(&out[at - 24_000..at]),
        step(&out[at - 1..at + 48_000]),
        step(&out[at + 144_000..at + 192_000]),
    )
}

/// The delay-length glides reach the plugin: automating Delay Time
/// between blocks bends the repeats instead of jumping them. The echo's
/// bound, as its unit test (spec "Echo Delay Time jump").
#[test]
fn delay_time_automation_glides_through_the_plugin() {
    let (before, transient, _) = steps_through_the_plugin(
        |p| {
            p.extra.space_mode = 3;
            p.extra.delay_time = 0.25;
            p.extra.machinery_movement = 0.0;
            p.extra.high_frequency_damping = 0.0;
        },
        |p| {
            p.extra.space_mode = 3;
            p.extra.delay_time = 0.75;
            p.extra.machinery_movement = 0.0;
            p.extra.high_frequency_damping = 0.0;
        },
    );
    assert!(
        transient <= 2.5 * before,
        "Delay Time through the plugin: step {transient:.4} after, {before:.4} before ({:.1}×)",
        transient / before
    );
}

/// Factory Size and Tank Size glide through the plugin too (the reverbs'
/// bound: against the larger steady state).
#[test]
fn size_automation_glides_through_the_plugin() {
    for (name, mode, set) in [
        (
            "Factory Size 0.2 → 0.8",
            1,
            (|p: &mut Preset, v: f32| p.extra.factory_size = v) as fn(&mut Preset, f32),
        ),
        ("Tank Size 0.2 → 0.8", 2, |p: &mut Preset, v: f32| {
            p.extra.spring_tank_size = v
        }),
    ] {
        let (before, transient, settled) = steps_through_the_plugin(
            |p| {
                p.extra.space_mode = mode;
                set(p, 0.2);
            },
            |p| {
                p.extra.space_mode = mode;
                set(p, 0.8);
            },
        );
        let reference = before.max(settled);
        assert!(
                transient <= 2.5 * reference,
                "{name} through the plugin: step {transient:.4} after, steady {before:.4} / {settled:.4} ({:.1}×)",
                transient / reference
            );
    }
}
