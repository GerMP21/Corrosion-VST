mod browser;
mod exciter_column;
mod header;
mod keyboard;
mod output_meter;
mod processing_column;
mod resonator_column;
mod widgets;

use browser::*;
use exciter_column::*;
use header::*;
use keyboard::*;
use output_meter::OutputMeterView;
use processing_column::*;
use resonator_column::*;
use widgets::*;

use super::controls::*;
use super::palette;
#[cfg(feature = "gui")]
use nih_plug::params::persist::PersistentField;
use nih_plug::prelude::*;
#[cfg(feature = "gui")]
use nih_plug_egui::{create_egui_editor, egui, resizable_window::ResizableWindow, EguiState};
use std::sync::Arc;

use crate::params::{
    exciter_model_items, CorrosionParams, ExciterFamily, ExciterType, Object, PlayMode,
};
use crate::Preset;

/// Parameters deliberately left without an editor control, each with the
/// reason. `editor_covers_every_parameter` fails for any other parameter the
/// editor doesn't draw (`h05-expose-missing-gui-controls`).
// Read by the coverage test only.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) const HOST_ONLY_PARAMS: &[(&str, &str)] = &[];

#[cfg(test)]
thread_local! {
    /// Parameters drawn by an editor widget since the last clear (tests only).
    static DRAWN_PARAMS: std::cell::RefCell<std::collections::HashSet<ParamPtr>> =
        std::cell::RefCell::new(std::collections::HashSet::new());
}

#[cfg(test)]
thread_local! {
    /// The colour the brickwall panel's dot was last drawn in (tests only).
    static DRAWN_DIODE_DOT: std::cell::Cell<Option<egui::Color32>> =
        const { std::cell::Cell::new(None) };
}

#[cfg(test)]
thread_local! {
    /// The help text each drawn control was given since the last clear
    /// (tests only; `add-parameter-tooltips`).
    static DRAWN_HELP: std::cell::RefCell<std::collections::HashMap<ParamPtr, String>> =
        std::cell::RefCell::new(std::collections::HashMap::new());
    /// Each drawn control's help badge and widget rects, in that order
    /// (tests only).
    static DRAWN_BADGES: std::cell::RefCell<std::collections::HashMap<ParamPtr, (egui::Rect, egui::Rect)>> =
        std::cell::RefCell::new(std::collections::HashMap::new());
}

/// Records the help text a control was drawn with (tests only; a no-op
/// otherwise).
#[inline]
fn note_help(_param: ParamPtr, _help: &str) {
    #[cfg(test)]
    DRAWN_HELP.with(|drawn| {
        drawn.borrow_mut().insert(_param, _help.to_string());
    });
}

/// Records where a control's help badge and the control itself were drawn
/// (tests only; a no-op otherwise).
#[inline]
fn note_badge(_param: ParamPtr, _badge: egui::Rect, _widget: egui::Rect) {
    #[cfg(test)]
    DRAWN_BADGES.with(|drawn| {
        drawn.borrow_mut().insert(_param, (_badge, _widget));
    });
}

/// Records the colour the diode dot was drawn in (tests only; a no-op
/// otherwise).
#[inline]
fn note_diode_dot(_colour: egui::Color32) {
    #[cfg(test)]
    DRAWN_DIODE_DOT.with(|dot| dot.set(Some(_colour)));
}

/// Records that a widget drew `param` (tests only; a no-op otherwise).
#[inline]
fn note_drawn(_param: ParamPtr) {
    #[cfg(test)]
    DRAWN_PARAMS.with(|drawn| {
        drawn.borrow_mut().insert(_param);
    });
}

// ---------------------------------------------------------------------------
// Design tokens – industrial / brutalist palette (values in `super::palette`)
// ---------------------------------------------------------------------------

/// An egui colour from a palette entry (`super::palette`).
const fn rgb([r, g, b]: [u8; 3]) -> egui::Color32 {
    egui::Color32::from_rgb(r, g, b)
}

const CHARCOAL: egui::Color32 = rgb(palette::CHARCOAL);
const DARK_STEEL: egui::Color32 = rgb(palette::DARK_STEEL);
const CONCRETE: egui::Color32 = rgb(palette::CONCRETE);
const SAFETY_YELLOW: egui::Color32 = rgb(palette::SAFETY_YELLOW);
const RUST_ORANGE: egui::Color32 = rgb(palette::RUST_ORANGE);
const DANGER_RED: egui::Color32 = rgb(palette::DANGER_RED);
const OFF_WHITE: egui::Color32 = rgb(palette::OFF_WHITE);
const MUTED_GREY: egui::Color32 = rgb(palette::MUTED_GREY);
const STEEL_LIGHT: egui::Color32 = rgb(palette::STEEL_LIGHT);
const _STEEL_MID: egui::Color32 = egui::Color32::from_rgb(0x44, 0x44, 0x44);
const RECESSED_BG: egui::Color32 = rgb(palette::RECESSED_BG);
const FADER_TRACK_BG: egui::Color32 = rgb(palette::FADER_TRACK_BG);
const THUMB_BG: egui::Color32 = rgb(palette::THUMB_BG);
const THUMB_BORDER: egui::Color32 = rgb(palette::THUMB_BORDER);

/// Logical editor width for the 100% UI scale.
const BASE_EDITOR_WIDTH: u32 = 1080;
/// Logical height the panels are laid out against (`height_pct`) at the
/// 100% UI scale. The keyboard strip sits below it.
const BASE_LAYOUT_HEIGHT: u32 = 768;
/// Logical editor height for the 100% UI scale: the panels' scroll view
/// plus the keyboard strip pinned under it (`add-editor-keyboard`).
const BASE_EDITOR_HEIGHT: u32 =
    BASE_LAYOUT_HEIGHT + (KEYBOARD_STRIP_BASE_HEIGHT + KEYBOARD_STRIP_BASE_GAP) as u32;

// ---------------------------------------------------------------------------
// State
// ---------------------------------------------------------------------------

/// The loaded preset as `CorrosionParams` holds it.
type LoadedPresetCell = Arc<std::sync::RwLock<Option<crate::presets::LoadedPreset>>>;

struct EditorUiState {
    // Read by the plugin window's resize request only (not the web editor).
    #[cfg_attr(not(feature = "gui"), allow(dead_code))]
    last_ui_scale: i32,
    #[cfg_attr(not(feature = "gui"), allow(dead_code))]
    last_requested_size: (u32, u32),
    factory_presets: Vec<PresetEntry>,
    /// The preset the sound came from, shared with the parameters and saved
    /// with the project. The host may restore it while the editor is open.
    loaded_preset: LoadedPresetCell,
    /// Its index into the factory presets followed by the user presets, kept
    /// by `sync_selection`. `None` when no preset was loaded, or when it isn't
    /// in the bank any more.
    selected_preset: Option<usize>,
    /// The user preset folder (`None` when the platform's variables are
    /// unset), its presets, its folders (relative, `""` for the root), and
    /// how many of its files couldn't be read.
    // The web build keeps user presets in the page instead.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    user_preset_dir: Option<std::path::PathBuf>,
    user_presets: Vec<PresetEntry>,
    user_folders: Vec<String>,
    unreadable_user_presets: usize,
    /// The Save row: the folder to save into (one of `user_folders`), the
    /// typed name, whether it is waiting on an overwrite confirmation, and
    /// the last save or Open folder message (`true` for an error).
    save_folder: String,
    save_name: String,
    confirm_overwrite: bool,
    save_message: Option<(String, bool)>,
    /// The Import or Export dialog while it is open
    /// (`add-preset-import-export`).
    #[cfg(feature = "gui")]
    file_dialog: Option<super::file_dialog::Pending>,
    /// The randomizer's mode (editor state: it shapes the next click, not the
    /// sound) and its randomness, seeded when the editor opens.
    randomizer_mode: crate::randomizer::RandomizerMode,
    randomizer_noise: crate::dsp::utils::noise::Noise,
    /// The diode stage's reduction, published by the audio thread.
    diode_meter: Arc<crate::dsp::DiodeMeter>,
    /// The reduction the limiter dot shows (dB, capped at full brightness)
    /// and the editor time it was last updated.
    diode_dot_db: f32,
    diode_dot_time: Option<f64>,
    /// The output level meter beside the OUTPUT fader.
    output_meter: OutputMeterView,
    /// The keyboard strip at the bottom (`add-editor-keyboard`).
    keyboard: KeyboardStrip,
}

/// The browser's name for a sound that came from no preset: at the defaults,
/// and otherwise.
const INIT_NAME: &str = "Init";
const UNSAVED_NAME: &str = "Unsaved sound";

/// Reductions under this leave the limiter dot at rest.
const DIODE_DOT_REST_DB: f32 = 0.1;
/// The reduction at which the dot is at full brightness.
const DIODE_DOT_FULL_DB: f32 = 6.0;
/// How fast the dot falls back: from full to rest in about 300 ms.
const DIODE_DOT_RELEASE_DB_PER_SECOND: f32 = 20.0;
/// The dot's brightness at rest, as before it was a meter.
const DIODE_DOT_REST_BRIGHTNESS: f32 = 0.3;

/// The dot's colour for a shown reduction: resting under 0.1 dB, then
/// brightening linearly to full `DANGER_RED` at 6 dB
/// (`add-asymmetric-diode-stage`).
fn diode_dot_colour(reduction_db: f32) -> egui::Color32 {
    if reduction_db < DIODE_DOT_REST_DB {
        DANGER_RED.linear_multiply(DIODE_DOT_REST_BRIGHTNESS)
    } else if reduction_db >= DIODE_DOT_FULL_DB {
        DANGER_RED
    } else {
        let t = (reduction_db - DIODE_DOT_REST_DB) / (DIODE_DOT_FULL_DB - DIODE_DOT_REST_DB);
        DANGER_RED
            .linear_multiply(DIODE_DOT_REST_BRIGHTNESS + (1.0 - DIODE_DOT_REST_BRIGHTNESS) * t)
    }
}

impl EditorUiState {
    /// Takes the reduction the audio thread published since the last frame
    /// and returns what the dot shows at editor time `now` (seconds): rising
    /// at once, falling back at `DIODE_DOT_RELEASE_DB_PER_SECOND`.
    fn advance_diode_dot(&mut self, now: f64) -> f32 {
        let fresh = self.diode_meter.take().min(DIODE_DOT_FULL_DB);
        let elapsed = self
            .diode_dot_time
            .map_or(0.0, |previous| (now - previous).max(0.0)) as f32;
        self.diode_dot_time = Some(now);
        let released = (self.diode_dot_db - DIODE_DOT_RELEASE_DB_PER_SECOND * elapsed).max(0.0);
        self.diode_dot_db = fresh.max(released);
        self.diode_dot_db
    }

    fn new(last_ui_scale: i32, last_requested_size: (u32, u32)) -> Self {
        let mut state = Self {
            last_ui_scale,
            last_requested_size,
            factory_presets: load_factory_presets(),
            loaded_preset: Arc::default(),
            selected_preset: None,
            user_preset_dir: crate::presets::user_preset_dir(),
            user_presets: Vec::new(),
            user_folders: vec![String::new()],
            unreadable_user_presets: 0,
            save_folder: String::new(),
            save_name: String::new(),
            confirm_overwrite: false,
            save_message: None,
            #[cfg(feature = "gui")]
            file_dialog: None,
            diode_meter: Arc::new(crate::dsp::DiodeMeter::new()),
            diode_dot_db: 0.0,
            diode_dot_time: None,
            output_meter: OutputMeterView::new(Arc::new(crate::dsp::OutputMeter::new())),
            keyboard: KeyboardStrip::new(Arc::new(crate::gui_notes::EditorNotes::new())),
            randomizer_mode: crate::randomizer::RandomizerMode::Safe,
            randomizer_noise: crate::dsp::utils::noise::Noise::new(clock_seed()),
        };
        state.refresh_user_presets();
        state
    }

    /// Re-read the user preset folder (on editor open and after a save).
    fn refresh_user_presets(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        let (presets, unreadable) = match &self.user_preset_dir {
            Some(dir) => crate::presets::list_user_presets(dir),
            None => (Vec::new(), 0),
        };
        // The web build keeps user presets in the page (`add-web-app`).
        #[cfg(target_arch = "wasm32")]
        let (presets, unreadable) = crate::presets::browser::list();
        self.user_presets = presets
            .into_iter()
            .map(|user| PresetEntry {
                name: user.preset.name.clone(),
                folder: user_display_folder(&user.folder),
                source: PresetSource::User(Box::new(user.preset)),
            })
            .collect();
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.user_folders = match &self.user_preset_dir {
                Some(dir) => crate::presets::list_user_folders(dir),
                None => vec![String::new()],
            };
        }
        #[cfg(target_arch = "wasm32")]
        {
            self.user_folders = crate::presets::browser::folders();
        }
        if !self.user_folders.contains(&self.save_folder) {
            self.save_folder = String::new();
        }
        self.unreadable_user_presets = unreadable;
    }

    /// Re-read the user preset folder, keeping the loaded preset (by folder
    /// and name) selected.
    fn refresh_user_presets_keeping_selection(&mut self) {
        self.refresh_user_presets();
        self.sync_selection();
    }

    /// Point `selected_preset` at the loaded preset. An index that already
    /// names it stays, so the arrows can step past two presets of the same
    /// name.
    fn sync_selection(&mut self) {
        let cell = self.loaded_preset.clone();
        let loaded = cell.read().unwrap_or_else(|e| e.into_inner());
        self.selected_preset = loaded.as_ref().and_then(|loaded| {
            let named = |i: &usize| {
                let entry = self.entry(*i);
                entry.name == loaded.name && entry.folder == loaded.folder
            };
            self.selected_preset
                .filter(|&i| i < self.preset_count())
                .filter(named)
                .or_else(|| (0..self.preset_count()).find(named))
        });
    }

    /// The preset at `index` is the one loaded now.
    fn select(&mut self, index: usize) {
        let entry = self.entry(index);
        let loaded = crate::presets::LoadedPreset {
            folder: entry.folder.clone(),
            name: entry.name.clone(),
        };
        *self
            .loaded_preset
            .write()
            .unwrap_or_else(|e| e.into_inner()) = Some(loaded);
        self.selected_preset = Some(index);
    }

    /// What the browser shows: the loaded preset's name and its folder, or
    /// "Init" / "Unsaved sound" when none was loaded.
    fn shown_preset(&self, params: &CorrosionParams) -> crate::presets::LoadedPreset {
        let loaded = self
            .loaded_preset
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        loaded.unwrap_or_else(|| crate::presets::LoadedPreset {
            folder: Vec::new(),
            name: if crate::presets::is_default_patch(params) {
                INIT_NAME
            } else {
                UNSAVED_NAME
            }
            .to_string(),
        })
    }

    /// Where the arrows go: within the selected preset's folder, or, with
    /// none selected, to the factory bank's first or last preset.
    fn arrow_target(&self, step: isize) -> usize {
        match self.selected_preset {
            Some(index) => self.step_in_folder(index, step),
            None if step > 0 => 0,
            None => self.factory_presets.len().saturating_sub(1),
        }
    }

    /// Factory presets, then user presets.
    fn preset_count(&self) -> usize {
        self.factory_presets.len() + self.user_presets.len()
    }

    fn entry(&self, index: usize) -> &PresetEntry {
        match index.checked_sub(self.factory_presets.len()) {
            None => &self.factory_presets[index],
            Some(user) => &self.user_presets[user],
        }
    }

    fn preset_name(&self, index: usize) -> &str {
        &self.entry(index).name
    }

    fn preset(&self, index: usize) -> Option<Preset> {
        if index >= self.preset_count() {
            return None;
        }
        match &self.entry(index).source {
            PresetSource::Factory(json) => Preset::from_json_str(json).ok(),
            PresetSource::User(preset) => Some((**preset).clone()),
        }
    }

    /// The preset `step` places after (or, negative, before) `index` within
    /// its own folder, wrapping around (spec "Arrows stay in the folder").
    fn step_in_folder(&self, index: usize, step: isize) -> usize {
        let folder = &self.entry(index).folder;
        let same: Vec<usize> = (0..self.preset_count())
            .filter(|&i| &self.entry(i).folder == folder)
            .collect();
        let at = same.iter().position(|&i| i == index).unwrap_or(0) as isize;
        same[(at + step).rem_euclid(same.len() as isize) as usize]
    }

    /// The browser's menu: factory folders, then User.
    fn menu(&self) -> Vec<MenuNode> {
        let mut folders: Vec<(Vec<String>, usize)> = (0..self.preset_count())
            .map(|i| (self.entry(i).folder.clone(), i))
            .collect();
        // User is always there, even empty, so its folder can be reached.
        if self.user_presets.is_empty() {
            folders.push((vec![USER_MENU.to_string()], usize::MAX));
        }
        menu_tree(&folders)
    }

    /// Save the current sound under the typed name into the chosen user
    /// folder, asking before replacing a user preset
    /// (`h05-expose-missing-gui-controls`).
    fn save(&mut self, params: &CorrosionParams, overwrite: bool) {
        #[cfg(not(target_arch = "wasm32"))]
        use crate::presets::save_user_preset;
        use crate::presets::SaveOutcome;
        self.confirm_overwrite = false;
        #[cfg(not(target_arch = "wasm32"))]
        let outcome = {
            let Some(dir) = self.user_preset_dir.clone() else {
                self.save_message =
                    Some(("No user preset folder on this system".to_string(), true));
                return;
            };
            save_user_preset(&dir, &self.save_folder, &self.save_name, params, overwrite)
        };
        // The web build saves into the page's store (`add-web-app`).
        #[cfg(target_arch = "wasm32")]
        let outcome =
            crate::presets::browser::save(&self.save_folder, &self.save_name, params, overwrite);
        match outcome {
            Ok(SaveOutcome::Saved(_)) => {
                let name = self.save_name.trim().to_string();
                self.refresh_user_presets();
                let folder = user_display_folder(&self.save_folder);
                if let Some(user) = self
                    .user_presets
                    .iter()
                    .position(|p| p.name == name && p.folder == folder)
                {
                    self.select(self.factory_presets.len() + user);
                }
                self.save_message = Some((format!("Saved \"{name}\""), false));
            }
            Ok(SaveOutcome::NeedsConfirmation(_)) => self.confirm_overwrite = true,
            Err(error) => self.save_message = Some((format!("Couldn't save: {error}"), true)),
        }
    }

    /// Show the user preset folder in the file manager (creating it first);
    /// a failure goes to the message line.
    #[cfg(not(target_arch = "wasm32"))]
    fn open_user_folder(&mut self) {
        let Some(dir) = self.user_preset_dir.clone() else {
            return;
        };
        if let Err(error) = crate::presets::open_folder(&dir) {
            self.save_message = Some((format!("Couldn't open the folder: {error}"), true));
        }
    }

    /// Import the picked files into the Save row's folder: report what
    /// happened on the message line, select the last imported preset, and
    /// return it for the caller to load (`add-preset-import-export`).
    #[cfg(feature = "gui")]
    fn finish_import(&mut self, answer: super::file_dialog::Answer) -> Option<Preset> {
        use super::file_dialog::Answer;
        let paths = match answer {
            Answer::Picked(paths) => paths,
            Answer::Cancelled => return None,
            Answer::Unavailable => {
                self.save_message = Some((NO_DIALOG_IMPORT.to_string(), true));
                return None;
            }
        };
        let Some(dir) = self.user_preset_dir.clone() else {
            self.save_message = Some(("No user preset folder on this system".to_string(), true));
            return None;
        };
        let report = match crate::presets::import_preset_files(&paths, &dir, &self.save_folder) {
            Ok(report) => report,
            Err(error) => {
                self.save_message = Some((format!("Couldn't import: {error}"), true));
                return None;
            }
        };
        self.save_message = Some(import_message(&report));
        self.refresh_user_presets();
        let preset = report.last?;
        let folder = user_display_folder(&self.save_folder);
        if let Some(user) = self
            .user_presets
            .iter()
            .rposition(|p| p.name == preset.name && p.folder == folder)
        {
            self.select(self.factory_presets.len() + user);
        }
        Some(preset)
    }

    /// Write the current sound where the Export dialog pointed, named after
    /// the file the user chose (`add-preset-import-export`).
    #[cfg(feature = "gui")]
    fn finish_export(&mut self, answer: super::file_dialog::Answer, params: &CorrosionParams) {
        use super::file_dialog::Answer;
        let path = match answer {
            Answer::Picked(mut paths) if !paths.is_empty() => paths.swap_remove(0),
            Answer::Picked(_) | Answer::Cancelled => return,
            Answer::Unavailable => {
                self.save_message = Some((NO_DIALOG_EXPORT.to_string(), true));
                return;
            }
        };
        let name = export_name(&path);
        self.save_message = Some(match crate::presets::export_preset(&name, params, &path) {
            Ok(written) => (
                format!("Exported \"{name}\" to {}", written.display()),
                false,
            ),
            Err(error) => (format!("Couldn't export: {error}"), true),
        });
    }

    /// The name the Export dialog proposes: the typed Save name, else the
    /// name the browser shows.
    #[cfg(feature = "gui")]
    fn export_file_name(&self, params: &CorrosionParams) -> String {
        let typed = self.save_name.trim();
        if typed.is_empty() {
            crate::presets::sanitize_file_name(&self.shown_preset(params).name)
        } else {
            crate::presets::sanitize_file_name(typed)
        }
    }
}

#[derive(Clone, Copy)]
struct KnobDragState {
    /// Where the knob was, as a share of its travel.
    start_share: f32,
    start_pointer_y: f32,
}

/// A seed for the randomizer from the clock. The web build has no clock in
/// `std` (`SystemTime::now` panics on `wasm32-unknown-unknown`): there the
/// page seeds it ([`WebEditor::new`]).
fn clock_seed() -> u32 {
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|elapsed| elapsed.subsec_nanos() ^ elapsed.as_secs() as u32)
            .unwrap_or(1)
    }
    #[cfg(target_arch = "wasm32")]
    {
        1
    }
}

// ---------------------------------------------------------------------------
// Editor creation
// ---------------------------------------------------------------------------

/// The editor in a web page (`add-web-app`): the plugin's editor, drawn
/// into the page's canvas each frame, with the page as its host.
#[cfg(feature = "web-gui")]
pub struct WebEditor {
    params: Arc<CorrosionParams>,
    state: EditorUiState,
    /// The last frame's height in points, for the page to size the canvas.
    content_height: f32,
}

#[cfg(feature = "web-gui")]
impl WebEditor {
    /// An editor for `params`, reading the engine's meters and sending its
    /// keyboard's notes through `editor_notes` (both bridged by
    /// `crate::web::EditorBridge`). `seed` seeds the randomizer.
    pub fn new(
        params: Arc<CorrosionParams>,
        diode_meter: Arc<crate::dsp::DiodeMeter>,
        output_meter: Arc<crate::dsp::OutputMeter>,
        editor_notes: Arc<crate::gui_notes::EditorNotes>,
        seed: u32,
    ) -> Self {
        let scale = params.ui_scale.value();
        let mut state = EditorUiState {
            loaded_preset: params.loaded_preset.clone(),
            diode_meter,
            output_meter: OutputMeterView::new(output_meter),
            keyboard: KeyboardStrip::new(editor_notes),
            randomizer_noise: crate::dsp::utils::noise::Noise::new(seed.max(1)),
            ..EditorUiState::new(scale, scaled_editor_size(ui_scale_factor(scale)))
        };
        state.keyboard.reopened();
        let content_height = scaled_editor_size(ui_scale_factor(scale)).1 as f32;
        Self {
            params,
            state,
            content_height,
        }
    }

    /// The editor's size in points at its UI Scale, for the page to size
    /// the canvas.
    pub fn size(&self) -> (u32, u32) {
        scaled_editor_size(ui_scale_factor(self.params.ui_scale.value()))
    }

    /// Draw one frame. The layout fills the page's width (the UI Scale
    /// setting sizes the plugin's window and has no effect here). The panels
    /// and the keyboard strip are laid out one under the other with no
    /// scroll view: the page sizes the canvas to [`Self::content_height`]
    /// and scrolls itself.
    pub fn frame(&mut self, ctx: &egui::Context, setter: &ParamSetter) {
        let scale = page_scale(ctx.screen_rect().width());
        apply_editor_style(ctx, scale);
        let margin = (width_pct(scale, 0.0074074073)) as i8;
        let mut bottom = 0.0;
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(DARK_STEEL)
                    .inner_margin(egui::Margin::same(margin)),
            )
            .show(ctx, |ui| {
                render_page_body(ui, &self.params, setter, &mut self.state, scale);
                // The cursor, not `min_rect`: the header's columns reserve
                // the whole available height without using it.
                bottom = ui.cursor().top();
            });
        self.content_height = (bottom + f32::from(margin)).ceil();
    }

    /// The editor's whole height in points at the last frame's width: the
    /// canvas height that shows everything without scrolling inside it.
    pub fn content_height(&self) -> f32 {
        self.content_height
    }

    /// Whether the pointer is over a popup or menu (a layer above the
    /// panels), which scrolls with the mouse wheel; elsewhere the wheel
    /// scrolls the page.
    pub fn wants_wheel(ctx: &egui::Context) -> bool {
        ctx.input(|input| input.pointer.hover_pos())
            .and_then(|pos| ctx.layer_id_at(pos))
            .is_some_and(|layer| layer.order != egui::Order::Background)
    }

    /// Stop the keyboard's held notes (the page lost focus or was hidden).
    pub fn release_keys(&mut self) {
        self.state.keyboard.release_all();
    }

    /// Re-read the user presets (the page changed its store).
    pub fn refresh_user_presets(&mut self) {
        self.state.refresh_user_presets_keeping_selection();
    }

    /// Show `message` on the preset bank's message line.
    pub fn set_message(&mut self, message: impl Into<String>, is_error: bool) {
        self.state.save_message = Some((message.into(), is_error));
    }
}

#[cfg(feature = "gui")]
pub fn create_editor(
    params: Arc<CorrosionParams>,
    editor_state: Arc<EguiState>,
    diode_meter: Arc<crate::dsp::DiodeMeter>,
    output_meter: Arc<crate::dsp::OutputMeter>,
    editor_notes: Arc<crate::gui_notes::EditorNotes>,
) -> Option<Box<dyn Editor>> {
    let initial_scale = params.ui_scale.value();
    let initial_size = scaled_editor_size(ui_scale_factor(initial_scale));
    persist_editor_size(&editor_state, initial_size);
    let resize_state = editor_state.clone();
    create_egui_editor(
        editor_state,
        EditorUiState {
            loaded_preset: params.loaded_preset.clone(),
            diode_meter,
            output_meter: OutputMeterView::new(output_meter),
            keyboard: KeyboardStrip::new(editor_notes),
            ..EditorUiState::new(initial_scale, initial_size)
        },
        // The state outlives the window; the audio thread released the
        // editor's notes when it closed, so start the strip clean.
        |egui_ctx, state| {
            super::fonts::install(egui_ctx);
            state.keyboard.reopened();
            state.output_meter.reopened();
        },
        move |egui_ctx, setter, state| {
            let ui_scale = params.ui_scale.value();
            let requested_scale = ui_scale_factor(ui_scale);

            if let Some((width, height)) =
                request_window_size(state, ui_scale, &resize_state, setter.raw_context)
            {
                egui_ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(
                    width as f32,
                    height as f32,
                )));
            }

            // Lay out for the window the editor actually has, never wider
            // than it: a host that refuses the resize, or a DPI mismatch,
            // shrinks the layout instead of pushing columns off-screen.
            let scale = layout_scale(requested_scale, egui_ctx.screen_rect().width());
            apply_editor_style(egui_ctx, scale);

            ResizableWindow::new("corrosion-editor-window")
                .min_size(egui::vec2(
                    (BASE_EDITOR_WIDTH as f32 * 0.5).round(),
                    (BASE_EDITOR_HEIGHT as f32 * 0.5).round(),
                ))
                .show(egui_ctx, &resize_state, |ui| {
                    render_window_body(ui, &params, setter, state, scale);
                });
        },
    )
}

/// The window's contents: the panels in a scroll view, and the keyboard
/// strip pinned under it so it stays in view (`add-editor-keyboard`).
fn render_window_body(
    ui: &mut egui::Ui,
    params: &CorrosionParams,
    setter: &ParamSetter,
    state: &mut EditorUiState,
    scale: f32,
) {
    let content_width = ui.available_width();
    let kit_mode = PlayMode::from_int(params.play_mode.value()) == PlayMode::Kit;
    // In Kit mode the kit bar sits above the strip; it takes its height
    // from the panels' scroll view, so the window keeps its size.
    let kit_bar_height = if kit_mode {
        KIT_BAR_BASE_HEIGHT * scale + ui.spacing().item_spacing.y
    } else {
        0.0
    };
    let strip_height = (KEYBOARD_STRIP_BASE_HEIGHT + KEYBOARD_STRIP_BASE_GAP) * scale
        + ui.spacing().item_spacing.y
        + kit_bar_height;
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .max_height((ui.available_height() - strip_height).max(0.0))
        .show(ui, |ui| {
            ui.set_width(content_width);
            ui.set_max_width(content_width);
            render_ui(ui, params, setter, state, scale);
        });
    if kit_mode {
        render_kit_bar(ui, params, setter, &mut state.keyboard, scale);
    }
    render_keyboard_strip(ui, &mut state.keyboard, params, setter, scale);
}

/// The web page's contents (`add-web-app`): the panels, then the kit bar
/// and the keyboard strip under them, at their full height. The page
/// scrolls instead of a scroll view inside the canvas.
#[cfg(any(feature = "web-gui", test))]
fn render_page_body(
    ui: &mut egui::Ui,
    params: &CorrosionParams,
    setter: &ParamSetter,
    state: &mut EditorUiState,
    scale: f32,
) {
    let content_width = ui.available_width();
    ui.set_width(content_width);
    ui.set_max_width(content_width);
    render_ui(ui, params, setter, state, scale);
    if PlayMode::from_int(params.play_mode.value()) == PlayMode::Kit {
        render_kit_bar(ui, params, setter, &mut state.keyboard, scale);
    }
    render_keyboard_strip(ui, &mut state.keyboard, params, setter, scale);
}

/// The editor's visual style at layout scale `scale`: colours, fonts and
/// spacing. Shared by the editor and its headless layout tests.
fn apply_editor_style(ctx: &egui::Context, scale: f32) {
    // Industrial visual style
    let mut style = egui::Style::default();
    // egui's own widget sizes (combo boxes, buttons, icons, scroll bars) are
    // fixed in points; scale them with the layout so the editor keeps its
    // proportions at every UI scale instead of growing taller than its window
    // at small scales.
    let defaults = egui::style::Spacing::default();
    style.spacing.interact_size = defaults.interact_size * scale;
    style.spacing.button_padding = defaults.button_padding * scale;
    style.spacing.icon_width = defaults.icon_width * scale;
    style.spacing.icon_width_inner = defaults.icon_width_inner * scale;
    style.spacing.icon_spacing = defaults.icon_spacing * scale;
    style.spacing.combo_width = defaults.combo_width * scale;
    style.spacing.slider_width = defaults.slider_width * scale;
    style.spacing.indent = defaults.indent * scale;
    style.spacing.menu_margin =
        egui::Margin::same((defaults.menu_margin.left as f32 * scale).round() as i8);
    style.spacing.scroll.bar_width = defaults.scroll.bar_width * scale;
    // egui sizes a popup on its first frame within this, then keeps that
    // size; the default (600 × 400 points) cut the UI Scale menu's 21
    // items at 110 % and above. egui still keeps areas inside the window.
    style.spacing.default_area_size = egui::vec2(editor_width(scale), 4.0 * editor_height(scale));
    style.spacing.item_spacing = egui::vec2(
        height_pct(scale, 0.0052083335),
        width_pct(scale, 0.0027777778),
    );
    style.spacing.window_margin = egui::Margin::same((width_pct(scale, 0.0074074073)) as i8);
    style.visuals = egui::Visuals::dark();
    style.visuals.extreme_bg_color = CHARCOAL;
    style.visuals.window_fill = DARK_STEEL;
    style.visuals.panel_fill = DARK_STEEL;
    style.visuals.faint_bg_color = RECESSED_BG;
    style.visuals.widgets.inactive.bg_fill = CHARCOAL;
    style.visuals.widgets.inactive.fg_stroke = egui::Stroke::new(1.0, OFF_WHITE);
    style.visuals.widgets.inactive.bg_stroke = egui::Stroke::new(1.0, CONCRETE);
    style.visuals.widgets.hovered.bg_fill = egui::Color32::from_rgb(0x22, 0x22, 0x22);
    style.visuals.widgets.hovered.fg_stroke = egui::Stroke::new(1.0, OFF_WHITE);
    style.visuals.widgets.active.bg_fill = egui::Color32::from_rgb(0x33, 0x33, 0x33);
    style.visuals.widgets.active.fg_stroke = egui::Stroke::new(1.0, SAFETY_YELLOW);
    style.visuals.selection.bg_fill = SAFETY_YELLOW.linear_multiply(0.3);
    style.visuals.selection.stroke = egui::Stroke::new(1.0, SAFETY_YELLOW);
    style.text_styles.insert(
        egui::TextStyle::Heading,
        egui::FontId::proportional(font_size(scale, 0.016666668)),
    );
    style.text_styles.insert(
        egui::TextStyle::Body,
        egui::FontId::proportional(font_size(scale, 0.010185185)),
    );
    style.text_styles.insert(
        egui::TextStyle::Button,
        egui::FontId::proportional(font_size(scale, 0.010185185)),
    );
    style.text_styles.insert(
        egui::TextStyle::Small,
        egui::FontId::proportional(font_size(scale, 0.008333334)),
    );
    ctx.set_style(style);
}

// ---------------------------------------------------------------------------
// Utility functions (unchanged)
// ---------------------------------------------------------------------------

fn ui_scale_factor(value: i32) -> f32 {
    crate::params::UI_SCALE_CHOICES
        .iter()
        .find(|(index, _, _)| *index == value)
        .map_or(1.0, |(_, _, factor)| *factor)
}

#[cfg(feature = "gui")]
/// Ask the host to resize the editor when the UI Scale setting changes.
///
/// The host reads the new size from the editor state (`Editor::size`), then
/// resizes its window. Returns the size to give the embedded window once the
/// host has agreed, and `None` when nothing changed or the host refused.
/// Without `request_resize` the host window kept its size and only the
/// contents shrank or grew.
fn request_window_size(
    state: &mut EditorUiState,
    ui_scale: i32,
    editor_state: &Arc<EguiState>,
    context: &dyn nih_plug::prelude::GuiContext,
) -> Option<(u32, u32)> {
    let desired_size = scaled_editor_size(ui_scale_factor(ui_scale));
    if state.last_ui_scale == ui_scale && state.last_requested_size == desired_size {
        return None;
    }
    state.last_ui_scale = ui_scale;
    state.last_requested_size = desired_size;
    persist_editor_size(editor_state, desired_size);
    context.request_resize().then_some(desired_size)
}

/// The layout scale for a window `window_width` points wide when the UI
/// Scale setting asks for `requested`: the requested scale, reduced so the
/// layout is never wider than the window.
fn layout_scale(requested: f32, window_width: f32) -> f32 {
    let fits = window_width / BASE_EDITOR_WIDTH as f32;
    if window_width.is_finite() && window_width > 0.0 && fits < requested {
        fits.max(0.25)
    } else {
        requested
    }
}

/// The web page's layout scale for a canvas `width` points wide: the
/// editor fills the width (`add-web-app`).
#[cfg(any(feature = "web-gui", test))]
fn page_scale(width: f32) -> f32 {
    if width.is_finite() && width > 0.0 {
        (width / BASE_EDITOR_WIDTH as f32).max(0.25)
    } else {
        1.0
    }
}

fn scaled_editor_size(scale: f32) -> (u32, u32) {
    (
        (BASE_EDITOR_WIDTH as f32 * scale).round() as u32,
        (BASE_EDITOR_HEIGHT as f32 * scale).round() as u32,
    )
}

fn editor_width(scale: f32) -> f32 {
    BASE_EDITOR_WIDTH as f32 * scale
}

/// The panels' layout height (`height_pct` is relative to it); the window
/// is taller by the keyboard strip.
fn editor_height(scale: f32) -> f32 {
    BASE_LAYOUT_HEIGHT as f32 * scale
}

/// Points added to every editor font at the 100 % layout scale (scaled
/// with it): the fonts were a little small to read (maintainer, 2026-11-13).
const FONT_SIZE_BOOST: f32 = 1.0;

/// A font size: `pct` of the editor width, plus [`FONT_SIZE_BOOST`], times
/// [`super::fonts::UI_EM_SCALE`] so Inter keeps the cap height and row
/// height the layout was tuned for.
fn font_size(scale: f32, pct: f32) -> f32 {
    (width_pct(scale, pct) + FONT_SIZE_BOOST * scale) * super::fonts::UI_EM_SCALE
}

fn width_pct(scale: f32, pct: f32) -> f32 {
    editor_width(scale) * pct
}

fn height_pct(scale: f32, pct: f32) -> f32 {
    editor_height(scale) * pct
}

#[cfg(feature = "gui")]
fn persist_editor_size(editor_state: &Arc<EguiState>, size: (u32, u32)) {
    let serialized = serde_json::json!({ "size": size });
    if let Ok(state) = serde_json::from_value::<EguiState>(serialized) {
        editor_state.set(state);
    }
}

// ---------------------------------------------------------------------------
// Custom industrial widgets
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// Inline help (`add-parameter-tooltips`)
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// Main render
// ---------------------------------------------------------------------------

fn render_ui(
    ui: &mut egui::Ui,
    params: &CorrosionParams,
    setter: &ParamSetter,
    state: &mut EditorUiState,
    scale: f32,
) {
    // Paint shell background
    let shell_rect = ui.available_rect_before_wrap();
    let painter = ui.painter();
    painter.rect_filled(shell_rect, 0.0, DARK_STEEL);

    // Screws in corners
    let screw_r = width_pct(scale, 0.005555556);
    let margin = width_pct(scale, 0.011111112);
    paint_screw(
        &painter,
        egui::pos2(shell_rect.min.x + margin, shell_rect.min.y + margin),
        screw_r,
    );
    paint_screw(
        &painter,
        egui::pos2(shell_rect.max.x - margin, shell_rect.min.y + margin),
        screw_r,
    );
    paint_screw(
        &painter,
        egui::pos2(shell_rect.min.x + margin, shell_rect.max.y - margin),
        screw_r,
    );
    paint_screw(
        &painter,
        egui::pos2(shell_rect.max.x - margin, shell_rect.max.y - margin),
        screw_r,
    );

    // Header
    render_header(ui, params, setter, state, scale);

    ui.add_space(height_pct(scale, 0.0052083335));

    // Macros sit between the header and the columns: below the columns
    // they left an odd gap under the shorter ones.
    render_macro_strip(ui, params, setter, scale);

    ui.add_space(height_pct(scale, 0.0052083335));

    // The limiter panel's dot shows the diode stage's reduction; keep
    // repainting while it's lit, so it falls back to rest on its own.
    let now = ui.ctx().input(|input| input.time);
    let dot_db = state.advance_diode_dot(now);
    if dot_db > DIODE_DOT_REST_DB {
        ui.ctx().request_repaint();
    }
    let dot_colour = diode_dot_colour(dot_db);

    let original_item_spacing_x = ui.spacing().item_spacing.x;
    ui.spacing_mut().item_spacing.x = 0.0;
    ui.columns(3, |columns| {
        render_exciter_column(&mut columns[0], params, setter, scale);
        render_resonator_column(&mut columns[1], params, setter, scale);
        render_processing_column(&mut columns[2], params, setter, scale, dot_colour);
    });
    ui.spacing_mut().item_spacing.x = original_item_spacing_x;

    // Footer
    render_footer(ui, scale);
}

// ---------------------------------------------------------------------------
// Exciter column
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// Resonator column
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// Processing column
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// Keyboard strip (`add-editor-keyboard`)
// ---------------------------------------------------------------------------

/// The strip's rect and its keys, as drawn.
#[cfg(test)]
type DrawnKeyboard = (egui::Rect, Vec<(u8, egui::Rect)>);

#[cfg(test)]
thread_local! {
    /// The strip's rect and keys as last drawn, for the layout tests.
    static DRAWN_KEYBOARD: std::cell::RefCell<Option<DrawnKeyboard>> =
        const { std::cell::RefCell::new(None) };
}

// ---------------------------------------------------------------------------
// Tests (unchanged)
// ---------------------------------------------------------------------------

/// A headless egui context with the editor's fonts, as the plugin and the
/// web app make theirs (egui's default fonts aren't built in).
#[cfg(test)]
fn editor_test_context() -> egui::Context {
    let ctx = egui::Context::default();
    super::fonts::install(&ctx);
    ctx
}

#[cfg(test)]
mod tests;
