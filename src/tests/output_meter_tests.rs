//! What `process_block` publishes to the output meter
//! (`output-meter-and-fader-taper`).
use super::{Corrosion, LIMITER_THRESHOLD};
use crate::params::{limiter_mode_param, output_param, CorrosionParams};
use nih_plug::prelude::util::gain_to_db;
use nih_plug::prelude::{NoteEvent, Plugin};
use std::sync::Arc;

const BLOCK: usize = 512;

/// Plays a C4 at full velocity for a quarter of a second at Output `gain`
/// and limiter `mode`. Returns the plugin, the output's peaks and the peak
/// entering the limiter.
fn play(mode: i32, gain: f32) -> (Corrosion, (f32, f32), f32) {
    let mut plugin = Corrosion {
        params: Arc::new(CorrosionParams {
            limiter_mode: limiter_mode_param(mode),
            output: output_param(gain),
            ..CorrosionParams::default()
        }),
        ..Corrosion::default()
    };
    // Output's gain starts at this patch's level instead of gliding to it.
    plugin.reset();
    plugin.prepare(48_000.0);
    let mut note = Some(NoteEvent::NoteOn {
        timing: 0,
        voice_id: None,
        channel: 0,
        note: 60,
        velocity: 1.0,
    });
    let (mut peaks, mut before) = ((0.0f32, 0.0f32), 0.0f32);
    for _ in 0..24 {
        plugin.process_block(
            BLOCK,
            48_000,
            None,
            &mut note,
            || None,
            |_, out, pre| {
                peaks.0 = peaks.0.max(out.0.abs());
                peaks.1 = peaks.1.max(out.1.abs());
                before = before.max(pre.0.abs()).max(pre.1.abs());
            },
        );
    }
    (plugin, peaks, before)
}

/// Specs "Known level" and "Output pushed into the limiter": the peaks are
/// the output's, and the excess is that of the signal before the limiter over
/// the ceiling, the same in both modes.
#[test]
fn the_meter_reads_the_output_and_the_limiters_excess() {
    for mode in [0, 1] {
        let (quiet, peaks, before) = play(mode, 1.0);
        assert!(before > 0.0 && before < LIMITER_THRESHOLD, "{before}");
        let levels = quiet.output_meter.take();
        assert_eq!((levels.left, levels.right), peaks);
        assert_eq!(
            levels.over_ceiling_db, 0.0,
            "mode {mode}, under the ceiling"
        );

        // The same note 6 dB over the ceiling.
        let gain = 2.0 * LIMITER_THRESHOLD / before;
        let (loud, peaks, _) = play(mode, gain);
        let levels = loud.output_meter.take();
        assert_eq!((levels.left, levels.right), peaks);
        assert!(peaks.0.max(peaks.1) <= LIMITER_THRESHOLD + 1e-6);
        assert!(
            (levels.over_ceiling_db - gain_to_db(2.0)).abs() < 0.05,
            "mode {mode}: {} dB over",
            levels.over_ceiling_db
        );
        assert_eq!(loud.output_meter.take(), Default::default());
    }
}

/// The meter reads the output limiter, not the diode stage before Output.
#[test]
fn a_clipping_diode_stage_alone_reads_no_excess() {
    let mut plugin = Corrosion {
        params: Arc::new(CorrosionParams {
            drive: crate::params::drive_param(5.0),
            analog_ceiling: crate::params::float_param_for_test("Analog Ceiling", 0.5, 0.5, 1.0),
            output: output_param(0.5),
            ..CorrosionParams::default()
        }),
        ..Corrosion::default()
    };
    plugin.reset();
    plugin.prepare(48_000.0);
    let mut notes = [36u8, 43, 48, 55, 60, 64]
        .into_iter()
        .map(|note| NoteEvent::NoteOn {
            timing: 0,
            voice_id: None,
            channel: 0,
            note,
            velocity: 1.0,
        });
    let mut next = notes.next();
    for _ in 0..48 {
        plugin.process_block(
            BLOCK,
            48_000,
            None,
            &mut next,
            || notes.next(),
            |_, _, _| {},
        );
    }
    assert!(plugin.diode_meter.take() > 1.0, "the diode stage clips");
    assert_eq!(plugin.output_meter.take().over_ceiling_db, 0.0);
}
