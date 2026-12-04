//! Real-time safety: nothing on the audio thread may allocate or free heap
//! memory (review finding C3).
//!
//! The check only runs in **debug** builds: nih-plug installs the checking
//! allocator under `debug_assertions` + `assert_process_allocs`, and
//! `assert_no_alloc` compiles to a no-op in release by default. Run this file
//! with `cargo test --no-default-features --test no_alloc` (no `--release`).
//! A violation aborts the whole test process rather than failing one test.

use assert_no_alloc::assert_no_alloc;
use corrosion::dsp::ModalProfileId;
use corrosion::voice::manager::{NoteAddress, VoiceManager};
use corrosion::voice::{VoiceControls, MAX_VOICES};

const SAMPLE_RATE: u32 = 48_000;

const PROFILES: [ModalProfileId; 9] = [
    ModalProfileId::Pipe,
    ModalProfileId::Plate,
    ModalProfileId::Tank,
    ModalProfileId::Chain,
    ModalProfileId::IBeam,
    ModalProfileId::TautCable,
    ModalProfileId::CoilSpring,
    ModalProfileId::SheetMetal,
    ModalProfileId::IndustrialCog,
];

/// QualityMode Eco / Normal / High / Render mode-count scales.
const QUALITY_SCALES: [f32; 4] = [0.5, 1.0, 1.5, 2.0];

/// Exciter selectors 1..=16, the host parameter's full range (Bow through
/// Particle Rain), covering the hit, friction and specialty families.
const EXCITERS: std::ops::RangeInclusive<i32> = 1..=16;

fn controls(mode_count_scale: f32) -> VoiceControls {
    VoiceControls {
        mode_count_scale,
        ..VoiceControls::default()
    }
}

fn run(manager: &mut VoiceManager, samples: usize) {
    for _ in 0..samples {
        let _ = manager.process_sample(SAMPLE_RATE);
    }
}

#[test]
fn process_callback_is_alloc_free() {
    let total_samples = 480_000; // 10 seconds at 48kHz
    let mut manager = VoiceManager::new();

    // Fill the voice pool before entering the no-alloc zone.
    // The process callback itself is what must stay allocation-free.
    for i in 0..MAX_VOICES {
        manager.note_on(60 + i as u8, 100.0, ModalProfileId::Pipe, 1.0, 0.0, 0.0, 2);
    }

    assert_no_alloc(|| {
        run(&mut manager, total_samples);
    });
}

#[test]
fn note_on_is_alloc_free_for_every_object_and_quality() {
    let mut manager = VoiceManager::new();
    assert_no_alloc(|| {
        for profile in PROFILES {
            for scale in QUALITY_SCALES {
                for damage in [0.0, 1.0] {
                    manager.note_on_with_controls(
                        60,
                        100.0,
                        profile,
                        1.0,
                        0.3,
                        damage,
                        2,
                        controls(scale),
                    );
                    run(&mut manager, 64);
                }
            }
        }
    });
}

#[test]
fn note_on_is_alloc_free_for_every_exciter() {
    let mut manager = VoiceManager::new();
    assert_no_alloc(|| {
        for exciter in EXCITERS {
            manager.note_on_with_controls(
                48 + exciter as u8,
                100.0,
                ModalProfileId::Plate,
                1.0,
                0.0,
                0.5,
                exciter,
                controls(2.0),
            );
            // 0.1 s per exciter so streaming exciters (particle rain, brush,
            // chain) reach their steady state inside the check.
            run(&mut manager, 4_800);
        }
    });
}

#[test]
fn note_off_and_tail_are_alloc_free() {
    // Bowed (friction) and struck Pipe notes: both release paths, with
    // tails short enough (≈15 s) to go idle within the cap below. A bowed
    // Tank was used before, but its tail rings for well over 30 s.
    let mut manager = VoiceManager::new();
    for (i, exciter) in [1, 1, 2, 2].into_iter().enumerate() {
        manager.note_on_with_controls(
            60 + i as u8,
            100.0,
            ModalProfileId::Pipe,
            1.0,
            0.0,
            0.0,
            exciter,
            controls(1.0),
        );
    }
    run(&mut manager, 4_800);
    let mut tails_after_release = 0;
    let mut seconds_to_idle = 0;
    assert_no_alloc(|| {
        for i in 0..4 {
            manager.note_off(60 + i);
        }
        // Counting through the iterator doesn't allocate.
        tails_after_release = manager.sounding_notes().count();
        // Render until every tail has deactivated, up to 30 s.
        while manager.sounding_notes().count() > 0 && seconds_to_idle < 30 {
            run(&mut manager, SAMPLE_RATE as usize);
            seconds_to_idle += 1;
        }
    });
    assert_eq!(tails_after_release, 4, "released notes should tail first");
    assert_eq!(
        manager.sounding_notes().count(),
        0,
        "released voices still sounding after {seconds_to_idle} s, so deactivation wasn't exercised"
    );
}

#[test]
fn voice_stealing_is_alloc_free() {
    let mut manager = VoiceManager::new();
    for i in 0..MAX_VOICES {
        manager.note_on_with_controls(
            40 + i as u8,
            100.0,
            ModalProfileId::Pipe,
            1.0,
            0.0,
            0.0,
            2,
            controls(0.5),
        );
    }
    run(&mut manager, 256);
    assert_no_alloc(|| {
        // Every new note must steal; a larger object at Render quality forces
        // the stolen voice's bank to grow.
        for i in 0..MAX_VOICES {
            manager.note_on_with_controls(
                80 + i as u8,
                100.0,
                ModalProfileId::IndustrialCog,
                1.0,
                0.0,
                1.0,
                1,
                controls(2.0),
            );
            // The pool stays full and the new note took a slot, i.e. it
            // stole one (iterating `active_notes` doesn't allocate).
            assert_eq!(manager.active_notes().count(), MAX_VOICES);
            assert!(manager.active_notes().any(|note| note == 80 + i as u8));
            run(&mut manager, 64);
        }
    });
}

#[test]
fn live_expression_is_alloc_free() {
    let mut manager = VoiceManager::new();
    manager.note_on_with_controls(
        57,
        100.0,
        ModalProfileId::TautCable,
        1.0,
        0.0,
        0.0,
        2,
        controls(1.0),
    );
    assert_no_alloc(|| {
        for step in 0..=48 {
            let bend = -24.0 + step as f32;
            manager.set_pitch_bend_semitones(bend);
            manager.set_channel_pressure(step as f32 / 48.0);
            manager.set_poly_pressure(57, 1.0 - step as f32 / 48.0);
            manager.set_mod_wheel(step as f32 / 48.0);
            manager.update_live_controls(
                0.3,
                0.7,
                0.4,
                0.5,
                0.2,
                0.1,
                2.0,
                0.3,
                step as f32 / 48.0,
                SAMPLE_RATE,
            );
            run(&mut manager, 128);
        }
    });
}

/// Spec "Expression events in a checked zone" (`m12-per-note-expression`):
/// notes with voice IDs get tuning, pressure, note-offs and chokes, and a
/// fresh addressed note-on, all inside the checked zone.
#[test]
fn note_expression_is_alloc_free() {
    let mut manager = VoiceManager::new();
    let address = |id: i32| NoteAddress {
        voice_id: Some(id),
        channel: 0,
    };
    for (id, note) in [(1, 60), (2, 60), (3, 64), (4, 67)] {
        manager.note_on_addressed(
            address(id),
            note,
            100.0,
            ModalProfileId::Plate,
            1.0,
            0.0,
            0.0,
            1,
            controls(1.0),
        );
    }
    run(&mut manager, 512);
    assert_no_alloc(|| {
        for step in 0..24 {
            let semitones = step as f32 / 4.0 - 3.0;
            manager.set_note_tuning(address(3), 64, semitones);
            manager.set_poly_pressure_addressed(address(1), 60, step as f32 / 24.0);
            manager.set_pitch_bend_semitones(semitones * 0.5);
            run(&mut manager, 64);
        }
        manager.note_off_addressed(address(2), 60);
        manager.note_off_addressed(NoteAddress::default(), 67);
        run(&mut manager, 256);
        manager.choke(address(1), 60);
        manager.choke(address(99), 64);
        run(&mut manager, 256);
        manager.note_on_addressed(
            address(5),
            72,
            100.0,
            ModalProfileId::Pipe,
            1.0,
            0.0,
            0.0,
            2,
            controls(1.0),
        );
        run(&mut manager, 256);
    });
}

/// Space Mode changes crossfade and then clear the outgoing processor
/// (`smooth-space-and-width`): every mode to every other, mid-fade changes
/// included, while Space Amount and Spread Width move.
/// A Quality change while audio plays crossfades the diode stage's old and
/// new oversampling (`smooth-quality-switch-and-stereo-factory`), from
/// preallocated filter memory: switching between every pair, and again
/// mid-fade, doesn't allocate.
#[test]
fn quality_changes_are_alloc_free() {
    use corrosion::dsp::post_processing::{PostProcessingChain, PostQualityMode};
    let mut chain = PostProcessingChain::new();
    chain.set_sample_rate(SAMPLE_RATE as f32);
    let modes = [
        PostQualityMode::Eco,
        PostQualityMode::Normal,
        PostQualityMode::High,
        PostQualityMode::Render,
    ];
    let feed = |chain: &mut PostProcessingChain, frames: usize, start: usize| {
        for i in start..start + frames {
            let x = 0.9 * (i as f32 * 0.05).sin();
            let _ = chain.process(x, x);
        }
    };
    feed(&mut chain, 4_800, 0);
    assert_no_alloc(|| {
        let mut t = 0;
        for &from in &modes {
            for &to in &modes {
                chain.set_quality_mode(from);
                feed(&mut chain, 400, t); // past the 3 ms fade
                t += 400;
                chain.set_quality_mode(to);
                feed(&mut chain, 50, t); // mid-fade
                t += 50;
                chain.set_quality_mode(from); // a change during the fade
                feed(&mut chain, 400, t);
                t += 400;
            }
        }
    });
}

#[test]
fn space_mode_changes_are_alloc_free() {
    use corrosion::dsp::post_processing::{PostProcessingChain, SpaceMode};
    let mut chain = PostProcessingChain::new();
    chain.set_sample_rate(SAMPLE_RATE as f32);
    chain.set_space_mode(SpaceMode::Factory);
    chain.set_space_amount(1.0);
    let modes = [
        SpaceMode::Off,
        SpaceMode::Factory,
        SpaceMode::Spring,
        SpaceMode::Echo,
    ];
    let feed = |chain: &mut PostProcessingChain, frames: usize, start: usize| {
        for i in start..start + frames {
            let x = 0.3 * (i as f32 * 0.05).sin();
            let _ = chain.process(x, x);
        }
    };
    feed(&mut chain, 4_800, 0);
    assert_no_alloc(|| {
        let mut t = 0;
        for &from in &modes {
            for &to in &modes {
                chain.set_space_mode(from);
                feed(&mut chain, 2_000, t); // past the 20 ms fade and its clear
                t += 2_000;
                chain.set_space_mode(to);
                feed(&mut chain, 300, t); // mid-fade
                t += 300;
                chain.set_space_mode(from); // a change during the fade
                chain.set_space_amount(if t % 2 == 0 { 0.3 } else { 0.9 });
                chain.set_spread_params(0.02, 0.5);
                feed(&mut chain, 2_000, t);
                t += 2_000;
            }
        }
    });
}

#[test]
fn plugin_reset_is_alloc_free() {
    use nih_plug::prelude::Plugin;

    let mut plugin = corrosion::Corrosion::default();
    assert_no_alloc(|| {
        plugin.reset();
    });
}

#[test]
fn reset_with_sounding_voices_is_alloc_free_and_silent() {
    let mut manager = VoiceManager::new();
    for i in 0..MAX_VOICES {
        manager.note_on_with_controls(
            48 + i as u8,
            110.0,
            PROFILES[i % PROFILES.len()],
            1.0,
            0.2,
            0.5,
            i as i32,
            controls(1.0),
        );
    }
    run(&mut manager, 2_400);
    let mut after_reset = Vec::with_capacity(4_800);
    assert_no_alloc(|| {
        manager.reset();
        for _ in 0..4_800 {
            after_reset.push(manager.process_sample(SAMPLE_RATE));
        }
    });
    assert!(
        after_reset.iter().all(|&s| s == 0.0),
        "output must be silent after reset"
    );
}

/// A host sample-rate change rates every voice, idle ones included, and a
/// note-on on a voice that played before restarts its exciter from rest;
/// neither may allocate (`m03-m20-start-at-host-rate-and-report-latency`).
#[test]
fn rate_change_and_retrigger_are_alloc_free() {
    let mut manager = VoiceManager::new();
    for exciter in EXCITERS {
        manager.note_on_with_controls(
            48 + exciter as u8,
            100.0,
            ModalProfileId::Plate,
            1.0,
            0.0,
            0.5,
            exciter,
            controls(1.0),
        );
    }
    run(&mut manager, 4_800);
    assert_no_alloc(|| {
        for rate in [96_000, 44_100, 48_000] {
            manager.set_sample_rate(rate);
            for exciter in EXCITERS {
                manager.note_on_with_controls(
                    48 + exciter as u8,
                    100.0,
                    ModalProfileId::Plate,
                    1.0,
                    0.0,
                    0.5,
                    exciter,
                    controls(1.0),
                );
                for _ in 0..480 {
                    let _ = manager.process_sample(rate);
                }
            }
        }
    });
}

/// Spec "Draining does not allocate" (`add-editor-keyboard`): the audio
/// side drains editor note-ons and note-offs and a release-all, plays them
/// on the voices, and publishes the held notes, all inside the checked zone.
/// (`Corrosion::handle_editor_notes` is this drain feeding
/// `handle_note_event`, whose note-on and note-off paths the tests above
/// cover.)
#[test]
fn editor_note_drain_is_alloc_free() {
    use corrosion::gui_notes::{EditorNoteEvent, EditorNoteState, EditorNotes};
    let shared = EditorNotes::new();
    let mut state = EditorNoteState::default();
    let mut manager = VoiceManager::new();
    for note in [60u8, 64, 67] {
        assert!(shared.try_push(EditorNoteEvent::On {
            note,
            velocity: 100
        }));
    }
    assert!(shared.try_push(EditorNoteEvent::Off { note: 64 }));
    shared.request_release_all();
    run(&mut manager, 64);
    assert_no_alloc(|| {
        state.drain(&shared, |event| match event {
            EditorNoteEvent::On { note, velocity } => manager.note_on_with_controls(
                note,
                f32::from(velocity) / 127.0,
                ModalProfileId::Plate,
                1.0,
                0.0,
                0.0,
                1,
                controls(1.0),
            ),
            EditorNoteEvent::Off { note } => manager.note_off(note),
        });
        run(&mut manager, 256);
        shared.publish_held(manager.active_notes());
    });
    assert!(shared.held().is_empty());
}

/// Spec "Pad note-ons in a checked zone" (`per-key-kits`): the audio side
/// reads pads from the table and starts voices from them, and renders them,
/// inside the checked zone, while another thread assigns and clears pads.
#[test]
fn pad_note_ons_are_alloc_free_while_pads_are_assigned() {
    use corrosion::kit::{KitPad, KitTable};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;

    let pad = KitPad::from_params(36, &corrosion::CorrosionParams::default(), 0, 0.0)
        .build()
        .expect("a default pad builds");
    let table = Arc::new(KitTable::new());
    for key in [36u8, 38, 42] {
        table.set(key, Some(pad));
    }
    let stop = Arc::new(AtomicBool::new(false));
    let writer = {
        let (table, stop) = (Arc::clone(&table), Arc::clone(&stop));
        std::thread::spawn(move || {
            let mut on = false;
            while !stop.load(Ordering::Relaxed) {
                table.set(38, on.then_some(pad));
                on = !on;
            }
        })
    };
    let mut manager = VoiceManager::new();
    let address = NoteAddress {
        voice_id: None,
        channel: 0,
    };
    assert_no_alloc(|| {
        for _ in 0..200 {
            for key in [36u8, 38, 42, 40] {
                if let Some(pad) = table.get(key) {
                    pad.play(&mut manager, address, key, 100.0, 1.0);
                }
            }
            run(&mut manager, 32);
            for key in [36u8, 38, 42] {
                manager.note_off(key);
            }
        }
    });
    stop.store(true, Ordering::Relaxed);
    writer.join().unwrap();
}

/// Allocates inside `assert_no_alloc` on purpose. Run only as a child
/// process by `the_checker_is_armed`, since the checker aborts the process.
#[test]
#[ignore = "aborts the process by design; run by the_checker_is_armed"]
fn allocation_aborts_under_the_checker() {
    assert_no_alloc(|| {
        let v: Vec<u64> = Vec::with_capacity(64);
        std::hint::black_box(v);
    });
}

/// Proves the checking allocator is installed: the deliberate allocation
/// above must kill its process. Without it every other test here would pass
/// vacuously. `Cargo.toml` leaves the checker off on Windows, so there it is
/// required only where CI turns it on and sets `CORROSION_EXPECT_ALLOC_CHECKER`.
#[test]
fn the_checker_is_armed() {
    if cfg!(windows) && std::env::var_os("CORROSION_EXPECT_ALLOC_CHECKER").is_none() {
        return;
    }
    let exe = std::env::current_exe().expect("test binary path");
    let output = std::process::Command::new(exe)
        .args([
            "allocation_aborts_under_the_checker",
            "--exact",
            "--ignored",
            "--test-threads=1",
        ])
        .output()
        .expect("run the test binary");
    assert!(
        !output.status.success(),
        "an allocation under assert_no_alloc did not abort: the checking allocator is not installed\n\
         child status: {:?}\nchild stdout:\n{}\nchild stderr:\n{}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
}
