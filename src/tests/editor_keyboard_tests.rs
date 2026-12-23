
use crate::gui_notes::EditorNoteEvent;
use nih_plug::prelude::NoteEvent;

const SR: u32 = 48_000;
const BLOCK: usize = 256;

/// Render one block, with `host` as the block's host events, and return
/// the output samples.
fn block(plugin: &mut crate::Corrosion, host: Vec<NoteEvent<()>>) -> Vec<(f32, f32)> {
    let mut host = host.into_iter();
    let mut next = host.next();
    let mut out = Vec::with_capacity(BLOCK);
    plugin.process_block(
        BLOCK,
        SR,
        None,
        &mut next,
        || host.next(),
        |_, frame, _| out.push(frame),
    );
    out
}

fn held(plugin: &crate::Corrosion) -> Vec<u8> {
    let mut notes: Vec<u8> = plugin.voice_manager.active_notes().collect();
    notes.sort_unstable();
    notes
}

/// Spec "An editor note plays a voice": an editor note-on renders
/// exactly like a host note-on on channel 0 with no voice ID.
#[test]
fn an_editor_note_plays_like_a_host_note() {
    let mut editor = crate::Corrosion::default();
    let mut host = crate::Corrosion::default();
    assert!(editor.editor_notes.try_push(EditorNoteEvent::On {
        note: 60,
        velocity: 100
    }));
    let host_on = NoteEvent::NoteOn {
        timing: 0,
        voice_id: None,
        channel: 0,
        note: 60,
        velocity: 100.0 / 127.0,
    };
    let mut a = block(&mut editor, Vec::new());
    let mut b = block(&mut host, vec![host_on]);
    assert_eq!(held(&editor), vec![60]);
    for _ in 0..4 {
        a.extend(block(&mut editor, Vec::new()));
        b.extend(block(&mut host, Vec::new()));
    }
    assert!(
        a.iter().any(|&(l, _)| l.abs() > 1e-4),
        "the editor note is silent"
    );
    assert_eq!(a, b);
}

/// Spec "Order is kept".
#[test]
fn editor_events_keep_their_order_in_one_block() {
    let mut plugin = crate::Corrosion::default();
    for event in [
        EditorNoteEvent::On {
            note: 60,
            velocity: 100,
        },
        EditorNoteEvent::Off { note: 60 },
        EditorNoteEvent::On {
            note: 62,
            velocity: 100,
        },
    ] {
        assert!(plugin.editor_notes.try_push(event));
    }
    let _ = block(&mut plugin, Vec::new());
    assert_eq!(held(&plugin), vec![62]);
}

/// Editor notes come before the block's host events.
#[test]
fn editor_notes_come_before_host_events() {
    let mut plugin = crate::Corrosion::default();
    plugin.editor_notes.try_push(EditorNoteEvent::On {
        note: 60,
        velocity: 100,
    });
    let host_off = NoteEvent::NoteOff {
        timing: 0,
        voice_id: None,
        channel: 0,
        note: 60,
        velocity: 0.0,
    };
    let _ = block(&mut plugin, vec![host_off]);
    assert!(held(&plugin).is_empty());
}

/// Spec "Closing the editor releases held notes", on the engine side:
/// a release-all stops editor notes and leaves host notes alone.
#[test]
fn release_all_stops_only_editor_notes() {
    let mut plugin = crate::Corrosion::default();
    plugin.editor_notes.try_push(EditorNoteEvent::On {
        note: 60,
        velocity: 100,
    });
    let host_on = NoteEvent::NoteOn {
        timing: 0,
        voice_id: None,
        channel: 0,
        note: 67,
        velocity: 0.8,
    };
    let _ = block(&mut plugin, vec![host_on]);
    assert_eq!(held(&plugin), vec![60, 67]);
    plugin.editor_notes.request_release_all();
    let _ = block(&mut plugin, Vec::new());
    assert_eq!(held(&plugin), vec![67]);
}

/// Spec "Host MIDI lights a key".
#[test]
fn host_notes_are_published_as_held() {
    let mut plugin = crate::Corrosion::default();
    let on = NoteEvent::NoteOn {
        timing: 10,
        voice_id: None,
        channel: 0,
        note: 64,
        velocity: 0.8,
    };
    let _ = block(&mut plugin, vec![on]);
    assert!(plugin.editor_notes.held().contains(64));
    let off = NoteEvent::NoteOff {
        timing: 10,
        voice_id: None,
        channel: 0,
        note: 64,
        velocity: 0.0,
    };
    let _ = block(&mut plugin, vec![off]);
    assert!(!plugin.editor_notes.held().contains(64));
}
