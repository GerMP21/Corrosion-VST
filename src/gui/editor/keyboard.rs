//! The piano strip under the panels, the computer keys that play it, and Kit
//! mode's bar.

use super::*;

/// The strip's height at 100 % UI scale, and the gap above it.
pub(super) const KEYBOARD_STRIP_BASE_HEIGHT: f32 = 64.0;

pub(super) const KEYBOARD_STRIP_BASE_GAP: f32 = 8.0;

/// Black keys' width and length, relative to a white key.
const BLACK_KEY_WIDTH: f32 = 0.6;

const BLACK_KEY_LENGTH: f32 = 0.62;

/// Mouse velocity at the top of a key (it reaches 1.0 at the bottom).
const KEY_TOP_VELOCITY: f32 = 0.25;

/// The keyboard strip's editor-side state.
pub(super) struct KeyboardStrip {
    sender: crate::gui_notes::NoteSender,
    /// The note the mouse holds, if any.
    mouse_note: Option<u8>,
    /// Whether the strip was live last frame: window focused and the
    /// pointer over the editor.
    pub(super) focused: bool,
    /// The kit editor's state (`per-key-kits`).
    pub(super) kit: KitEditor,
}

/// The kit bar's state (`per-key-kits`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct KitEditor {
    /// The key the kit bar acts on.
    pub(super) selected: Option<u8>,
    /// Every key plays and is selectable, not only the kit zone.
    full_keyboard: bool,
    /// The pitch the editor's sound was last heard at: the last note
    /// played outside Kit mode, or a loaded pad's key plus its tune.
    /// Assign sets the tune from it.
    pub(super) last_auditioned: Option<u8>,
}

impl KeyboardStrip {
    pub(super) fn new(shared: Arc<crate::gui_notes::EditorNotes>) -> Self {
        Self {
            sender: crate::gui_notes::NoteSender::new(shared),
            mouse_note: None,
            focused: true,
            kit: KitEditor::default(),
        }
    }

    /// The window opened again: the audio thread released the editor's
    /// notes when it closed.
    pub(super) fn reopened(&mut self) {
        self.sender.forget_held();
        self.mouse_note = None;
        self.focused = true;
    }

    /// Release everything the strip holds (focus lost).
    pub(super) fn release_all(&mut self) {
        self.sender.release_all_held();
        self.mouse_note = None;
    }
}

/// The strip's keys inside `rect`: white keys first, then black keys, so
/// [`key_at`] can test the black keys (drawn on top) first.
fn strip_keys(rect: egui::Rect) -> Vec<(u8, egui::Rect)> {
    use crate::gui_notes::{is_black_key, STRIP_HIGH_NOTE, STRIP_LOW_NOTE};
    let notes = STRIP_LOW_NOTE..=STRIP_HIGH_NOTE;
    let whites = notes.clone().filter(|&n| !is_black_key(n)).count();
    let white_width = rect.width() / whites as f32;
    let mut keys = Vec::with_capacity(notes.clone().count());
    let mut blacks = Vec::new();
    let mut white_index = 0;
    for note in notes {
        if is_black_key(note) {
            let boundary = rect.min.x + white_index as f32 * white_width;
            let half = white_width * BLACK_KEY_WIDTH * 0.5;
            blacks.push((
                note,
                egui::Rect::from_min_max(
                    egui::pos2(boundary - half, rect.min.y),
                    egui::pos2(
                        boundary + half,
                        rect.min.y + rect.height() * BLACK_KEY_LENGTH,
                    ),
                ),
            ));
        } else {
            let left = rect.min.x + white_index as f32 * white_width;
            keys.push((
                note,
                egui::Rect::from_min_max(
                    egui::pos2(left, rect.min.y),
                    egui::pos2(left + white_width, rect.max.y),
                ),
            ));
            white_index += 1;
        }
    }
    keys.extend(blacks);
    keys
}

/// The note under `pos`, black keys first.
fn key_at(keys: &[(u8, egui::Rect)], pos: egui::Pos2) -> Option<u8> {
    keys.iter()
        .rev()
        .find(|(_, rect)| rect.contains(pos))
        .map(|&(note, _)| note)
}

/// Mouse velocity for a press at height `y` on a key spanning `key`.
fn press_velocity(key: egui::Rect, y: f32) -> u8 {
    let depth = ((y - key.min.y) / key.height().max(1.0)).clamp(0.0, 1.0);
    let velocity = KEY_TOP_VELOCITY + (1.0 - KEY_TOP_VELOCITY) * depth;
    (velocity * 127.0).round().clamp(1.0, 127.0) as u8
}

/// The letter of a key event's key: the physical key when the backend
/// gives one, else the logical key (egui-baseview gives no physical key).
fn key_letter(key: egui::Key, physical_key: Option<egui::Key>) -> Option<char> {
    let name = physical_key.unwrap_or(key).name();
    let mut chars = name.chars();
    match (chars.next(), chars.next()) {
        (Some(letter), None) if letter.is_ascii_alphabetic() => Some(letter),
        _ => None,
    }
}

/// The mapped-key actions in one frame's events, as (letter, pressed,
/// repeat). X11 auto-repeat arrives as a key-up immediately followed by a
/// key-down of the same key, which baseview doesn't flag: such a pair
/// becomes one repeat, so a held key doesn't retrigger. A person can't
/// release and press a key again within one frame.
fn key_actions(events: &[egui::Event]) -> Vec<(char, bool, bool)> {
    let mut actions: Vec<(char, bool, bool)> = Vec::new();
    for event in events {
        if let egui::Event::Key {
            key,
            physical_key,
            pressed,
            repeat,
            ..
        } = *event
        {
            let Some(letter) = key_letter(key, physical_key) else {
                continue;
            };
            if pressed && actions.last() == Some(&(letter, false, false)) {
                actions.pop();
                actions.push((letter, true, true));
            } else {
                actions.push((letter, pressed, repeat));
            }
        }
    }
    actions
}

/// The kit bar's height at 100 % UI scale (`per-key-kits`).
pub(super) const KIT_BAR_BASE_HEIGHT: f32 = 24.0;

/// Locked keys' fills in Kit mode (outside the zone, Full keyboard off).
const KIT_LOCKED_WHITE: egui::Color32 = egui::Color32::from_rgb(0x5A, 0x5A, 0x5A);

const KIT_LOCKED_BLACK: egui::Color32 = egui::Color32::from_rgb(0x2A, 0x2A, 0x2A);

/// Height of the band marking a key with a pad, at 100 %.
const KIT_PAD_BAND: f32 = 4.0;

/// A note's name in the plugin's naming (middle C, MIDI 60, is C4).
fn note_name(note: u8) -> String {
    const NAMES: [&str; 12] = [
        "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
    ];
    format!(
        "{}{}",
        NAMES[usize::from(note % 12)],
        i32::from(note / 12) - 1
    )
}

/// Whether the editor may play and select `note`: everything outside Kit
/// mode; in Kit mode the kit zone, or everything with Full keyboard on.
fn key_unlocked(kit_mode: bool, kit: &KitEditor, note: u8) -> bool {
    !kit_mode || kit.full_keyboard || crate::kit::KIT_ZONE.contains(&note)
}

/// Store `pad` in the kit and the audio thread's table; a pad that can't
/// be built leaves its key empty in the table, as loading a kit does.
fn store_pad(params: &CorrosionParams, pad: crate::kit::KitPad) {
    let key = pad.key;
    let built = pad.build();
    params
        .kit
        .write()
        .unwrap_or_else(|e| e.into_inner())
        .set(pad);
    params.kit_table.set(key, built);
}

/// Remove the pad on `key` from the kit and the table.
fn clear_pad(params: &CorrosionParams, key: u8) {
    params
        .kit
        .write()
        .unwrap_or_else(|e| e.into_inner())
        .clear(key);
    params.kit_table.set(key, None);
}

/// Load `pad`'s sound into the editor's parameters: every pad parameter
/// but the macros (they also drive the shared post chain), one host
/// gesture each, as loading a preset does. A pad whose values can't be
/// built loads nothing.
fn load_pad(params: &CorrosionParams, setter: &ParamSetter, pad: &crate::kit::KitPad) {
    let Ok(loaded) = pad.params() else {
        return;
    };
    let values: std::collections::HashMap<String, f32> = loaded
        .param_map()
        .into_iter()
        // SAFETY: the pointers come from `loaded`, alive for this call.
        .map(|(id, ptr, _)| (id, unsafe { ptr.modulated_plain_value() }))
        .collect();
    for (id, ptr, _) in params.param_map() {
        if !crate::kit::is_pad_param(&id) || crate::kit::PAD_MACRO_PARAMS.contains(&id.as_str()) {
            continue;
        }
        let Some(&plain) = values.get(&id) else {
            continue;
        };
        // SAFETY: `ptr` comes from the plugin's own parameter map, which
        // outlives the editor.
        unsafe {
            let normalized = ptr.preview_normalized(plain);
            setter.raw_context.raw_begin_set_parameter(ptr);
            setter
                .raw_context
                .raw_set_parameter_normalized(ptr, normalized);
            setter.raw_context.raw_end_set_parameter(ptr);
        }
    }
}

/// Select `note` in the kit bar; a key with a pad loads its sound.
fn select_kit_key(params: &CorrosionParams, setter: &ParamSetter, kit: &mut KitEditor, note: u8) {
    kit.selected = Some(note);
    let pad = params
        .kit
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .pad(note)
        .cloned();
    if let Some(pad) = pad {
        load_pad(params, setter, &pad);
        kit.last_auditioned = u8::try_from(i32::from(note) + pad.tune).ok();
    }
}

/// The kit bar (`per-key-kits`): the selected key, its pad's tune, Assign,
/// Clear and the Full keyboard toggle.
pub(super) fn render_kit_bar(
    ui: &mut egui::Ui,
    params: &CorrosionParams,
    _setter: &ParamSetter,
    strip: &mut KeyboardStrip,
    scale: f32,
) {
    let size = egui::vec2(ui.available_width(), KIT_BAR_BASE_HEIGHT * scale);
    let font = egui::FontId::proportional(font_size(scale, 0.0101852));
    ui.allocate_ui_with_layout(
        size,
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.set_min_size(size);
            let kit = &mut strip.kit;
            let selected = kit.selected;
            let pad = selected.and_then(|key| {
                params
                    .kit
                    .read()
                    .unwrap_or_else(|e| e.into_inner())
                    .pad(key)
                    .cloned()
            });
            let key_label = selected.map_or_else(
                || "KEY —".to_string(),
                |key| format!("KEY {} ({key})", note_name(key)),
            );
            ui.label(
                egui::RichText::new(key_label)
                    .font(font.clone())
                    .color(SAFETY_YELLOW),
            );
            ui.add_space(8.0 * scale);
            ui.label(
                egui::RichText::new("Tune")
                    .font(font.clone())
                    .color(MUTED_GREY),
            );
            let mut tune = pad.as_ref().map_or(0, |p| p.tune);
            let tune_edit = ui.add_enabled(
                pad.is_some(),
                egui::DragValue::new(&mut tune)
                    .range(-crate::kit::MAX_TUNE..=crate::kit::MAX_TUNE)
                    .suffix(" st"),
            );
            if tune_edit.changed() {
                if let Some(mut pad) = pad.clone() {
                    pad.tune = tune;
                    store_pad(params, pad);
                }
            }
            ui.add_space(8.0 * scale);
            let assign = ui.add_enabled(
                selected.is_some(),
                egui::Button::new(egui::RichText::new("Assign").font(font.clone())),
            );
            if assign.clicked() {
                if let Some(key) = selected {
                    let tune = kit
                        .last_auditioned
                        .map_or(0, |pitch| i32::from(pitch) - i32::from(key));
                    let level_db = pad.as_ref().map_or(0.0, |p| p.level_db);
                    store_pad(
                        params,
                        crate::kit::KitPad::from_params(key, params, tune, level_db),
                    );
                }
            }
            let clear = ui.add_enabled(
                pad.is_some(),
                egui::Button::new(egui::RichText::new("Clear").font(font.clone())),
            );
            if clear.clicked() {
                if let Some(key) = selected {
                    clear_pad(params, key);
                }
            }
            ui.add_space(8.0 * scale);
            let toggle = ui.add(
                egui::Button::new(egui::RichText::new("Full keyboard").font(font.clone()))
                    .selected(kit.full_keyboard),
            );
            if toggle.clicked() {
                kit.full_keyboard = !kit.full_keyboard;
            }
        },
    );
}

/// The keyboard strip: mouse, computer keys and the held-note highlights.
/// In Kit mode it also selects keys, locks the keys outside the kit zone
/// and marks the keys that have pads (`per-key-kits`).
pub(super) fn render_keyboard_strip(
    ui: &mut egui::Ui,
    strip: &mut KeyboardStrip,
    params: &CorrosionParams,
    setter: &ParamSetter,
    scale: f32,
) {
    use crate::gui_notes::{note_letter_from, NoteSource};
    let kit_mode = PlayMode::from_int(params.play_mode.value()) == PlayMode::Kit;
    strip.sender.set_key_base(if kit_mode {
        crate::gui_notes::KIT_KEY_LOW_NOTE
    } else {
        crate::gui_notes::KEY_LOW_NOTE
    });
    let top = ui.cursor().min.y;
    ui.add_space(KEYBOARD_STRIP_BASE_GAP * scale);
    let size = egui::vec2(ui.available_width(), KEYBOARD_STRIP_BASE_HEIGHT * scale);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click_and_drag());
    ui.painter().rect_filled(
        egui::Rect::from_min_max(egui::pos2(rect.min.x, top), rect.max),
        0.0,
        DARK_STEEL,
    );
    let keys = strip_keys(rect);
    #[cfg(test)]
    DRAWN_KEYBOARD.with(|drawn| *drawn.borrow_mut() = Some((rect, keys.clone())));

    // Computer keys, only while the editor has focus, the pointer is over
    // it, and no text field takes the typing. baseview reports focus loss
    // only on macOS; on Windows and X11 a key held while focus moves away
    // would never see its key-up, so the pointer leaving the window (which
    // baseview reports everywhere) releases the strip's notes too.
    let ctx = ui.ctx().clone();
    let (events, focused, has_pointer) = ctx.input(|input| {
        (
            input.events.clone(),
            input.focused,
            input.pointer.has_pointer(),
        )
    });
    let lost_focus = !focused
        || !has_pointer
        || events.iter().any(|event| {
            matches!(
                event,
                egui::Event::WindowFocused(false) | egui::Event::PointerGone
            )
        });
    if lost_focus && strip.focused {
        strip.release_all();
        // egui marks a press of a key it still thinks is down as a repeat,
        // and the key-up may have gone to another window: forget the mapped
        // keys so the next press plays.
        ctx.input_mut(|input| {
            input.keys_down.retain(|&key| {
                key_letter(key, None)
                    .and_then(crate::gui_notes::key_note)
                    .is_none()
            });
        });
    }
    strip.focused = !lost_focus;
    let gate_open = strip.focused && !ctx.wants_keyboard_input();
    for (letter, pressed, repeat) in key_actions(&events) {
        strip.sender.key_event(letter, pressed, repeat, gate_open);
        if pressed && !repeat && gate_open && !kit_mode {
            if let Some(note) = crate::gui_notes::key_note_from(letter, strip.sender.key_base()) {
                strip.kit.last_auditioned = Some(note);
            }
        }
    }

    // Mouse: the key under the pointer while the button is down on the
    // strip; moving onto another key is a glissando.
    let target = if response.is_pointer_button_down_on() && strip.focused {
        ctx.input(|input| input.pointer.interact_pos())
            .and_then(|pos| key_at(&keys, pos).map(|note| (note, pos)))
            // Locked keys (Kit mode, outside the zone) neither play nor
            // select.
            .filter(|&(note, _)| key_unlocked(kit_mode, &strip.kit, note))
    } else {
        None
    };
    if target.map(|(note, _)| note) != strip.mouse_note {
        let was_down = strip.mouse_note.is_some();
        if let Some(previous) = strip.mouse_note.take() {
            strip.sender.release(previous, NoteSource::Mouse);
        }
        if let Some((note, pos)) = target {
            if kit_mode {
                // A press (not a glissando onto it) selects the key.
                if !was_down {
                    select_kit_key(params, setter, &mut strip.kit, note);
                }
            } else {
                strip.kit.last_auditioned = Some(note);
            }
            let key_rect = keys
                .iter()
                .find(|(n, _)| *n == note)
                .map_or(rect, |&(_, r)| r);
            strip
                .sender
                .press(note, press_velocity(key_rect, pos.y), NoteSource::Mouse);
            strip.mouse_note = Some(note);
        }
    }
    strip.sender.flush();

    // Paint: white keys, then black keys over them. In Kit mode, locked
    // keys are greyed, keys with a pad get a band along the top and the
    // selected key an outline.
    let held = strip.sender.shared().held();
    let pad_keys: Vec<u8> = if kit_mode {
        params.kit_table.keys().collect()
    } else {
        Vec::new()
    };
    let painter = ui.painter();
    let outline = egui::Stroke::new((scale).max(0.5), RECESSED_BG);
    let font = egui::FontId::proportional(font_size(scale, 0.0083333));
    let key_base = strip.sender.key_base();
    let mut lit = false;
    for &(note, key_rect) in &keys {
        let black = crate::gui_notes::is_black_key(note);
        let on = strip.sender.holds_any(note) || held.contains(note);
        let locked = !key_unlocked(kit_mode, &strip.kit, note);
        lit |= on;
        let fill = match (black, on, locked) {
            (false, true, _) => DANGER_RED.linear_multiply(0.75),
            (true, true, _) => DANGER_RED,
            (false, false, false) => OFF_WHITE,
            (false, false, true) => KIT_LOCKED_WHITE,
            (true, false, false) => RECESSED_BG,
            (true, false, true) => KIT_LOCKED_BLACK,
        };
        let key_rect = if black {
            key_rect
        } else {
            key_rect.shrink2(egui::vec2(0.5 * scale, 0.0))
        };
        painter.rect_filled(key_rect, 1.0 * scale, fill);
        painter.rect_stroke(key_rect, 1.0 * scale, outline, egui::StrokeKind::Inside);
        if pad_keys.contains(&note) {
            let band = egui::Rect::from_min_size(
                key_rect.min,
                egui::vec2(key_rect.width(), KIT_PAD_BAND * scale),
            );
            painter.rect_filled(band, 0.0, SAFETY_YELLOW);
        }
        if kit_mode && strip.kit.selected == Some(note) {
            painter.rect_stroke(
                key_rect,
                1.0 * scale,
                egui::Stroke::new(2.0 * scale, SAFETY_YELLOW),
                egui::StrokeKind::Inside,
            );
        }
        if let Some(letter) = note_letter_from(note, key_base) {
            painter.text(
                egui::pos2(key_rect.center().x, key_rect.max.y - 3.0 * scale),
                egui::Align2::CENTER_BOTTOM,
                letter.to_string(),
                font.clone(),
                if black {
                    OFF_WHITE.linear_multiply(0.6)
                } else {
                    MUTED_GREY
                },
            );
        }
    }
    // Keep repainting while anything is held or lit, so the highlight
    // follows notes that end on the audio side.
    if lit || strip.mouse_note.is_some() {
        ctx.request_repaint();
    } else {
        ctx.request_repaint_after(std::time::Duration::from_millis(50));
    }
}
