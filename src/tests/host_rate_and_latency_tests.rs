
use super::Corrosion;
use crate::offline::{OfflineNote, PresetRenderer};
use crate::params::{exciter_param, limiter_mode_param, CorrosionParams};
use nih_plug::prelude::*;
use std::cell::RefCell;
use std::sync::Arc;

/// An `InitContext` that records every latency the plugin reports.
#[derive(Default)]
struct RecordingInit {
    latencies: RefCell<Vec<u32>>,
}

impl InitContext<Corrosion> for RecordingInit {
    fn plugin_api(&self) -> PluginApi {
        PluginApi::Vst3
    }
    fn execute(&self, _task: ()) {}
    fn set_latency_samples(&self, samples: u32) {
        self.latencies.borrow_mut().push(samples);
    }
    fn set_current_voice_capacity(&self, _capacity: u32) {}
}

fn buffer_config(sample_rate: f32) -> BufferConfig {
    BufferConfig {
        sample_rate,
        min_buffer_size: None,
        max_buffer_size: 512,
        process_mode: ProcessMode::Realtime,
    }
}

pub(crate) fn initialized(params: CorrosionParams, sample_rate: f32) -> (Corrosion, Vec<u32>) {
    let mut plugin = Corrosion {
        params: Arc::new(params),
        ..Corrosion::default()
    };
    let mut init = RecordingInit::default();
    assert!(plugin.initialize(
        &Corrosion::AUDIO_IO_LAYOUTS[0],
        &buffer_config(sample_rate),
        &mut init
    ));
    let latencies = init.latencies.into_inner();
    (plugin, latencies)
}

fn with_limiter(mode: i32) -> CorrosionParams {
    CorrosionParams {
        limiter_mode: limiter_mode_param(mode),
        ..CorrosionParams::default()
    }
}

/// Spec "Session restored with Lookahead".
#[test]
fn lookahead_latency_is_reported_at_initialization() {
    let (mut plugin, latencies) = initialized(with_limiter(1), 48_000.0);
    assert_eq!(
        latencies,
        vec![crate::dsp::LOOKAHEAD_LIMITER_SAMPLES as u32]
    );
    // The first block has nothing further to report.
    assert_eq!(plugin.latency_change(1), None);
}

/// Spec "Session restored with Hard".
#[test]
fn hard_limiter_reports_no_latency_at_initialization() {
    let (_, latencies) = initialized(with_limiter(0), 48_000.0);
    assert!(latencies.iter().all(|&l| l == 0), "reported {latencies:?}");
}

/// Spec "Mode changed while playing": reported once, at the first block
/// with the new mode.
#[test]
fn mode_change_while_playing_is_reported_once() {
    let (mut plugin, _) = initialized(with_limiter(0), 48_000.0);
    assert_eq!(plugin.latency_change(0), None);
    assert_eq!(
        plugin.latency_change(1),
        Some(crate::dsp::LOOKAHEAD_LIMITER_SAMPLES as u32)
    );
    assert_eq!(plugin.latency_change(1), None);
    assert_eq!(plugin.latency_change(0), Some(0));
}

/// A renderer for `params` whose plugin was initialized at `sample_rate`
/// (as a host does before playback) and, when `primed`, has already
/// played a note at that rate and been reset.
fn renderer(params: CorrosionParams, sample_rate: u32, primed: bool) -> PresetRenderer {
    let mut renderer = PresetRenderer::from_params(params);
    let mut init = RecordingInit::default();
    assert!(renderer.plugin_mut().initialize(
        &Corrosion::AUDIO_IO_LAYOUTS[0],
        &buffer_config(sample_rate as f32),
        &mut init
    ));
    if primed {
        let _ = renderer.render(&[OfflineNote::on(0, 60, 1.0)], sample_rate, 1_024);
        renderer.plugin_mut().reset();
    }
    renderer
}

/// Spec "First note at 96 kHz": a note renders the same samples on a
/// voice that has never played as on one that has played at that rate.
#[test]
fn first_note_does_not_depend_on_voice_history() {
    let mut differing = Vec::new();
    for exciter in 1..=16 {
        let params = || CorrosionParams {
            exciter: exciter_param(exciter),
            ..CorrosionParams::default()
        };
        let notes = [OfflineNote::on(0, 60, 1.0)];
        let fresh = renderer(params(), 96_000, false)
            .render(&notes, 96_000, 4_096)
            .pre_limiter;
        let primed = renderer(params(), 96_000, true)
            .render(&notes, 96_000, 4_096)
            .pre_limiter;
        if let Some(first) = fresh.iter().zip(&primed).position(|(a, b)| a != b) {
            differing.push(format!("exciter {exciter} from frame {first}"));
        }
    }
    assert!(
        differing.is_empty(),
        "fresh and primed renders differ: {differing:?}"
    );
}

/// Spec "Bend before the first sample", checked on the bank itself: after
/// a note-on and a +2-semitone bend, before any sample is rendered, every
/// mode's pole angle is its bent frequency's angle at 44.1 kHz.
#[test]
fn bend_before_first_sample_tunes_the_poles_for_the_host_rate() {
    let offsets = bent_pole_errors(true);
    assert!(
        offsets.iter().all(|&cents| cents <= 0.05),
        "pole angles off by up to {:.3} cents",
        offsets.iter().cloned().fold(0.0, f64::max)
    );
}

/// Pole-angle error, in cents, of every mode of a note bent +2 semitones
/// before its first sample at 44.1 kHz, on a plugin that was (or wasn't)
/// initialized at that rate.
fn bent_pole_errors(initialize: bool) -> Vec<f64> {
    let mut renderer = if initialize {
        renderer(CorrosionParams::default(), 44_100, false)
    } else {
        PresetRenderer::from_params(CorrosionParams::default())
    };
    let plugin = renderer.plugin_mut();
    super::handle_note_event(
        plugin,
        NoteEvent::NoteOn {
            timing: 0,
            voice_id: None,
            channel: 0,
            note: 60,
            velocity: 1.0,
        },
    );
    super::handle_note_event(
        plugin,
        NoteEvent::MidiPitchBend {
            timing: 0,
            channel: 0,
            value: 1.0,
        },
    );
    let voice = plugin
        .voice_manager
        .voices_for_test()
        .iter()
        .find(|v| v.is_active())
        .expect("a voice plays the note");
    voice
        .resonator_for_test()
        .mode_tuning_for_test()
        .filter_map(|(frequency, angle)| {
            let expected = std::f64::consts::TAU * frequency as f64 / 44_100.0;
            (expected < std::f64::consts::PI)
                .then(|| (angle / expected).ln().abs() / std::f64::consts::LN_2 * 1200.0)
        })
        .collect()
}

/// Spec "Bend before the first sample": a bend in the same block as the
/// note-on, before its first sample, is applied at the host's rate. A
/// voice that has played at 44.1 kHz is the reference.
#[test]
fn bend_before_first_sample_uses_the_host_rate() {
    let render = |primed: bool| {
        let mut renderer = renderer(CorrosionParams::default(), 44_100, primed);
        let plugin = renderer.plugin_mut();
        super::handle_note_event(
            plugin,
            NoteEvent::NoteOn {
                timing: 0,
                voice_id: None,
                channel: 0,
                note: 60,
                velocity: 1.0,
            },
        );
        super::handle_note_event(
            plugin,
            NoteEvent::MidiPitchBend {
                timing: 0,
                channel: 0,
                value: 1.0,
            },
        );
        renderer.render(&[], 44_100, 4_096).pre_limiter
    };
    let (fresh, primed) = (render(false), render(true));
    let first = fresh.iter().zip(&primed).position(|(a, b)| a != b);
    assert_eq!(first, None, "the bent note differs from frame {first:?}");
}
