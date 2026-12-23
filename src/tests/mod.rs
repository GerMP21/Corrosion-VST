
use super::{
    handle_note_event, note_event_velocity_to_voice_velocity, process_pending_events, Corrosion,
    Object,
};
use crate::params::object_param;
use nih_plug::prelude::NoteEvent;
use std::sync::Arc;

/// Hosts show Corrosion Contributors as the vendor (German Martinez from
/// 2026-11-16, Synaptech Solutions before). The VST3 class ID keeps its old bytes: changing it would
/// orphan the plugin in saved projects.
#[test]
fn plugin_vendor_is_corrosion_contributors() {
    use nih_plug::prelude::{Plugin, Vst3Plugin};
    assert_eq!(Corrosion::VENDOR, "Corrosion Contributors");
    assert_eq!(&Corrosion::VST3_CLASS_ID, b"CorrosionAudio01");
}

/// H13: after `reset()` the master drive starts where `begin_block`
/// aims it, Drive plus the Violence bias (clamped), so the first note
/// after a host reset is driven like every later one instead of ramping
/// from the unbiased Drive. The offline renderer starts from a reset, so
/// this also keeps its renders equal to a settled plugin.
#[test]
fn reset_starts_the_drive_smoother_at_the_biased_drive() {
    use nih_plug::prelude::Plugin;
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/presets/legacy/chain_whip_snap.corrosion-preset"
    );
    let base = crate::presets::Preset::load(std::path::Path::new(path)).expect("load preset");
    for (violence, drive) in [(0.75, base.drive), (0.2, base.drive), (1.0, 5.0)] {
        let mut preset = base.clone();
        preset.extra.macro_violence = violence;
        preset.drive = drive;
        let mut plugin = Corrosion {
            params: Arc::new(preset.into_params()),
            ..Corrosion::default()
        };
        plugin.reset();
        let bias = super::resolve_macro_bias(&plugin.params);
        assert!(
            bias.drive_offset != 0.0,
            "Violence {violence}: no drive bias"
        );
        let target = (plugin.params.drive.value() + bias.drive_offset).clamp(0.0, 5.0);
        plugin.begin_block(48_000, None);
        let first = plugin.drive_smoother.next();
        assert_eq!(
            first.to_bits(),
            target.to_bits(),
            "Violence {violence}, Drive {drive}: first drive {first}, target {target}"
        );
    }
}

/// C3 follow-up: `Plugin::reset` with notes ringing through Echo and
/// Spring must not allocate (checked in debug builds, where the checking
/// allocator is installed) and must leave the whole chain silent.
#[test]
fn body_maps_to_a_zero_to_one_mix() {
    assert_eq!(super::body_mix(0.0), 0.0);
    assert!((super::body_mix(2.62) - 0.524).abs() < 1e-6);
    assert_eq!(super::body_mix(5.0), 1.0);
    assert_eq!(super::body_mix(7.0), 1.0);
    assert_eq!(super::body_mix(-1.0), 0.0);
}

#[test]
fn plugin_reset_with_sounding_space_is_alloc_free_and_silent() {
    use nih_plug::prelude::Plugin;
    for file in ["hanging_chain_echo", "spring_reverb_tap"] {
        let path = format!(
            "{}/tests/fixtures/presets/legacy/{file}.corrosion-preset",
            env!("CARGO_MANIFEST_DIR")
        );
        let preset = crate::presets::Preset::load(std::path::Path::new(&path)).unwrap();
        // Through the plugin's own output path (`process_block`, H13).
        let mut renderer = crate::offline::PresetRenderer::new(&preset);
        let notes = [48, 55, 60, 67].map(|note| crate::offline::OfflineNote::on(0, note, 1.0));
        let before = renderer.render(&notes, 48_000, 24_000).output;
        let loudest = before
            .iter()
            .fold(0.0_f32, |m, &(l, r)| m.max(l.abs()).max(r.abs()));
        assert!(loudest > 0.01, "{file}: nothing sounding before reset");

        assert_no_alloc::assert_no_alloc(|| renderer.plugin_mut().reset());
        let after = renderer.render(&[], 48_000, 48_000).output;
        for (i, &(l, r)) in after.iter().enumerate() {
            assert!(
                l == 0.0 && r == 0.0,
                "{file}: sample {i} after reset = ({l}, {r})"
            );
        }
    }
}

/// C5: with BODY at 0, Chassis Volume must not bring the body back in
/// (it used to win a `max()` against BODY).
#[test]
fn chassis_volume_does_not_override_body_zero() {
    let render = |chassis_volume: f32| {
        let mut params = crate::params::CorrosionParams::default();
        params.body = crate::params::float_param_for_test("Body", 0.0, 0.0, 5.0);
        params.chassis_volume =
            crate::params::float_param_for_test("Chassis Volume", chassis_volume, 0.0, 1.0);
        let mut plugin = Corrosion {
            params: Arc::new(params),
            ..Corrosion::default()
        };
        let bias = super::resolve_macro_bias(&plugin.params);
        plugin.apply_post_chain_params(48_000, None, &bias, 0.0);
        (0..4_800)
            .map(|i| {
                let x = 0.1 * (i as f32 * 0.03).sin();
                plugin.post_chain.process(x, x).0
            })
            .collect::<Vec<_>>()
    };
    let reference = render(0.0);
    for volume in [0.5, 1.0] {
        assert_eq!(render(volume), reference, "chassis volume {volume}");
    }
}

/// Tests that multiple note events are processed correctly across a buffer.
///
/// Verifies sample-accurate event timing and energy accumulation.
#[test]
fn processes_multiple_note_events_across_buffer() {
    let mut plugin = Corrosion::default();
    let mut single_note_plugin = Corrosion::default();
    let mut events = vec![
        NoteEvent::NoteOn {
            timing: 0,
            voice_id: None,
            channel: 0,
            note: 48,
            velocity: 1.0,
        },
        NoteEvent::NoteOn {
            timing: 3,
            voice_id: None,
            channel: 0,
            note: 52,
            velocity: 1.0,
        },
        NoteEvent::NoteOn {
            timing: 7,
            voice_id: None,
            channel: 0,
            note: 55,
            velocity: 1.0,
        },
    ]
    .into_iter();

    let mut next_event = events.next();

    for sample_id in 0..8 {
        process_pending_events(&mut plugin, sample_id, &mut next_event, || events.next());
    }

    handle_note_event(
        &mut single_note_plugin,
        NoteEvent::NoteOn {
            timing: 0,
            voice_id: None,
            channel: 0,
            note: 48,
            velocity: 1.0,
        },
    );

    // Compare energy of stacked notes vs single note
    let mut stacked_energy = 0.0f32;
    let mut single_note_energy = 0.0f32;
    for _ in 0..48_000 {
        stacked_energy += plugin.voice_manager.process_sample(48_000).abs();
        single_note_energy += single_note_plugin
            .voice_manager
            .process_sample(48_000)
            .abs();
    }

    assert!(
            stacked_energy > single_note_energy * 1.15,
            "stacked notes should accumulate energy, stacked={stacked_energy} single={single_note_energy}"
        );
    assert!(next_event.is_none(), "all queued events should be consumed");
}

#[test]
fn note_event_velocity_is_converted_for_voice_layer() {
    assert_eq!(note_event_velocity_to_voice_velocity(0.0), 0.0);
    assert_eq!(note_event_velocity_to_voice_velocity(0.5), 63.5);
    assert_eq!(note_event_velocity_to_voice_velocity(1.0), 127.0);
}

#[test]
fn hosted_normalized_note_velocity_reaches_output_chain() {
    // The default patch through the plugin's own output path
    // (`process_block`, H13): a host note at velocity 1.0, on the patch
    // the reference was measured on (the default before
    // `default-patch-decay`: BODY 2.62, Output 0 dB).
    let mut renderer =
        crate::offline::PresetRenderer::from_params(crate::params::CorrosionParams {
            body: crate::params::body_param(2.62),
            output: crate::params::output_param(1.0),
            ..crate::params::CorrosionParams::default()
        });
    let peak = renderer
        .render(&[crate::offline::OfflineNote::on(0, 60, 1.0)], 48_000, 4096)
        .output
        .iter()
        .fold(0.0f32, |m, &(l, r)| m.max(l.abs()).max(r.abs()));

    eprintln!("hosted normalized note peak={peak:.6}");
    // Level guard: within ±6 dB of the 0.452 reference. It was 0.118
    // (measured when the default BODY, 2.62, was chosen to keep the
    // pre-C5 level); `resolve-exciter-tradeoffs` sets every exciter's
    // drive for a common level instead of its worst note, which raised
    // the default patch about 12 dB.
    assert!(
        (0.226..=0.902).contains(&peak),
        "default note peak {peak} is more than 6 dB from 0.452"
    );
}

/// Tests that Object parameter displays correct names.
#[test]
fn object_param_displays_names() {
    let params = crate::CorrosionParams::default();

    assert_eq!(params.object.to_string(), Object::Pipe.name());
}

/// Tests that changing object parameter affects runtime output.
#[test]
fn direct_object_param_changes_runtime_profile() {
    let mut pipe_plugin = Corrosion::default();
    let mut tank_plugin = Corrosion::default();

    Arc::get_mut(&mut pipe_plugin.params).unwrap().object = object_param(Object::Pipe.to_int());
    Arc::get_mut(&mut tank_plugin.params).unwrap().object = object_param(Object::Tank.to_int());

    let event = NoteEvent::NoteOn {
        timing: 0,
        voice_id: None,
        channel: 0,
        note: 60,
        velocity: 1.0,
    };
    handle_note_event(&mut pipe_plugin, event);
    handle_note_event(&mut tank_plugin, event);

    let sample_rate = 48_000u32;
    let pipe_energy: f32 = (0..4096)
        .map(|_| pipe_plugin.voice_manager.process_sample(sample_rate).abs())
        .sum();
    let tank_energy: f32 = (0..4096)
        .map(|_| tank_plugin.voice_manager.process_sample(sample_rate).abs())
        .sum();

    assert_ne!(
        pipe_energy, tank_energy,
        "expected direct object param to change runtime profile output"
    );
}

#[test]
fn neutral_macros_produce_neutral_bias() {
    // Every macro at exactly the default 0.5 must produce the NEUTRAL
    // bias — otherwise existing presets would silently drift.
    let params = crate::CorrosionParams::default();
    let bias = super::resolve_macro_bias(&params);
    let neutral = super::MacroBias::NEUTRAL;
    assert!((bias.mass_factor - neutral.mass_factor).abs() < 1e-6);
    assert!((bias.size_factor - neutral.size_factor).abs() < 1e-6);
    assert!((bias.res_damping_offset - neutral.res_damping_offset).abs() < 1e-6);
    assert!((bias.res_brightness_offset - neutral.res_brightness_offset).abs() < 1e-6);
    assert!((bias.rust_offset - neutral.rust_offset).abs() < 1e-6);
    assert!((bias.damage_offset - neutral.damage_offset).abs() < 1e-6);
    assert!((bias.drive_offset - neutral.drive_offset).abs() < 1e-6);
    assert!((bias.drive_amount_offset - neutral.drive_amount_offset).abs() < 1e-6);
    assert!((bias.chaos_depth_offset - neutral.chaos_depth_offset).abs() < 1e-6);
    assert!((bias.filter_cutoff_factor - neutral.filter_cutoff_factor).abs() < 1e-6);
}

#[test]
fn corrosion_macro_darkens_and_dampens_voice() {
    // Crank Corrosion to the max and confirm the voice gets dimmer and
    // shorter than a neutral copy. We compare two plugin instances —
    // identical except for macro_corrosion — and integrate output energy.
    use crate::params::float_param_for_test;

    let mut bright_plugin = Corrosion::default();
    let mut corroded_plugin = Corrosion::default();
    Arc::get_mut(&mut corroded_plugin.params)
        .unwrap()
        .macro_corrosion = float_param_for_test("Corrosion", 1.0, 0.0, 1.0);

    let event = NoteEvent::NoteOn {
        timing: 0,
        voice_id: None,
        channel: 0,
        note: 60,
        velocity: 1.0,
    };
    handle_note_event(&mut bright_plugin, event);
    handle_note_event(&mut corroded_plugin, event);

    let sample_rate = 48_000u32;
    let bright_energy: f32 = (0..8_192)
        .map(|_| {
            bright_plugin
                .voice_manager
                .process_sample(sample_rate)
                .abs()
        })
        .sum();
    let corroded_energy: f32 = (0..8_192)
        .map(|_| {
            corroded_plugin
                .voice_manager
                .process_sample(sample_rate)
                .abs()
        })
        .sum();

    assert!(
            corroded_energy < bright_energy,
            "max Corrosion should reduce total voice energy: bright={bright_energy}, corroded={corroded_energy}"
        );
}

#[test]
fn violence_macro_drives_post_chain_drive() {
    // Violence routes to the post-chain `drive_amount` smoother target.
    // We invoke the per-buffer setup path indirectly by reading the
    // drive_smoother's target after process_buffer initialization.
    use crate::params::float_param_for_test;

    let mut violent = Corrosion::default();
    Arc::get_mut(&mut violent.params).unwrap().macro_violence =
        float_param_for_test("Violence", 1.0, 0.0, 1.0);

    let bias = super::resolve_macro_bias(&violent.params);
    let neutral_bias = super::resolve_macro_bias(&Corrosion::default().params);
    assert!(
        bias.drive_offset > neutral_bias.drive_offset + 0.4,
        "Violence at 1.0 should push drive offset above the neutral midpoint"
    );
    assert!(bias.damage_offset > 1.5);
    assert!(bias.chaos_depth_offset > 0.15);
}

/// RMS of a quiet 1 kHz tone through the post chain, set up the way
/// `process()` sets it, with `drive_amount` and the Violence macro
/// (neutral at 0.5).
fn post_chain_drive_rms(drive_amount: f32, violence: f32) -> f32 {
    use crate::params::float_param_for_test;
    let mut plugin = Corrosion::default();
    {
        let params = Arc::get_mut(&mut plugin.params).unwrap();
        params.drive_amount = float_param_for_test("Drive Amount", drive_amount, 0.0, 5.0);
        params.macro_violence = float_param_for_test("Violence", violence, 0.0, 1.0);
    }
    let bias = super::resolve_macro_bias(&plugin.params);
    plugin.apply_post_chain_params(48_000, None, &bias, 0.0);
    let mut sum = 0.0f64;
    for i in 0..4_800 {
        let x = 0.05 * (std::f32::consts::TAU * 1_000.0 * i as f32 / 48_000.0).sin();
        let (l, _) = plugin.post_chain.process(x, x);
        sum += (l * l) as f64;
    }
    (sum / 4_800.0).sqrt() as f32
}

// --- Master drive mix (`h02-normalize-master-drive-mix`) ---

#[test]
fn master_drive_crossfades_below_one() {
    for x in [-0.6f32, -0.05, 0.01, 0.3, 0.9] {
        let expected = 0.5 * x + 0.5 * super::drive_shape(x, 0.5);
        let out = super::apply_drive(x, 0.5);
        assert!(
            (out - expected).abs() < 1e-6,
            "drive 0.5, input {x}: {out} vs crossfade {expected}"
        );
    }
}

#[test]
fn master_drive_has_no_dry_from_one_up() {
    for drive in [1.0f32, 2.5, 5.0] {
        for x in [-0.6f32, -0.05, 0.01, 0.3, 0.9] {
            let (out, shaped) = (super::apply_drive(x, drive), super::drive_shape(x, drive));
            assert!(
                (out - shaped).abs() < 1e-6,
                "drive {drive}, input {x}: {out} has a dry part (shaped {shaped})"
            );
        }
    }
}

#[test]
fn master_drive_never_inverts() {
    for drive in [0.0f32, 0.5, 1.0, 2.0, 3.0, 4.0, 5.0] {
        for x in [-1.0f32, -0.3, -0.01, 0.0, 0.01, 0.3, 1.0] {
            let out = super::apply_drive(x, drive);
            assert!(
                out.signum() == x.signum() || (x == 0.0 && out == 0.0),
                "drive {drive}, input {x}: output {out} has the wrong sign"
            );
        }
    }
}

/// Share of output power outside the 1 kHz fundamental for a
/// 0.25-amplitude 1 kHz sine through the master drive at 48 kHz.
fn master_drive_harmonic_share(drive: f32) -> f64 {
    let n = 4_800; // 100 whole periods
    let out: Vec<f64> = (0..n)
        .map(|i| {
            let x = 0.25 * (std::f32::consts::TAU * 1_000.0 * i as f32 / 48_000.0).sin();
            super::apply_drive(x, drive) as f64
        })
        .collect();
    let total: f64 = out.iter().map(|y| y * y).sum::<f64>() / n as f64;
    let (mut re, mut im) = (0.0f64, 0.0f64);
    for (i, y) in out.iter().enumerate() {
        let phase = std::f64::consts::TAU * 1_000.0 * i as f64 / 48_000.0;
        re += y * phase.cos();
        im += y * phase.sin();
    }
    let fundamental = 2.0 * (re * re + im * im) / (n as f64 * n as f64);
    1.0 - fundamental / total
}

#[test]
fn higher_master_drive_saturates_more() {
    let shares = [1.0f32, 2.0, 5.0].map(master_drive_harmonic_share);
    assert!(
        shares[0] < shares[1] && shares[1] < shares[2],
        "harmonic share at drive 1/2/5: {shares:?}"
    );
}

#[test]
fn drive_amount_above_one_reaches_the_drive() {
    // `h01-unclamp-post-drive-amount`: the whole 0–5 range is audible.
    let (one, three, five) = (
        post_chain_drive_rms(1.0, 0.5),
        post_chain_drive_rms(3.0, 0.5),
        post_chain_drive_rms(5.0, 0.5),
    );
    assert!(
        three > one * 1.05 && five > three * 1.05,
        "drive amounts 1/3/5 give RMS {one:.5}/{three:.5}/{five:.5}"
    );
}

#[test]
fn violence_pushes_drive_amount_past_one() {
    let (plain, violent) = (
        post_chain_drive_rms(1.0, 0.5),
        post_chain_drive_rms(1.0, 1.0),
    );
    assert!(
        violent > plain * 1.02,
        "Violence at drive amount 1: RMS {violent:.5} vs {plain:.5}"
    );
}

#[test]
fn brightness_macro_opens_filter() {
    use crate::params::float_param_for_test;

    let mut bright = Corrosion::default();
    Arc::get_mut(&mut bright.params).unwrap().macro_brightness =
        float_param_for_test("Brightness", 1.0, 0.0, 1.0);
    let bias = super::resolve_macro_bias(&bright.params);
    assert!(
        bias.filter_cutoff_factor > 1.5,
        "Brightness at 1.0 should open the filter by > +1 octave: factor={}",
        bias.filter_cutoff_factor
    );
}

#[test]
fn sync_rate_below_threshold_returns_free_running_value() {
    // sync_rate ≈ 0 must pass through the knob unchanged regardless of
    // whether the host reports a tempo.
    let knob = 0.42;
    assert_eq!(
        super::sync_rate_to_delay_time(0.0, Some(120.0), knob),
        knob,
        "sync off should ignore the host tempo"
    );
    assert_eq!(
        super::sync_rate_to_delay_time(0.0, None, knob),
        knob,
        "sync off without tempo also passes through"
    );
}

#[test]
fn sync_rate_without_tempo_falls_back_to_knob() {
    // Even if sync_rate is engaged, hosts that don't report BPM must not
    // silently change the delay.
    let knob = 0.3;
    assert_eq!(
        super::sync_rate_to_delay_time(0.9, None, knob),
        knob,
        "no tempo should fall back to the free-running value"
    );
}

#[test]
fn sync_rate_quarter_note_at_120bpm() {
    // At 120 BPM a quarter note = 0.5 s. The middle of the sync_rate
    // range lands inside the 1/4 band. Normalized delay_time = (0.5 - 0.02) / 0.78 ≈ 0.615.
    let tempo = Some(120.0);
    let synced = super::sync_rate_to_delay_time(0.5, tempo, 0.25);
    let expected = (0.5 - 0.02) / 0.78;
    assert!(
        (synced - expected).abs() < 0.02,
        "1/4 note @ 120 BPM should give normalized delay ≈ {expected}, got {synced}"
    );
}

/// The sync parameter's displayed text at `value`.
fn sync_display(params: &crate::params::CorrosionParams, value: f32) -> String {
    use nih_plug::prelude::Param;
    let normalized = params.sync_rate.preview_normalized(value);
    params
        .sync_rate
        .normalized_value_to_string(normalized, false)
}

/// The echo's delay in seconds for a normalized delay time.
fn echo_seconds(delay_time: f32) -> f32 {
    0.02 + delay_time * 0.78
}

#[test]
fn fresh_instance_has_sync_off() {
    // `h03-default-tempo-sync-off`: with the host reporting 120 BPM, the
    // default sync leaves Delay Time in charge.
    let plugin = Corrosion::default();
    let default = plugin.params.sync_rate.value();
    for knob in [0.1f32, 0.42, 0.9] {
        assert_eq!(
            super::sync_rate_to_delay_time(default, Some(120.0), knob),
            knob,
            "default sync_rate {default} should leave Delay Time {knob} free-running"
        );
    }
}

#[test]
fn sync_display_names_the_division() {
    let plugin = Corrosion::default();
    let params = &plugin.params;
    for (value, text, seconds) in [
        (0.0f32, "Off", None),
        (0.3, "1/8", Some(0.25)),
        // 2/1 is 4 s at 120 BPM: halved to 0.5 s, on the beat.
        (1.0, "2/1", Some(0.5)),
    ] {
        assert_eq!(sync_display(params, value), text, "display at {value}");
        let delay = echo_seconds(super::sync_rate_to_delay_time(value, Some(120.0), 0.42));
        match seconds {
            None => assert!(
                (delay - echo_seconds(0.42)).abs() < 1e-6,
                "{value}: free-running"
            ),
            Some(s) => assert!(
                (delay - s).abs() < 1e-4,
                "{value}: delay {delay} s, expected {s} s"
            ),
        }
    }
}

#[test]
fn typed_sync_division_round_trips() {
    use nih_plug::prelude::Param;
    let plugin = Corrosion::default();
    let param = &plugin.params.sync_rate;
    let names = std::iter::once("Off").chain(crate::params::SYNC_DIVISIONS.iter().map(|d| d.1));
    for name in names {
        let normalized = param
            .string_to_normalized_value(name)
            .unwrap_or_else(|| panic!("{name} should parse"));
        assert_eq!(param.normalized_value_to_string(normalized, false), name);
    }
}

#[test]
fn sync_display_matches_behaviour_across_the_range() {
    let plugin = Corrosion::default();
    let params = &plugin.params;
    for step in 0..=100 {
        let value = step as f32 / 100.0;
        let shown = sync_display(params, value);
        let expected = match crate::params::sync_division(value) {
            None => "Off",
            Some(i) => crate::params::SYNC_DIVISIONS[i].1,
        };
        assert_eq!(shown, expected, "display at {value}");
        // The division the echo plays at 60 BPM, where one beat is 1 s.
        let delay = echo_seconds(super::sync_rate_to_delay_time(value, Some(60.0), 0.5));
        match crate::params::sync_division(value) {
            None => assert!((delay - echo_seconds(0.5)).abs() < 1e-6),
            Some(i) => {
                // Halved until it fits in 0.8 s, so it stays on the beat.
                let beats = crate::params::SYNC_DIVISIONS[i].0;
                let mut expected = beats;
                while expected > 0.8 {
                    expected *= 0.5;
                }
                assert!(
                    (delay - expected).abs() < 1e-4,
                    "{value}: {delay} s for {beats} beats"
                );
            }
        }
    }
}

#[test]
fn long_synced_divisions_stay_on_the_beat() {
    // At 120 BPM a beat is 0.5 s. Divisions that fit play as written;
    // longer ones are halved until they fit, landing on 1/4 here.
    let tempo = Some(120.0);
    for (division, beats, expected) in [
        ("1/8", 0.5f32, 0.25f32),
        ("1/4", 1.0, 0.5),
        ("1/2", 2.0, 0.5),
        ("1/1", 4.0, 0.5),
        ("2/1", 8.0, 0.5),
    ] {
        let index = crate::params::SYNC_DIVISIONS
            .iter()
            .position(|d| d.1 == division)
            .unwrap();
        assert_eq!(crate::params::SYNC_DIVISIONS[index].0, beats);
        // The middle of the division's band on the Sync control.
        let bands = crate::params::SYNC_DIVISIONS.len() as f32;
        let off = crate::params::SYNC_OFF_BELOW;
        let value = off + (index as f32 + 0.5) / bands * (1.0 - off);
        let delay = echo_seconds(super::sync_rate_to_delay_time(value, tempo, 0.42));
        assert!(
            (delay - expected).abs() < 1e-4,
            "{division} at 120 BPM: {delay} s, expected {expected} s"
        );
    }
    // At 90 BPM (0.667 s a beat) 1/1 is 2.667 s: halved twice to 0.667 s.
    let value = super::fit_on_the_beat(4.0 * 60.0 / 90.0);
    assert!((value - 60.0 / 90.0).abs() < 1e-5, "{value}");
}

#[test]
fn higher_sync_rate_gives_longer_delay() {
    // The mapping is monotone: a larger sync_rate always picks a longer
    // (or equal) musical division.
    let tempo = Some(120.0);
    let mut prev = 0.0_f32;
    for step in 1..=10 {
        let sync = step as f32 / 10.0;
        let delay = super::sync_rate_to_delay_time(sync, tempo, 0.25);
        assert!(
                delay + 1e-4 >= prev,
                "sync_rate->delay must be monotone non-decreasing: sync={sync}, prev={prev}, delay={delay}"
            );
        prev = delay;
    }
}

/// "Bow at Env Amount 0": a held Bow note on a Plate sounds (within
/// 12 dB of Env Amount 1) instead of going silent, and its force reaches
/// zero within MSEG Release plus one buffer after the note-off.
#[test]
fn bow_at_env_amount_zero_is_audible() {
    use crate::offline::{OfflineNote, PresetRenderer};
    use crate::params::Object;
    use crate::presets::Preset;

    let sr = 48_000usize;
    let render = |amount: f32| {
        let mut p = Preset::from_params("bow", &crate::params::CorrosionParams::default());
        p.exciter = 1;
        p.object = Object::Plate;
        p.extra.env_amount = amount;
        let notes = [
            OfflineNote::on(0, 60, 100.0 / 127.0),
            OfflineNote::off(2 * sr, 60),
        ];
        let out = PresetRenderer::new(&p)
            .render(&notes, sr as u32, 2 * sr)
            .output;
        let held = &out[sr / 10..];
        10.0 * (held
            .iter()
            .map(|&(l, r)| f64::from(l * l + r * r) / 2.0)
            .sum::<f64>()
            / held.len() as f64
            + 1e-20)
            .log10()
    };
    let (flat, full) = (render(0.0), render(1.0));
    assert!(flat > -80.0, "Env Amount 0 is silent ({flat:.1} dBFS)");
    assert!(
        (flat - full).abs() <= 12.0,
        "Env Amount 0 {flat:.1} vs 1 {full:.1} dBFS"
    );

    let mut plugin = Corrosion::default();
    let params = Arc::get_mut(&mut plugin.params).unwrap();
    params.exciter = crate::params::exciter_param(1);
    params.env_amount = crate::params::env_amount_param(0.0);
    let release = params.mseg_release.value();
    handle_note_event(
        &mut plugin,
        NoteEvent::NoteOn {
            timing: 0,
            voice_id: None,
            channel: 0,
            note: 60,
            velocity: 100.0 / 127.0,
        },
    );
    let voice = plugin
        .voice_manager
        .voices_for_test()
        .iter()
        .find(|v| v.is_rendering())
        .expect("voice should be active");
    let mut mseg = voice.mseg_for_test().clone();
    let held: Vec<f32> = (0..2 * sr).map(|_| mseg.process_sample()).collect();
    assert!(
        held[sr..].iter().all(|&x| x > 0.1),
        "the force stopped while held"
    );
    mseg.release();
    let limit = (release * sr as f32) as usize + 512;
    let mut n = 0;
    while mseg.is_active() {
        mseg.process_sample();
        n += 1;
        assert!(n <= limit, "force still running {n} samples after note-off");
    }
}

/// "Drone's forced loop at the defaults": a held Bow note on a Plate
/// returns from the sustain level (0.5) to the peak (0.75) over the
/// restart glide (2–20 ms), never in one sample.
#[test]
fn drone_loop_restart_has_no_step() {
    use crate::params::{play_mode_param, PlayMode};

    let mut plugin = Corrosion::default();
    let params = Arc::get_mut(&mut plugin.params).unwrap();
    params.play_mode = play_mode_param(PlayMode::Drone.to_int());
    params.exciter = crate::params::exciter_param(1);
    params.object = crate::params::object_param(crate::params::Object::Plate.to_int());
    handle_note_event(
        &mut plugin,
        NoteEvent::NoteOn {
            timing: 0,
            voice_id: None,
            channel: 0,
            note: 60,
            velocity: 1.0,
        },
    );
    let voice = plugin
        .voice_manager
        .voices_for_test()
        .iter()
        .find(|v| v.is_rendering())
        .expect("voice should be active");
    let mut mseg = voice.mseg_for_test().clone();
    let sr = 48_000usize;
    let env: Vec<f32> = (0..3 * sr).map(|_| mseg.process_sample()).collect();
    let held = &env[sr / 2..];
    let (lo, hi) = held
        .iter()
        .fold((f32::MAX, f32::MIN), |(a, b), &x| (a.min(x), b.max(x)));
    assert!(
        (lo - 0.5).abs() < 0.01 && (hi - 0.75).abs() < 0.01,
        "range {lo}..{hi}"
    );
    let (mut run, mut longest, mut shortest, mut step) = (0usize, 0usize, usize::MAX, 0.0f32);
    for w in held.windows(2) {
        step = step.max((w[1] - w[0]).abs());
        if w[1] > w[0] {
            run += 1;
        } else if run > 0 {
            longest = longest.max(run);
            shortest = shortest.min(run);
            run = 0;
        }
    }
    assert!(longest > 0, "no restart in 2.5 s");
    assert!(
        shortest >= sr / 500 && longest <= sr / 50,
        "returns to the peak took {shortest}..{longest} samples (2–20 ms)"
    );
    let bound = (hi - lo) / shortest as f32 * 1.001;
    assert!(step <= bound, "largest step {step} (bound {bound})");
}

#[test]
fn drone_mode_forces_mseg_loop_on() {
    // In Drone mode, the friction voice's MSEG must come up with the loop
    // enabled — even if the preset stored loop_mode = 0 (Off).
    use crate::params::{play_mode_param, PlayMode};

    let mut plugin = Corrosion::default();
    Arc::get_mut(&mut plugin.params).unwrap().play_mode = play_mode_param(PlayMode::Drone.to_int());
    // Pick a friction exciter (Bow = 1).
    Arc::get_mut(&mut plugin.params).unwrap().exciter = crate::params::exciter_param(1);

    handle_note_event(
        &mut plugin,
        NoteEvent::NoteOn {
            timing: 0,
            voice_id: None,
            channel: 0,
            note: 60,
            velocity: 1.0,
        },
    );

    let voice = plugin
        .voice_manager
        .voices_for_test()
        .iter()
        .find(|v| v.is_rendering())
        .expect("voice should be active");
    assert!(
        voice.mseg_loop_enabled_for_test(),
        "Drone mode should force MSEG loop on for friction voices"
    );
}
