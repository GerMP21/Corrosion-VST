
use crate::offline::{OfflineNote, PresetRenderer};
use crate::params::{quality_mode_param, CorrosionParams};
use std::sync::Arc;

const SR: u32 = 48_000;

fn params_at(quality: i32) -> CorrosionParams {
    CorrosionParams {
        quality_mode: quality_mode_param(quality),
        ..CorrosionParams::default()
    }
}

fn mode_count_of(renderer: &mut PresetRenderer, note: u8) -> usize {
    renderer
        .plugin_mut()
        .voice_manager
        .voices_for_test()
        .iter()
        .find(|v| v.is_rendering() && v.note() == note)
        .map(|v| v.resonator_for_test().modes.len())
        .expect("the note is sounding")
}

/// A fresh note's mode count at `quality`.
fn fresh_count(quality: i32, note: u8) -> usize {
    let mut renderer = PresetRenderer::from_params(params_at(quality));
    renderer.render(&[OfflineNote::on(0, note, 0.8)], SR, 512);
    mode_count_of(&mut renderer, note)
}

#[test]
fn held_notes_keep_their_mode_count_on_a_quality_change() {
    let (eco, render) = (0, 3);
    assert!(fresh_count(eco, 48) < fresh_count(render, 48));
    for (from, to) in [(render, eco), (eco, render)] {
        let mut renderer = PresetRenderer::from_params(params_at(from));
        renderer.render(&[OfflineNote::on(0, 48, 0.8)], SR, 4_800);
        let held = mode_count_of(&mut renderer, 48);
        Arc::get_mut(&mut renderer.plugin_mut().params)
            .expect("unique params")
            .quality_mode = quality_mode_param(to);
        renderer.render(&[OfflineNote::on(0, 60, 0.8)], SR, 9_600);
        assert_eq!(
            mode_count_of(&mut renderer, 48),
            held,
            "quality {from} -> {to} changed the held note's bank"
        );
        assert_eq!(
            mode_count_of(&mut renderer, 60),
            fresh_count(to, 60),
            "the note after the switch doesn't have quality {to}'s count"
        );
    }
}
