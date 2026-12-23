use super::controls::*;
use super::palette;
use include_dir::{include_dir, Dir};
#[cfg(feature = "gui")]
use nih_plug::params::persist::PersistentField;
use nih_plug::prelude::*;
#[cfg(feature = "gui")]
use nih_plug_egui::{create_egui_editor, egui, resizable_window::ResizableWindow, EguiState};
use std::sync::Arc;

/// Factory presets embedded at compile time so the shipped `.vst3`/`.clap` is
/// self-contained. The previous `fs::read_dir(env!("CARGO_MANIFEST_DIR")/...)`
/// lookup only ever resolved on the build host — once the bundle was copied to
/// a user's plugin folder, the preset bank silently disappeared.
static FACTORY_PRESETS_DIR: Dir<'_> = include_dir!("$CARGO_MANIFEST_DIR/presets/factory");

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

struct EditorUiState {
    // Read by the plugin window's resize request only (not the web editor).
    #[cfg_attr(not(feature = "gui"), allow(dead_code))]
    last_ui_scale: i32,
    #[cfg_attr(not(feature = "gui"), allow(dead_code))]
    last_requested_size: (u32, u32),
    factory_presets: Vec<PresetEntry>,
    /// Index into the factory presets followed by the user presets.
    selected_preset: usize,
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
    /// The keyboard strip at the bottom (`add-editor-keyboard`).
    keyboard: KeyboardStrip,
}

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
            selected_preset: 0,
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

    /// Re-read the user preset folder, keeping the selected preset (by
    /// folder and name) selected.
    fn refresh_user_presets_keeping_selection(&mut self) {
        let index = self.selected_preset;
        let selected = (index < self.preset_count()).then(|| {
            let entry = self.entry(index);
            (entry.folder.clone(), entry.name.clone())
        });
        self.refresh_user_presets();
        if let Some((folder, name)) = selected {
            if let Some(found) = (0..self.preset_count())
                .find(|&i| self.entry(i).folder == folder && self.entry(i).name == name)
            {
                self.selected_preset = found;
            }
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
                    self.selected_preset = self.factory_presets.len() + user;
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
            self.selected_preset = self.factory_presets.len() + user;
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
    /// selected preset's.
    #[cfg(feature = "gui")]
    fn export_file_name(&self) -> String {
        let typed = self.save_name.trim();
        let name = if typed.is_empty() && self.preset_count() > 0 {
            self.preset_name(self.selected_preset.min(self.preset_count() - 1))
        } else {
            typed
        };
        crate::presets::sanitize_file_name(name)
    }
}

/// The message line when Import has no file dialog to show.
#[cfg(feature = "gui")]
const NO_DIALOG_IMPORT: &str =
    "No file dialog on this system: copy preset files into Open folder instead";
/// The message line when Export has no file dialog to show.
#[cfg(feature = "gui")]
const NO_DIALOG_EXPORT: &str =
    "No file dialog on this system: Save the preset, then find it with Open folder";

/// What the message line says after an import.
#[cfg(feature = "gui")]
fn import_message(report: &crate::presets::ImportReport) -> (String, bool) {
    let skipped = match report.skipped {
        0 => String::new(),
        1 => ", 1 file skipped (not a preset)".to_string(),
        n => format!(", {n} files skipped (not presets)"),
    };
    match (report.imported.len(), &report.last) {
        (0, _) => (
            match report.skipped {
                1 => "That file isn't a preset".to_string(),
                _ => "None of those files is a preset".to_string(),
            },
            true,
        ),
        (1, Some(preset)) => (format!("Imported \"{}\"{skipped}", preset.name), false),
        (n, _) => (format!("Imported {n} presets{skipped}"), false),
    }
}

/// A preset name from the file the Export dialog chose: its stem.
#[cfg(feature = "gui")]
fn export_name(path: &std::path::Path) -> String {
    let stem = path
        .file_name()
        .map(|f| f.to_string_lossy().into_owned())
        .unwrap_or_default();
    let stem = stem
        .strip_suffix(&format!(".{}", crate::presets::PRESET_EXTENSION))
        .unwrap_or(&stem)
        .trim()
        .to_string();
    if stem.is_empty() {
        "Untitled".to_string()
    } else {
        stem
    }
}

/// The top-level menu name of the user presets.
const USER_MENU: &str = "User";

/// Whether Open folder is enabled, and its tooltip.
#[cfg(not(target_arch = "wasm32"))]
fn open_folder_button(dir: Option<&std::path::Path>) -> (bool, String) {
    match dir {
        Some(dir) => (true, format!("Show {} in the file manager", dir.display())),
        None => (
            false,
            "No user preset folder: this system doesn't set the variables it lives under \
             (APPDATA on Windows, HOME elsewhere)"
                .to_string(),
        ),
    }
}

/// A user folder (`"Basses/Old"`) as the browser shows it:
/// `["User", "Basses", "Old"]`.
fn user_display_folder(folder: &str) -> Vec<String> {
    std::iter::once(USER_MENU.to_string())
        .chain(
            folder
                .split('/')
                .filter(|p| !p.is_empty())
                .map(str::to_string),
        )
        .collect()
}

/// A user folder as the Save selector shows it: `User / Basses`.
fn user_folder_label(folder: &str) -> String {
    user_display_folder(folder).join(" / ")
}

/// A preset index with its display folder.
type FolderedPreset = (Vec<String>, usize);

/// One node of the preset menu: a submenu, or a preset by index.
#[derive(Clone, Debug, PartialEq)]
enum MenuNode {
    Folder(String, Vec<MenuNode>),
    Preset(usize),
}

/// The menu for presets given as (display folder, index), in order: each
/// folder becomes a submenu at its first appearance, and presets at a level
/// follow its submenus. An index of `usize::MAX` makes a folder without
/// adding a preset.
fn menu_tree(presets: &[FolderedPreset]) -> Vec<MenuNode> {
    let mut folders: Vec<(String, Vec<FolderedPreset>)> = Vec::new();
    let mut leaves = Vec::new();
    for (folder, index) in presets {
        match folder.split_first() {
            None => {
                if *index != usize::MAX {
                    leaves.push(MenuNode::Preset(*index));
                }
            }
            Some((head, rest)) => {
                let child = (rest.to_vec(), *index);
                match folders.iter_mut().find(|(name, _)| name == head) {
                    Some((_, children)) => children.push(child),
                    None => folders.push((head.clone(), vec![child])),
                }
            }
        }
    }
    folders
        .into_iter()
        .map(|(name, children)| MenuNode::Folder(name, menu_tree(&children)))
        .chain(leaves)
        .collect()
}

/// One preset of the browser: its name, its display folder (`["Bass"]`,
/// `["Experimental", "Bow"]`, `["User", "Basses"]`), and where it comes from.
#[derive(Clone)]
struct PresetEntry {
    name: String,
    folder: Vec<String>,
    source: PresetSource,
}

#[derive(Clone)]
enum PresetSource {
    /// An embedded factory file's JSON.
    Factory(&'static str),
    User(Box<Preset>),
}

#[derive(Clone, Copy)]
struct KnobDragState {
    start_value: f32,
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
    /// An editor for `params`, reading the engine's diode meter and sending
    /// its keyboard's notes through `editor_notes` (both bridged by
    /// `crate::web::EditorBridge`). `seed` seeds the randomizer.
    pub fn new(
        params: Arc<CorrosionParams>,
        diode_meter: Arc<crate::dsp::DiodeMeter>,
        editor_notes: Arc<crate::gui_notes::EditorNotes>,
        seed: u32,
    ) -> Self {
        let scale = params.ui_scale.value();
        let mut state = EditorUiState {
            diode_meter,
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
    editor_notes: Arc<crate::gui_notes::EditorNotes>,
) -> Option<Box<dyn Editor>> {
    let initial_scale = params.ui_scale.value();
    let initial_size = scaled_editor_size(ui_scale_factor(initial_scale));
    persist_editor_size(&editor_state, initial_size);
    let resize_state = editor_state.clone();
    create_egui_editor(
        editor_state,
        EditorUiState {
            diode_meter,
            keyboard: KeyboardStrip::new(editor_notes),
            ..EditorUiState::new(initial_scale, initial_size)
        },
        // The state outlives the window; the audio thread released the
        // editor's notes when it closed, so start the strip clean.
        |egui_ctx, state| {
            super::fonts::install(egui_ctx);
            state.keyboard.reopened();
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

/// Paint a decorative screw head at the given position.
fn paint_screw(painter: &egui::Painter, center: egui::Pos2, radius: f32) {
    painter.circle_filled(center, radius, egui::Color32::from_rgb(0x33, 0x33, 0x33));
    painter.circle_stroke(
        center,
        radius,
        egui::Stroke::new(1.0, egui::Color32::from_rgb(0x11, 0x11, 0x11)),
    );
    // Cross slot
    let slot_len = radius * 0.6;
    let slot_w = 1.0;
    painter.line_segment(
        [
            center - egui::vec2(slot_len, 0.0),
            center + egui::vec2(slot_len, 0.0),
        ],
        egui::Stroke::new(slot_w, egui::Color32::from_rgb(0x11, 0x11, 0x11)),
    );
    painter.line_segment(
        [
            center - egui::vec2(0.0, slot_len),
            center + egui::vec2(0.0, slot_len),
        ],
        egui::Stroke::new(slot_w, egui::Color32::from_rgb(0x11, 0x11, 0x11)),
    );
    // Highlight
    painter.circle_filled(
        center + egui::vec2(-radius * 0.2, -radius * 0.2),
        radius * 0.3,
        egui::Color32::from_white_alpha(30),
    );
}

/// Industrial knob widget. Returns response.
fn industrial_knob(
    ui: &mut egui::Ui,
    label: &str,
    param: &FloatParam,
    min: f32,
    max: f32,
    setter: &ParamSetter,
    accent: egui::Color32,
    scale: f32,
    large: bool,
) -> egui::Response {
    industrial_knob_text(
        ui, label, param, min, max, setter, accent, scale, large, false,
    )
}

/// `industrial_knob`, showing the parameter's own display string (such as
/// Pressure's "+6.0 dB" or Speed's "×1.41") when `param_text` is set
/// (`h06-wire-global-exciter-controls`).
#[allow(clippy::too_many_arguments)]
fn industrial_knob_text(
    ui: &mut egui::Ui,
    label: &str,
    param: &FloatParam,
    min: f32,
    max: f32,
    setter: &ParamSetter,
    accent: egui::Color32,
    scale: f32,
    large: bool,
    param_text: bool,
) -> egui::Response {
    note_drawn(param.as_ptr());
    let radius = if large {
        width_pct(scale, 0.023148149)
    } else {
        width_pct(scale, 0.018518519)
    };
    let knob_height = radius * 2.0;
    let label_height = height_pct(scale, 0.018229166);
    let value_height = height_pct(scale, 0.018229166);
    let desired_size = egui::vec2(
        radius * 2.0 + width_pct(scale, 0.0074074073),
        knob_height + label_height + value_height,
    );
    let (rect, response) = ui.allocate_exact_size(desired_size, egui::Sense::click_and_drag());
    let drag_start_id = response.id;

    let mut display_value = param.value();

    // Drag interaction
    if response.drag_started() {
        let drag_state = KnobDragState {
            start_value: display_value,
            start_pointer_y: response
                .interact_pointer_pos()
                .map(|pointer| pointer.y)
                .unwrap_or(rect.center().y),
        };
        ui.ctx()
            .data_mut(|data| data.insert_temp(drag_start_id, drag_state));
        setter.begin_set_parameter(param);
    }
    if response.dragged() {
        let drag_state = ui
            .ctx()
            .data(|data| data.get_temp::<KnobDragState>(drag_start_id));

        if let (Some(drag_state), Some(pointer)) = (drag_state, response.interact_pointer_pos()) {
            let new_value = knob_drag_value(
                drag_state.start_value,
                pointer.y - drag_state.start_pointer_y,
                min,
                max,
                scale,
            );
            display_value = new_value;
            if (new_value - param.value()).abs() > f32::EPSILON {
                setter.set_parameter(param, new_value);
            }
        }
    }
    if response.drag_stopped() {
        ui.ctx()
            .data_mut(|data| data.remove::<KnobDragState>(drag_start_id));
        setter.end_set_parameter(param);
    }

    let normalized = if (max - min).abs() > f32::EPSILON {
        ((display_value - min) / (max - min)).clamp(0.0, 1.0)
    } else {
        0.5
    };

    // Paint knob
    let center = egui::pos2(rect.center().x, rect.min.y + radius);
    let painter = ui.painter();

    // Outer ring shadow
    painter.circle_filled(
        center,
        radius + width_pct(scale, 0.0018518518),
        egui::Color32::from_black_alpha(100),
    );
    // Knob body - conic gradient approximation
    painter.circle_filled(center, radius, egui::Color32::from_rgb(0x33, 0x33, 0x33));
    // Highlight crescent (top-left)
    let highlight_center = center + egui::vec2(-radius * 0.15, -radius * 0.15);
    painter.circle_filled(
        highlight_center,
        radius * 0.85,
        egui::Color32::from_rgb(0x44, 0x44, 0x44),
    );
    painter.circle_filled(
        center,
        radius - width_pct(scale, 0.0009259259),
        egui::Color32::from_rgb(0x33, 0x33, 0x33),
    );
    // Border
    painter.circle_stroke(
        center,
        radius,
        egui::Stroke::new(
            width_pct(scale, 0.0018518518),
            egui::Color32::from_rgb(0x22, 0x22, 0x22),
        ),
    );

    // Marker line: -135° to +135° range
    let angle_deg = -135.0 + normalized * 270.0;
    let angle_rad = angle_deg.to_radians();
    let marker_inner = radius * 0.4;
    let marker_outer = radius * 0.85;
    let dx = angle_rad.sin();
    let dy = -angle_rad.cos();
    let start = center + egui::vec2(marker_inner * dx, marker_inner * dy);
    let end = center + egui::vec2(marker_outer * dx, marker_outer * dy);
    painter.line_segment(
        [start, end],
        egui::Stroke::new(width_pct(scale, 0.0027777778), accent),
    );

    // Label below knob
    let label_y = center.y + radius + height_pct(scale, 0.0078125);
    paint_label_with_badge(
        ui,
        param.as_ptr(),
        rect,
        egui::pos2(center.x, label_y),
        egui::Align2::CENTER_TOP,
        label.to_uppercase(),
        egui::FontId::proportional(font_size(scale, 0.008333334)),
        OFF_WHITE,
        help_for(label),
    );
    let painter = ui.painter();

    // Value below label
    let value_text = if param_text {
        param.normalized_value_to_string(param.preview_normalized(display_value), false)
    } else {
        format_value(display_value, min, max)
    };
    painter.text(
        egui::pos2(center.x, label_y + label_height),
        egui::Align2::CENTER_TOP,
        value_text,
        egui::FontId::proportional(font_size(scale, 0.008333334)),
        accent,
    );

    response
}

fn knob_drag_value(
    drag_start_value: f32,
    drag_delta_y: f32,
    min: f32,
    max: f32,
    scale: f32,
) -> f32 {
    let speed = (max - min) / (width_pct(scale.max(f32::EPSILON), 0.1388889));
    (drag_start_value - drag_delta_y * speed).clamp(min, max)
}

/// Industrial horizontal fader widget.
fn industrial_fader(
    ui: &mut egui::Ui,
    label: &str,
    param: &FloatParam,
    min: f32,
    max: f32,
    setter: &ParamSetter,
    accent: egui::Color32,
    scale: f32,
) -> egui::Response {
    industrial_fader_text(
        ui,
        label,
        param,
        min,
        max,
        setter,
        accent,
        scale,
        FaderText::Plain,
    )
}

/// What a fader shows, and how its travel maps to the parameter.
#[derive(Clone, Copy, PartialEq, Eq)]
enum FaderText {
    /// The plain number; travel is linear from `min` to `max`.
    Plain,
    /// The parameter's own display string (for values with names, such as
    /// Sync's "Off" or "1/8"); travel is linear from `min` to `max`.
    Param,
    /// The parameter's own display string, and travel follows the
    /// parameter's own range, skew included (Wander Rate;
    /// `h09-route-envelope-to-strike-position`). `min` and `max` are ignored.
    ParamRange,
}

/// The text a fader shows for `param`: its own display string (for
/// parameters whose values have names, such as Sync's "Off" or "1/8"), or the
/// plain number.
fn fader_value_text(param: &FloatParam, min: f32, max: f32, text: FaderText) -> String {
    if text != FaderText::Plain {
        param.normalized_value_to_string(param.unmodulated_normalized_value(), false)
    } else {
        format_value(param.value(), min, max)
    }
}

/// `industrial_fader`, showing the parameter's own display string unless
/// `text` is `Plain` (`h05-expose-missing-gui-controls`).
#[allow(clippy::too_many_arguments)]
fn industrial_fader_text(
    ui: &mut egui::Ui,
    label: &str,
    param: &FloatParam,
    min: f32,
    max: f32,
    setter: &ParamSetter,
    accent: egui::Color32,
    scale: f32,
    text: FaderText,
) -> egui::Response {
    note_drawn(param.as_ptr());
    let track_height = height_pct(scale, 0.0078125);
    let thumb_width = width_pct(scale, 0.014814815);
    let thumb_height = height_pct(scale, 0.026041667);
    let value_width = width_pct(scale, 0.040740743);
    // Room for the label and its help badge right of the track; widened
    // from 0.0741 with the larger fonts, which put long labels (ENV AMOUNT,
    // VEL TO LEVEL) against a thumb at the track's end (maintainer,
    // 2026-11-13).
    let label_width = width_pct(scale, 0.085185185);
    let track_inset = width_pct(scale, 0.0074074073);
    let row_height = thumb_height.max(track_height + height_pct(scale, 0.0052083335));

    let desired_size = egui::vec2(
        ui.available_width(),
        row_height + height_pct(scale, 0.0052083335),
    );
    let (rect, response) = ui.allocate_exact_size(desired_size, egui::Sense::click_and_drag());

    let value = param.value();
    let own_range = text == FaderText::ParamRange;
    let normalized = if own_range {
        param.unmodulated_normalized_value()
    } else if (max - min).abs() > f32::EPSILON {
        ((value - min) / (max - min)).clamp(0.0, 1.0)
    } else {
        0.5
    };
    let value_at = |n: f32| {
        if own_range {
            param.preview_plain(n)
        } else {
            min + n * (max - min)
        }
    };

    // Drag interaction
    if response.drag_started() {
        setter.begin_set_parameter(param);
    }
    if response.dragged() {
        if let Some(pointer) = response.interact_pointer_pos() {
            let track_left = rect.min.x + value_width + track_inset;
            let track_right = rect.right() - label_width - track_inset;
            let track_width = track_right - track_left;
            if track_width > 0.0 {
                let new_normalized = ((pointer.x - track_left) / track_width).clamp(0.0, 1.0);
                let new_value = value_at(new_normalized);
                if (new_value - value).abs() > f32::EPSILON {
                    setter.set_parameter(param, new_value);
                }
            }
        }
    }
    if response.drag_stopped() {
        setter.end_set_parameter(param);
    }
    if response.clicked() {
        setter.begin_set_parameter(param);
        if let Some(pointer) = response.interact_pointer_pos() {
            let track_left = rect.min.x + value_width + track_inset;
            let track_right = rect.right() - label_width - track_inset;
            let track_width = track_right - track_left;
            if track_width > 0.0 {
                let new_normalized = ((pointer.x - track_left) / track_width).clamp(0.0, 1.0);
                let new_value = value_at(new_normalized);
                if (new_value - value).abs() > f32::EPSILON {
                    setter.set_parameter(param, new_value);
                }
            }
        }
        setter.end_set_parameter(param);
    }

    let painter = ui.painter();
    let cy = rect.center().y;

    // Value display (left)
    let value_text = fader_value_text(param, min, max, text);
    painter.text(
        egui::pos2(rect.min.x + value_width * 0.5, cy),
        egui::Align2::CENTER_CENTER,
        value_text,
        egui::FontId::proportional(font_size(scale, 0.009259259)),
        accent,
    );

    // Track
    let track_left = rect.min.x + value_width + track_inset;
    let track_right = rect.right() - label_width - track_inset;
    let track_rect = egui::Rect::from_center_size(
        egui::pos2((track_left + track_right) * 0.5, cy),
        egui::vec2(track_right - track_left, track_height),
    );
    painter.rect_filled(track_rect, width_pct(scale, 0.0027777778), FADER_TRACK_BG);
    painter.rect_stroke(
        track_rect,
        width_pct(scale, 0.0027777778),
        egui::Stroke::new(1.0, CONCRETE),
        egui::StrokeKind::Outside,
    );

    // Thumb
    let thumb_x = track_left + normalized * (track_right - track_left);
    let thumb_rect = egui::Rect::from_center_size(
        egui::pos2(thumb_x, cy),
        egui::vec2(thumb_width, thumb_height),
    );
    painter.rect_filled(thumb_rect, width_pct(scale, 0.0018518518), THUMB_BG);
    painter.rect_stroke(
        thumb_rect,
        width_pct(scale, 0.0018518518),
        egui::Stroke::new(width_pct(scale, 0.0018518518), THUMB_BORDER),
        egui::StrokeKind::Outside,
    );
    // Thumb crosshair
    painter.line_segment(
        [
            thumb_rect.center() - egui::vec2(thumb_width * 0.3, 0.0),
            thumb_rect.center() + egui::vec2(thumb_width * 0.3, 0.0),
        ],
        egui::Stroke::new(width_pct(scale, 0.0013888889), OFF_WHITE),
    );

    // Label (right)
    paint_label_with_badge(
        ui,
        param.as_ptr(),
        rect,
        egui::pos2(rect.right() - label_width * 0.5, cy),
        egui::Align2::CENTER_CENTER,
        label.to_uppercase(),
        egui::FontId::proportional(font_size(scale, 0.008333334)),
        MUTED_GREY,
        help_for(label),
    );

    response
}

/// Industrial vertical fader for envelope parameters.
/// Where a vertical fader's track starts, below its label, as a share of
/// the layout height (was 0.0208; lowered to clear the label, maintainer
/// 2026-11-13).
const VFADER_TRACK_TOP: f32 = 0.028645834;

/// The same for the header's faders (was 0.0182).
const GLOBAL_VFADER_TRACK_TOP: f32 = 0.026041668;

fn industrial_vfader(
    ui: &mut egui::Ui,
    label: &str,
    param: &FloatParam,
    min: f32,
    max: f32,
    setter: &ParamSetter,
    accent: egui::Color32,
    scale: f32,
) -> egui::Response {
    note_drawn(param.as_ptr());
    let track_width = width_pct(scale, 0.024074074);
    let track_height = height_pct(scale, 0.15625);
    let thumb_width = width_pct(scale, 0.027777778);
    let thumb_height = height_pct(scale, 0.020833334);
    let desired_size = egui::vec2(
        track_width + width_pct(scale, 0.031481482),
        track_height + height_pct(scale, VFADER_TRACK_TOP + 0.036458334),
    );

    let (rect, response) = ui.allocate_exact_size(desired_size, egui::Sense::click_and_drag());

    let value = param.value();
    let normalized = if (max - min).abs() > f32::EPSILON {
        ((value - min) / (max - min)).clamp(0.0, 1.0)
    } else {
        0.5
    };

    // Drag interaction
    if response.drag_started() {
        setter.begin_set_parameter(param);
    }
    if response.dragged() {
        if let Some(pointer) = response.interact_pointer_pos() {
            let track_top = rect.min.y + height_pct(scale, VFADER_TRACK_TOP);
            if track_height > 0.0 {
                let new_normalized = (1.0 - (pointer.y - track_top) / track_height).clamp(0.0, 1.0);
                let new_value = min + new_normalized * (max - min);
                if (new_value - value).abs() > f32::EPSILON {
                    setter.set_parameter(param, new_value);
                }
            }
        }
    }
    if response.drag_stopped() {
        setter.end_set_parameter(param);
    }
    if response.clicked() {
        setter.begin_set_parameter(param);
        if let Some(pointer) = response.interact_pointer_pos() {
            let track_top = rect.min.y + height_pct(scale, VFADER_TRACK_TOP);
            if track_height > 0.0 {
                let new_normalized = (1.0 - (pointer.y - track_top) / track_height).clamp(0.0, 1.0);
                let new_value = min + new_normalized * (max - min);
                if (new_value - value).abs() > f32::EPSILON {
                    setter.set_parameter(param, new_value);
                }
            }
        }
        setter.end_set_parameter(param);
    }

    let painter = ui.painter();
    let cx = rect.center().x;

    // Label above
    paint_label_with_badge(
        ui,
        param.as_ptr(),
        rect,
        egui::pos2(cx, rect.min.y + height_pct(scale, 0.0078125)),
        egui::Align2::CENTER_TOP,
        label.to_uppercase(),
        egui::FontId::proportional(font_size(scale, 0.0074074073)),
        MUTED_GREY,
        help_for(label),
    );
    let painter = ui.painter();

    // Track
    let track_top = rect.min.y + height_pct(scale, VFADER_TRACK_TOP);
    let track_bottom = track_top + track_height;
    let track_rect = egui::Rect::from_min_max(
        egui::pos2(cx - track_width * 0.5, track_top),
        egui::pos2(cx + track_width * 0.5, track_bottom),
    );
    painter.rect_filled(track_rect, width_pct(scale, 0.0018518518), CHARCOAL);
    painter.rect_stroke(
        track_rect,
        width_pct(scale, 0.0018518518),
        egui::Stroke::new(width_pct(scale, 0.0018518518), CONCRETE),
        egui::StrokeKind::Outside,
    );

    // Fill from bottom
    let fill_height = track_height * normalized;
    let fill_rect = egui::Rect::from_min_max(
        egui::pos2(track_rect.min.x + 1.0, track_bottom - fill_height),
        egui::pos2(track_rect.max.x - 1.0, track_bottom - 1.0),
    );
    if fill_rect.height() > 0.0 {
        painter.rect_filled(fill_rect, 0.0, accent.linear_multiply(0.8));
        // Top border on fill
        painter.line_segment(
            [fill_rect.left_top(), fill_rect.right_top()],
            egui::Stroke::new(width_pct(scale, 0.0018518518), OFF_WHITE),
        );
    }

    // Thumb
    let thumb_y = track_bottom - fill_height;
    let thumb_rect = egui::Rect::from_center_size(
        egui::pos2(cx, thumb_y),
        egui::vec2(thumb_width, thumb_height),
    );
    painter.rect_filled(thumb_rect, width_pct(scale, 0.0018518518), THUMB_BG);
    painter.rect_stroke(
        thumb_rect,
        width_pct(scale, 0.0018518518),
        egui::Stroke::new(width_pct(scale, 0.0018518518), THUMB_BORDER),
        egui::StrokeKind::Outside,
    );
    // Crosshair
    painter.line_segment(
        [
            thumb_rect.center() - egui::vec2(thumb_width * 0.3, 0.0),
            thumb_rect.center() + egui::vec2(thumb_width * 0.3, 0.0),
        ],
        egui::Stroke::new(width_pct(scale, 0.0013888889), OFF_WHITE),
    );
    painter.line_segment(
        [
            thumb_rect.center() - egui::vec2(0.0, thumb_height * 0.3),
            thumb_rect.center() + egui::vec2(0.0, thumb_height * 0.3),
        ],
        egui::Stroke::new(width_pct(scale, 0.0009259259), OFF_WHITE),
    );

    // Value below
    let value_text = format_value(value, min, max);
    painter.text(
        egui::pos2(cx, track_bottom + height_pct(scale, 0.0078125)),
        egui::Align2::CENTER_TOP,
        value_text,
        egui::FontId::proportional(font_size(scale, 0.008333334)),
        accent,
    );

    response
}

/// Industrial combo box for integer parameters.
fn industrial_combo(
    ui: &mut egui::Ui,
    id: &'static str,
    label: &str,
    param: &IntParam,
    items: &[(i32, &'static str)],
    setter: &ParamSetter,
    _accent: egui::Color32,
    scale: f32,
) {
    note_drawn(param.as_ptr());
    let current = param.value();
    let selected = items
        .iter()
        .find(|(value, _)| *value == current)
        .map(|(_, name)| *name)
        .unwrap_or("Unknown");

    ui.vertical(|ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = width_pct(scale, 0.0027777778);
            let widget = ui
                .label(
                    egui::RichText::new(label.to_uppercase())
                        .size(font_size(scale, 0.008333334))
                        .color(MUTED_GREY),
                )
                .rect;
            // Trial: selector help (`add-parameter-tooltips`). Remove this
            // block and `selector_help` to drop it.
            let help = selector_help(label, selected);
            note_help(param.as_ptr(), help);
            let side = width_pct(scale, 0.008333334);
            let (badge, _) = ui.allocate_exact_size(egui::vec2(side, side), egui::Sense::hover());
            paint_info_badge(ui, param.as_ptr(), badge, widget, help);
        });
        // The scale is part of the id: egui keeps a popup's size from its
        // first opening, so after a UI Scale change the menu stayed at the
        // old size and hid its last items (UI Scale showed only 50–100 % at
        // 125 %). The height leaves room for every item.
        egui::ComboBox::from_id_salt((id, scale.to_bits()))
            .width(ui.available_width())
            .height(ui.ctx().screen_rect().height())
            .selected_text(
                egui::RichText::new(selected)
                    .size(font_size(scale, 0.010185185))
                    .color(OFF_WHITE),
            )
            .show_ui(ui, |ui| {
                for (value, name) in items {
                    let is_selected = current == *value;
                    if ui
                        .selectable_label(
                            is_selected,
                            egui::RichText::new(*name).size(font_size(scale, 0.010185185)),
                        )
                        .clicked()
                    {
                        setter.begin_set_parameter(param);
                        setter.set_parameter(param, *value);
                        setter.end_set_parameter(param);
                    }
                }
            });
    });
}

// ---------------------------------------------------------------------------
// Inline help (`add-parameter-tooltips`)
// ---------------------------------------------------------------------------

/// Paints `text` and a help badge right of it as one unit, placed by `align`
/// at `pos`. Hovering the badge, and only the badge, shows `help`.
#[allow(clippy::too_many_arguments)]
fn paint_label_with_badge(
    ui: &egui::Ui,
    param: ParamPtr,
    widget: egui::Rect,
    pos: egui::Pos2,
    align: egui::Align2,
    text: String,
    font: egui::FontId,
    colour: egui::Color32,
    help: &'static str,
) {
    note_help(param, help);
    let side = font.size;
    let gap = font.size * 0.3;
    let galley = ui.painter().layout_no_wrap(text, font, colour);
    let size = egui::vec2(galley.size().x + gap + side, galley.size().y.max(side));
    let unit = align.anchor_size(pos, size);
    let text_pos = egui::pos2(unit.min.x, unit.center().y - galley.size().y * 0.5);
    ui.painter().galley(text_pos, galley, colour);
    let badge = egui::Rect::from_center_size(
        egui::pos2(unit.max.x - side * 0.5, unit.center().y),
        egui::vec2(side, side),
    );
    paint_info_badge(ui, param, badge, widget, help);
}

/// The help badge: a 1 px circle with a centred "i" in `MUTED_GREY`, painted
/// (egui's fonts have no ⓘ), with the tooltip on its own hover area.
fn paint_info_badge(
    ui: &egui::Ui,
    param: ParamPtr,
    badge: egui::Rect,
    widget: egui::Rect,
    help: &str,
) {
    note_badge(param, badge, widget);
    let radius = badge.width() * 0.45;
    let painter = ui.painter();
    painter.circle_stroke(
        badge.center(),
        radius,
        egui::Stroke::new(1.0 / ui.ctx().pixels_per_point(), MUTED_GREY),
    );
    painter.text(
        badge.center(),
        egui::Align2::CENTER_CENTER,
        "i",
        egui::FontId::proportional(radius * 1.4 * super::fonts::UI_EM_SCALE),
        MUTED_GREY,
    );
    let mut response = ui.interact(
        badge,
        ui.id().with(("help-badge", param)),
        egui::Sense::hover(),
    );
    // Open the help above the badge, where the pointer doesn't cover it.
    // egui places a tooltip below its widget whenever it fits; the rect it
    // places against is stretched to the bottom of the screen so it never
    // does, and the tooltip goes above (or beside, at the very top). The
    // hover area was taken above and stays the badge.
    response.rect.max.y = response
        .rect
        .max
        .y
        .max(ui.ctx().screen_rect().bottom() + 1.0);
    response.on_hover_text(help);
}

/// Format a parameter value for display.
fn format_value(value: f32, min: f32, max: f32) -> String {
    let range = max - min;
    if range > 100.0 {
        format!("{:.0}", value)
    } else if range > 10.0 {
        format!("{:.1}", value)
    } else if range > 1.0 {
        format!("{:.2}", value)
    } else {
        format!("{:.3}", value)
    }
}

/// Draw a recessed panel frame.
fn recessed_panel(scale: f32) -> egui::Frame {
    egui::Frame::new()
        .fill(RECESSED_BG)
        .inner_margin(egui::Margin::same(width_pct(scale, 0.005555556) as i8))
        .stroke(egui::Stroke::new(
            1.0,
            egui::Color32::from_rgb(0x22, 0x22, 0x22),
        ))
}

/// Draw a metal panel frame.
fn metal_panel(scale: f32) -> egui::Frame {
    egui::Frame::new()
        .fill(egui::Color32::from_rgb(0x2A, 0x2A, 0x2A))
        .inner_margin(egui::Margin::same(width_pct(scale, 0.0074074073) as i8))
        .stroke(egui::Stroke::new(1.0, STEEL_LIGHT))
}

/// Draw a section heading with accent color.
fn section_heading(ui: &mut egui::Ui, text: &str, accent: egui::Color32, scale: f32) {
    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new(text)
                .size(font_size(scale, 0.009259259))
                .color(OFF_WHITE)
                .strong(),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let rect = ui.available_rect_before_wrap();
            let painter = ui.painter();
            // Small accent dot
            painter.circle_filled(
                egui::pos2(
                    rect.right() - width_pct(scale, 0.0037037036),
                    rect.center().y,
                ),
                width_pct(scale, 0.0027777778),
                accent,
            );
        });
    });
    // Separator line
    let rect = ui.available_rect_before_wrap();
    let painter = ui.painter();
    painter.line_segment(
        [rect.left_top(), egui::pos2(rect.right(), rect.left_top().y)],
        egui::Stroke::new(1.0, CONCRETE),
    );
    ui.add_space(height_pct(scale, 0.0026041667));
}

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

fn render_header(
    ui: &mut egui::Ui,
    params: &CorrosionParams,
    setter: &ParamSetter,
    state: &mut EditorUiState,
    scale: f32,
) {
    let panel = metal_panel(scale);
    panel.show(ui, |ui| {
        let original_item_spacing_x = ui.spacing().item_spacing.x;
        ui.spacing_mut().item_spacing.x = 0.0;
        // Three columns: the brand block takes only the room it needs, the
        // preset bank keeps a third of the header, and the mode selectors
        // and faders get the rest.
        let total = ui.available_width();
        let brand_width = total * HEADER_BRAND_SHARE;
        let preset_width = total / 3.0;
        ui.with_layout(egui::Layout::left_to_right(egui::Align::Min), |ui| {
            header_column(ui, brand_width, |ui| {
                ui.horizontal(|ui| {
                    metal_panel(scale).show(ui, |ui| {
                        ui.add_space(width_pct(scale, 0.0018518518));
                        ui.label(
                            egui::RichText::new("CORROSION")
                                .size(font_size(scale, 0.02037037))
                                .family(super::fonts::brand_family())
                                .color(OFF_WHITE)
                                .strong(),
                        );
                    });
                    ui.add_space(width_pct(scale, 0.0074074073));
                    let (accent_rect, _) = ui.allocate_exact_size(
                        egui::vec2(width_pct(scale, 0.0018518518), height_pct(scale, 0.03125)),
                        egui::Sense::hover(),
                    );
                    ui.painter().rect_filled(accent_rect, 0.0, DANGER_RED);
                    ui.add_space(width_pct(scale, 0.0037037036));
                    // Measure the two lines first and reserve their width,
                    // plus a margin, so the next column starts after them.
                    let font = egui::FontId::new(
                        font_size(scale, 0.0074074073),
                        super::fonts::brand_family(),
                    );
                    let galley1 = ui.painter().layout_no_wrap(
                        "INDUSTRIAL RESONATOR".into(),
                        font.clone(),
                        MUTED_GREY,
                    );
                    let galley2 = ui.painter().layout_no_wrap(
                        "MODEL: CR-89X".into(),
                        font.clone(),
                        MUTED_GREY,
                    );
                    let text_width = galley1.rect.width().max(galley2.rect.width());
                    let text_block_size = egui::vec2(
                        text_width + width_pct(scale, 0.014814815),
                        height_pct(scale, 0.03125),
                    );
                    let (text_rect, _) =
                        ui.allocate_exact_size(text_block_size, egui::Sense::hover());
                    let painter = ui.painter();
                    let gap = height_pct(scale, 0.0026041667);
                    let total_h = galley1.rect.height() + galley2.rect.height() + gap;
                    let y = text_rect.center().y - total_h / 2.0;
                    painter.galley(egui::pos2(text_rect.min.x, y), galley1.clone(), MUTED_GREY);
                    painter.galley(
                        egui::pos2(text_rect.min.x, y + galley1.rect.height() + gap),
                        galley2,
                        MUTED_GREY,
                    );
                });
            });

            header_column(ui, preset_width, |ui| {
                ui.vertical_centered(|ui| {
                    render_preset_loader(ui, params, setter, state, scale);
                });
            });

            let controls_width = ui.available_width();
            header_column(ui, controls_width, |ui| {
                ui.horizontal(|ui| {
                    let original_item_spacing_x = ui.spacing().item_spacing.x;
                    ui.spacing_mut().item_spacing.x = 0.0;
                    let fader_width = width_pct(scale, GLOBAL_FADER_WIDTH);
                    let leading_padding = width_pct(scale, 0.0037037036);
                    let fader_gap = width_pct(scale, 0.0074074073);
                    let combo_width = ((ui.available_width()
                        - leading_padding
                        - fader_width * 3.0
                        - fader_gap * 2.0)
                        / 2.0)
                        .max(0.0);

                    ui.add_space(leading_padding);

                    // The four mode selectors share the space left of the faders
                    // as a 2 x 2 grid. They used to sit in one row sized for two,
                    // which made this column, and through `ui.columns` the whole
                    // editor, about 1.7 times wider than the window.
                    ui.allocate_ui_with_layout(
                        egui::vec2(combo_width * 2.0, ui.available_height()),
                        egui::Layout::top_down(egui::Align::LEFT),
                        |ui| {
                            for row in [[0, 1], [2, 3]] {
                                ui.horizontal(|ui| {
                                    for index in row {
                                        match index {
                                            0 => {
                                                ui.allocate_ui_with_layout(
                                                    egui::vec2(combo_width, ui.available_height()),
                                                    egui::Layout::top_down(egui::Align::LEFT),
                                                    |ui| {
                                                        industrial_combo(
                                                            ui,
                                                            "ui-scale-header",
                                                            "SCALE",
                                                            &params.ui_scale,
                                                            &UI_SCALE_ITEMS,
                                                            setter,
                                                            MUTED_GREY,
                                                            scale,
                                                        );
                                                    },
                                                );
                                            }
                                            1 => {
                                                ui.allocate_ui_with_layout(
                                                    egui::vec2(combo_width, ui.available_height()),
                                                    egui::Layout::top_down(egui::Align::LEFT),
                                                    |ui| {
                                                        industrial_combo(
                                                            ui,
                                                            "quality-mode-header",
                                                            "MODE",
                                                            &params.quality_mode,
                                                            &QUALITY_MODE_ITEMS,
                                                            setter,
                                                            SAFETY_YELLOW,
                                                            scale,
                                                        );
                                                    },
                                                );
                                            }
                                            2 => {
                                                ui.allocate_ui_with_layout(
                                                    egui::vec2(combo_width, ui.available_height()),
                                                    egui::Layout::top_down(egui::Align::LEFT),
                                                    |ui| {
                                                        industrial_combo(
                                                            ui,
                                                            "play-mode-header",
                                                            "NOTE MODE",
                                                            &params.play_mode,
                                                            &PLAY_MODE_ITEMS,
                                                            setter,
                                                            SAFETY_YELLOW,
                                                            scale,
                                                        );
                                                    },
                                                );
                                            }
                                            3 => {
                                                ui.allocate_ui_with_layout(
                                                    egui::vec2(combo_width, ui.available_height()),
                                                    egui::Layout::top_down(egui::Align::LEFT),
                                                    |ui| {
                                                        industrial_combo(
                                                            ui,
                                                            "limiter-mode-header",
                                                            "LIMITER",
                                                            &params.limiter_mode,
                                                            &LIMITER_MODE_ITEMS,
                                                            setter,
                                                            DANGER_RED,
                                                            scale,
                                                        );
                                                    },
                                                );
                                            }
                                            _ => {}
                                        }
                                    }
                                });
                            }
                        },
                    );
                    vfader_global(
                        ui,
                        "OUTPUT",
                        &params.output,
                        0.0,
                        util::db_to_gain(40.0),
                        setter,
                        SAFETY_YELLOW,
                        scale,
                    );
                    ui.add_space(fader_gap);
                    vfader_global(
                        ui,
                        "WIDTH",
                        &params.width,
                        -2.0,
                        3.0,
                        setter,
                        RUST_ORANGE,
                        scale,
                    );
                    ui.add_space(fader_gap);
                    vfader_global(
                        ui,
                        "BODY",
                        &params.body,
                        0.0,
                        5.0,
                        setter,
                        DANGER_RED,
                        scale,
                    );
                    ui.spacing_mut().item_spacing.x = original_item_spacing_x;
                });
            });
        });
        ui.spacing_mut().item_spacing.x = original_item_spacing_x;
    });
}

/// Share of the header's width set aside for the brand block (logo and
/// model text); it grows if its content needs more, and the controls get
/// whatever is left after the preset bank's third.
const HEADER_BRAND_SHARE: f32 = 0.21;

/// One header column, at least `width` wide.
fn header_column(ui: &mut egui::Ui, width: f32, add: impl FnOnce(&mut egui::Ui)) {
    ui.allocate_ui_with_layout(
        egui::vec2(width, ui.available_height()),
        egui::Layout::top_down(egui::Align::LEFT),
        |ui| {
            ui.set_min_width(width);
            add(ui);
        },
    );
}

/// Width of a header fader's cell, as a share of the editor width: room for
/// its label and help badge.
const GLOBAL_FADER_WIDTH: f32 = 0.050925925;
/// Height of a header fader's track, as a share of the layout height.
const GLOBAL_FADER_TRACK_HEIGHT: f32 = 0.0625;

/// Small vertical fader for global controls (Output, Width, Body).
fn vfader_global(
    ui: &mut egui::Ui,
    label: &str,
    param: &FloatParam,
    min: f32,
    max: f32,
    setter: &ParamSetter,
    accent: egui::Color32,
    scale: f32,
) {
    note_drawn(param.as_ptr());
    let track_width = width_pct(scale, 0.009259259);
    let track_height = height_pct(scale, GLOBAL_FADER_TRACK_HEIGHT);
    let desired = egui::vec2(
        width_pct(scale, GLOBAL_FADER_WIDTH),
        track_height + height_pct(scale, GLOBAL_VFADER_TRACK_TOP + 0.018229166),
    );

    let (rect, response) = ui.allocate_exact_size(desired, egui::Sense::click_and_drag());

    let value = param.value();
    let normalized = if (max - min).abs() > f32::EPSILON {
        ((value - min) / (max - min)).clamp(0.0, 1.0)
    } else {
        0.5
    };

    if response.drag_started() {
        setter.begin_set_parameter(param);
    }
    if response.dragged() {
        if let Some(pointer) = response.interact_pointer_pos() {
            let track_top = rect.min.y + height_pct(scale, GLOBAL_VFADER_TRACK_TOP);
            if track_height > 0.0 {
                let new_norm = (1.0 - (pointer.y - track_top) / track_height).clamp(0.0, 1.0);
                let new_val = min + new_norm * (max - min);
                if (new_val - value).abs() > f32::EPSILON {
                    setter.set_parameter(param, new_val);
                }
            }
        }
    }
    if response.drag_stopped() {
        setter.end_set_parameter(param);
    }
    if response.clicked() {
        setter.begin_set_parameter(param);
        if let Some(pointer) = response.interact_pointer_pos() {
            let track_top = rect.min.y + height_pct(scale, GLOBAL_VFADER_TRACK_TOP);
            if track_height > 0.0 {
                let new_norm = (1.0 - (pointer.y - track_top) / track_height).clamp(0.0, 1.0);
                let new_val = min + new_norm * (max - min);
                if (new_val - value).abs() > f32::EPSILON {
                    setter.set_parameter(param, new_val);
                }
            }
        }
        setter.end_set_parameter(param);
    }

    let painter = ui.painter();
    let cx = rect.center().x;

    // Label
    paint_label_with_badge(
        ui,
        param.as_ptr(),
        rect,
        egui::pos2(cx, rect.min.y + height_pct(scale, 0.0052083335)),
        egui::Align2::CENTER_TOP,
        label.to_string(),
        egui::FontId::proportional(font_size(scale, 0.0074074073)),
        MUTED_GREY,
        help_for(label),
    );
    let painter = ui.painter();

    // Track
    let track_top = rect.min.y + height_pct(scale, GLOBAL_VFADER_TRACK_TOP);
    let track_rect = egui::Rect::from_min_max(
        egui::pos2(cx - track_width * 0.5, track_top),
        egui::pos2(cx + track_width * 0.5, track_top + track_height),
    );
    painter.rect_filled(track_rect, width_pct(scale, 0.0018518518), RECESSED_BG);
    painter.rect_stroke(
        track_rect,
        width_pct(scale, 0.0018518518),
        egui::Stroke::new(1.0, CONCRETE),
        egui::StrokeKind::Outside,
    );

    // Fill
    let fill_height = track_height * normalized;
    let fill_rect = egui::Rect::from_min_max(
        egui::pos2(track_rect.min.x + 1.0, track_rect.max.y - fill_height),
        egui::pos2(track_rect.max.x - 1.0, track_rect.max.y - 1.0),
    );
    if fill_rect.height() > 0.0 {
        painter.rect_filled(fill_rect, 0.0, accent.linear_multiply(0.8));
        painter.line_segment(
            [fill_rect.left_top(), fill_rect.right_top()],
            egui::Stroke::new(width_pct(scale, 0.0018518518), OFF_WHITE),
        );
    }
}

/// The preset menu's entries: a submenu per folder, a selectable label per
/// preset (setting `load` when clicked), and a note in an empty folder.
fn render_preset_menu(
    ui: &mut egui::Ui,
    state: &EditorUiState,
    nodes: &[MenuNode],
    text_size: f32,
    load: &mut Option<usize>,
) {
    if nodes.is_empty() {
        ui.label(
            egui::RichText::new("No presets yet")
                .size(text_size)
                .color(MUTED_GREY),
        );
    }
    for node in nodes {
        match node {
            MenuNode::Folder(name, children) => {
                ui.menu_button(egui::RichText::new(name).size(text_size), |ui| {
                    render_preset_menu(ui, state, children, text_size, load);
                });
            }
            MenuNode::Preset(index) => {
                let selected = *index == state.selected_preset;
                if ui
                    .selectable_label(
                        selected,
                        egui::RichText::new(state.preset_name(*index)).size(text_size),
                    )
                    .clicked()
                {
                    *load = Some(*index);
                    ui.close_menu();
                }
            }
        }
    }
}

/// Import… and Export… next to Open folder (`add-preset-import-export`):
/// each opens the system file dialog; both stay disabled while one is open,
/// and the answer is handled on the frame it arrives.
#[cfg(feature = "gui")]
fn render_import_export(
    ui: &mut egui::Ui,
    params: &CorrosionParams,
    setter: &ParamSetter,
    state: &mut EditorUiState,
    text_size: f32,
) {
    use super::file_dialog::{self, Request};
    if let Some(answer) = state.file_dialog.as_ref().and_then(|p| p.poll()) {
        let request = state.file_dialog.take().map(|p| p.request);
        match request {
            Some(Request::Import) => {
                if let Some(preset) = state.finish_import(answer) {
                    apply_preset(params, setter, &preset);
                }
            }
            Some(Request::Export { .. }) => state.finish_export(answer, params),
            None => {}
        }
    }
    let idle = state.file_dialog.is_none();
    if !idle {
        // Keep polling while the dialog is open, even with no input here.
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(100));
    }
    let (import_enabled, import_tip) = import_button(idle, state.user_preset_dir.is_some());
    let import = ui
        .add_enabled(
            import_enabled,
            egui::Button::new(egui::RichText::new("Import…").size(text_size)),
        )
        .on_hover_text(import_tip)
        .on_disabled_hover_text(import_tip);
    if import.clicked() {
        state.save_message = None;
        state.file_dialog = Some(file_dialog::open(Request::Import));
    }
    let export_tip = "Save the current sound as a preset file anywhere you like";
    let export = ui
        .add_enabled(
            idle,
            egui::Button::new(egui::RichText::new("Export…").size(text_size)),
        )
        .on_hover_text(export_tip)
        .on_disabled_hover_text("A file dialog is already open");
    if export.clicked() {
        state.save_message = None;
        let file_name = state.export_file_name();
        state.file_dialog = Some(file_dialog::open(Request::Export { file_name }));
    }
}

/// Whether Import… is enabled, and its tooltip.
#[cfg(feature = "gui")]
fn import_button(idle: bool, has_user_folder: bool) -> (bool, &'static str) {
    match (idle, has_user_folder) {
        (false, _) => (false, "A file dialog is already open"),
        (true, false) => (
            false,
            "No user preset folder: this system doesn't set the variables it lives under",
        ),
        (true, true) => (
            true,
            "Copy preset files into the Save folder above, then load the last one",
        ),
    }
}

fn render_preset_loader(
    ui: &mut egui::Ui,
    params: &CorrosionParams,
    setter: &ParamSetter,
    state: &mut EditorUiState,
    scale: f32,
) {
    metal_panel(scale).show(ui, |ui| {
        ui.vertical_centered(|ui| {
            ui.label(
                egui::RichText::new("PRESET BANK")
                    .size(font_size(scale, 0.0069444445))
                    .color(MUTED_GREY),
            );
            ui.horizontal(|ui| {
                let count = state.preset_count();
                if count == 0 {
                    ui.label(
                        egui::RichText::new("No presets")
                            .size(font_size(scale, 0.008333334))
                            .color(MUTED_GREY),
                    );
                    return;
                }

                state.selected_preset = state.selected_preset.min(count - 1);
                let current = state.selected_preset;
                let selected_text = {
                    let entry = state.entry(current);
                    let mut parts = entry.folder.clone();
                    parts.push(entry.name.clone());
                    parts.join(" / ")
                };
                let mut load = None;
                let text_size = font_size(scale, 0.012962963);

                let arrow_size =
                    egui::vec2(width_pct(scale, 0.016666668), height_pct(scale, 0.0234375));
                if ui
                    .add_sized(
                        arrow_size,
                        egui::Button::new(egui::RichText::new("‹").size(text_size)),
                    )
                    .clicked()
                {
                    load = Some(state.step_in_folder(current, -1));
                }

                let spacing = ui.spacing().item_spacing.x;
                let menu_width = (ui.available_width() - arrow_size.x - spacing).max(0.0);
                let button = egui::Button::new(
                    egui::RichText::new(selected_text)
                        .size(text_size)
                        .color(OFF_WHITE),
                )
                .min_size(egui::vec2(menu_width, arrow_size.y))
                .truncate();
                let menu = state.menu();
                let opened = egui::menu::menu_custom_button(ui, button, |ui| {
                    render_preset_menu(ui, state, &menu, text_size, &mut load);
                })
                .response
                .clicked();
                // The user may have added presets or folders in the file
                // manager (Open folder) since the last look.
                if opened && load.is_none() {
                    state.refresh_user_presets_keeping_selection();
                }

                if ui
                    .add_sized(
                        arrow_size,
                        egui::Button::new(egui::RichText::new("›").size(text_size)),
                    )
                    .clicked()
                {
                    load = Some(state.step_in_folder(current, 1));
                }

                if let Some(index) = load {
                    state.selected_preset = index;
                    if let Some(preset) = state.preset(index) {
                        apply_preset(params, setter, &preset);
                    }
                }
            });
            ui.horizontal(|ui| {
                let text_size = font_size(scale, 0.011111112);
                if state.confirm_overwrite {
                    ui.label(
                        egui::RichText::new(format!("Replace \"{}\"?", state.save_name.trim()))
                            .size(text_size)
                            .color(SAFETY_YELLOW),
                    );
                    if ui
                        .button(egui::RichText::new("Replace").size(text_size))
                        .clicked()
                    {
                        state.save(params, true);
                    }
                    if ui
                        .button(egui::RichText::new("Cancel").size(text_size))
                        .clicked()
                    {
                        state.confirm_overwrite = false;
                    }
                } else {
                    // The folder to save into: only user folders, never the
                    // factory bank (spec "Saving targets a user folder").
                    let folder_opened = egui::ComboBox::from_id_salt("save-folder")
                        .width(width_pct(scale, 0.06))
                        .selected_text(
                            egui::RichText::new(user_folder_label(&state.save_folder))
                                .size(text_size),
                        )
                        .show_ui(ui, |ui| {
                            for folder in state.user_folders.clone() {
                                let label = user_folder_label(&folder);
                                ui.selectable_value(
                                    &mut state.save_folder,
                                    folder,
                                    egui::RichText::new(label).size(text_size),
                                );
                            }
                        })
                        .response
                        .clicked();
                    if folder_opened {
                        state.refresh_user_presets_keeping_selection();
                    }
                    let field_width = (ui.available_width() - width_pct(scale, 0.05)).max(0.0);
                    ui.add_sized(
                        egui::vec2(field_width, height_pct(scale, 0.0234375)),
                        egui::TextEdit::singleline(&mut state.save_name).hint_text("Preset name"),
                    );
                    let save = egui::Button::new(egui::RichText::new("Save").size(text_size));
                    let can_save = !state.save_name.trim().is_empty();
                    if ui.add_enabled(can_save, save).clicked() {
                        state.save(params, false);
                    }
                }
            });
            // The web build has no folder to show: its user presets live in
            // the browser (`add-web-app`).
            #[cfg(not(target_arch = "wasm32"))]
            ui.horizontal(|ui| {
                let text_size = font_size(scale, 0.011111112);
                let (enabled, tooltip) = open_folder_button(state.user_preset_dir.as_deref());
                let open = ui
                    .add_enabled(
                        enabled,
                        egui::Button::new(egui::RichText::new("Open folder").size(text_size)),
                    )
                    .on_hover_text(&tooltip)
                    .on_disabled_hover_text(&tooltip);
                if open.clicked() {
                    state.open_user_folder();
                }
                #[cfg(feature = "gui")]
                render_import_export(ui, params, setter, state, text_size);
            });
            let notice = match (&state.save_message, state.unreadable_user_presets) {
                (Some((message, is_error)), _) => Some((message.clone(), *is_error)),
                (None, 0) => None,
                (None, n) => Some((format!("{n} user preset file(s) couldn't be read"), true)),
            };
            if let Some((message, is_error)) = notice {
                ui.label(
                    egui::RichText::new(message)
                        .size(font_size(scale, 0.0069444445))
                        .color(if is_error { DANGER_RED } else { MUTED_GREY }),
                );
            }
            ui.horizontal(|ui| {
                use crate::randomizer::RandomizerMode;
                let text_size = font_size(scale, 0.011111112);
                egui::ComboBox::from_id_salt("randomizer-mode")
                    .selected_text(
                        egui::RichText::new(state.randomizer_mode.name()).size(text_size),
                    )
                    .show_ui(ui, |ui| {
                        for mode in [
                            RandomizerMode::Safe,
                            RandomizerMode::Object,
                            RandomizerMode::Damage,
                            RandomizerMode::Full,
                        ] {
                            ui.selectable_value(
                                &mut state.randomizer_mode,
                                mode,
                                egui::RichText::new(mode.name()).size(text_size),
                            );
                        }
                    });
                if ui
                    .button(egui::RichText::new("Randomize").size(text_size))
                    .clicked()
                {
                    let patch = crate::randomizer::randomize(
                        state.randomizer_mode,
                        &mut state.randomizer_noise,
                    );
                    for (param, value) in randomizer_assignments(params, &patch) {
                        setter.begin_set_parameter(param);
                        setter.set_parameter(param, value);
                        setter.end_set_parameter(param);
                    }
                }
            });
        });
    });
}

/// The parameters a randomized patch sets, and their values: only these
/// seven change (`h05-expose-missing-gui-controls`).
fn randomizer_assignments<'a>(
    params: &'a CorrosionParams,
    patch: &crate::randomizer::RandomizedParams,
) -> [(&'a FloatParam, f32); 7] {
    [
        (&params.size, patch.size),
        (&params.rust, patch.rust),
        (&params.damage, patch.damage),
        (&params.drive, patch.drive),
        (&params.width, patch.width),
        (&params.body, patch.body),
        (&params.output, patch.output),
    ]
}

/// Load `preset` into the plugin: every parameter except the editor-only
/// ones (`PRESET_SKIPPED_PARAMS`), each as one begin/set/end gesture so the
/// host records it. Driven by the parameter map, so no parameter can be
/// missed (`h04-load-every-preset-field-in-gui`).
fn apply_preset(params: &CorrosionParams, setter: &ParamSetter, preset: &Preset) {
    // The kit (`per-key-kits`): the preset's pads, or none.
    let kit = preset.kit.clone().unwrap_or_default();
    params.kit_table.load(&kit);
    *params.kit.write().unwrap_or_else(|e| e.into_inner()) = kit;
    let values: std::collections::HashMap<String, f32> =
        preset.parameter_values(params).into_iter().collect();
    for (id, ptr, _) in params.param_map() {
        if let Some(&normalized) = values.get(&id) {
            // SAFETY: `ptr` comes from the plugin's own parameter map, which
            // outlives the editor.
            unsafe {
                setter.raw_context.raw_begin_set_parameter(ptr);
                setter
                    .raw_context
                    .raw_set_parameter_normalized(ptr, normalized);
                setter.raw_context.raw_end_set_parameter(ptr);
            }
        }
    }
}

/// A factory folder's display name and its rank in the browser: the curated
/// folders in their fixed order, then Experimental, then any other folder.
fn factory_folder(slug: &str) -> (usize, String) {
    use crate::presets::factory::{CURATED_FOLDERS, DRUMS_FOLDER, EXPERIMENTAL_FOLDER};
    if let Some(rank) = CURATED_FOLDERS.iter().position(|f| *f == slug) {
        return (rank, title_case(slug));
    }
    if slug == DRUMS_FOLDER {
        return (CURATED_FOLDERS.len(), title_case(slug));
    }
    if slug == EXPERIMENTAL_FOLDER {
        return (CURATED_FOLDERS.len() + 1, title_case(slug));
    }
    (CURATED_FOLDERS.len() + 2, title_case(slug))
}

/// An experimental exciter folder's display name (the exciter's name) and
/// rank (its number).
fn exciter_folder(slug: &str) -> (usize, String) {
    use crate::presets::factory::{exciter_name, slug as slug_of, EXCITER_COUNT};
    (1..=EXCITER_COUNT)
        .find(|&e| slug_of(exciter_name(e)) == slug)
        .map_or((usize::MAX, title_case(slug)), |e| {
            (e as usize, exciter_name(e).to_string())
        })
}

fn title_case(slug: &str) -> String {
    slug.split('_')
        .map(|word| {
            let mut chars = word.chars();
            chars.next().map_or(String::new(), |first| {
                first.to_uppercase().chain(chars).collect()
            })
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Every embedded factory preset with its display folder, in browser order:
/// folders by rank (experimental exciters by number), presets by name.
fn load_factory_presets() -> Vec<PresetEntry> {
    fn walk(
        dir: &'static Dir<'static>,
        out: &mut Vec<(&'static include_dir::File<'static>, Vec<String>)>,
    ) {
        for file in dir.files() {
            let slugs = file
                .path()
                .parent()
                .map(|p| {
                    p.components()
                        .map(|c| c.as_os_str().to_string_lossy().into_owned())
                        .collect()
                })
                .unwrap_or_default();
            out.push((file, slugs));
        }
        for sub in dir.dirs() {
            walk(sub, out);
        }
    }
    let mut files = Vec::new();
    walk(&FACTORY_PRESETS_DIR, &mut files);
    let mut presets: Vec<((Vec<usize>, String), PresetEntry)> = files
        .into_iter()
        .filter(|(file, _)| {
            file.path()
                .extension()
                .is_some_and(|extension| extension == crate::presets::PRESET_EXTENSION)
        })
        .filter_map(|(file, slugs)| {
            let json = file.contents_utf8()?;
            let preset = Preset::from_json_str(json).ok()?;
            let (ranks, folder): (Vec<usize>, Vec<String>) = slugs
                .iter()
                .enumerate()
                .map(|(depth, slug)| match depth {
                    0 => factory_folder(slug),
                    _ if slugs[0] == crate::presets::factory::EXPERIMENTAL_FOLDER => {
                        exciter_folder(slug)
                    }
                    _ => (0, title_case(slug)),
                })
                .unzip();
            let key = (ranks, preset.name.to_lowercase());
            Some((
                key,
                PresetEntry {
                    name: preset.name,
                    folder,
                    source: PresetSource::Factory(json),
                },
            ))
        })
        .collect();
    // Within a folder by rank path (and then the folder's own name, for
    // unranked folders), then by preset name.
    presets.sort_by(|(a, ea), (b, eb)| (&a.0, &ea.folder, &a.1).cmp(&(&b.0, &eb.folder, &b.1)));
    presets.into_iter().map(|(_, entry)| entry).collect()
}

// ---------------------------------------------------------------------------
// Exciter column
// ---------------------------------------------------------------------------

fn render_exciter_column(
    ui: &mut egui::Ui,
    params: &CorrosionParams,
    setter: &ParamSetter,
    scale: f32,
) {
    let panel = metal_panel(scale);
    panel.show(ui, |ui| {
        // Column header
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new("EXCITER")
                    .size(font_size(scale, 0.014814815))
                    .color(OFF_WHITE)
                    .strong(),
            );
        });
        let rect = ui.available_rect_before_wrap();
        ui.painter().line_segment(
            [rect.left_top(), egui::pos2(rect.right(), rect.left_top().y)],
            egui::Stroke::new(width_pct(scale, 0.0018518518), SAFETY_YELLOW),
        );
        ui.add_space(height_pct(scale, 0.0052083335));

        // Model selector
        let exciter = ExciterType::from_int(params.exciter.value());
        industrial_combo(
            ui,
            "exciter-model",
            "Model Type",
            &params.exciter,
            exciter_model_items(),
            setter,
            SAFETY_YELLOW,
            scale,
        );

        // Description
        let panel_spec = exciter_panel(exciter);
        ui.label(
            egui::RichText::new(panel_spec.description)
                .size(font_size(scale, 0.0074074073))
                .color(MUTED_GREY),
        );
        ui.add_space(height_pct(scale, 0.0052083335));

        // Global Pressure, Speed and Roughness: they act on every exciter
        // model, so they sit with the selector rather than in a model's panel
        // (`h06-wire-global-exciter-controls`).
        let globals: [(&str, &FloatParam); 3] = [
            ("Pressure", &params.exciter_pressure),
            ("Speed", &params.exciter_speed),
            ("Roughness", &params.exciter_roughness),
        ];
        let knob_width = width_pct(scale, 0.053703703);
        let gap = ((ui.available_width() - globals.len() as f32 * knob_width)
            / (globals.len() + 1) as f32)
            .max(0.0);
        ui.horizontal(|ui| {
            ui.add_space(gap);
            for (label, param) in globals {
                industrial_knob_text(
                    ui, label, param, 0.0, 1.0, setter, OFF_WHITE, scale, true, true,
                );
                ui.add_space(gap);
            }
        });
        ui.add_space(height_pct(scale, 0.0052083335));

        if !panel_spec.controls.is_empty() {
            let recessed = recessed_panel(scale);
            recessed.show(ui, |ui| {
                section_heading(ui, panel_spec.title, SAFETY_YELLOW, scale);
                ui.add_space(height_pct(scale, 0.010416667));
                let controls = panel_spec.controls;
                let knob_count = controls.len();
                let cols = if knob_count <= 3 {
                    knob_count
                } else if knob_count <= 5 {
                    2
                } else {
                    3
                };
                let knob_width = width_pct(scale, 0.053703703);
                for row in controls.chunks(cols) {
                    let available = ui.available_width();
                    let total_knob_width = row.len() as f32 * knob_width;
                    let gap = if row.len() > 0 {
                        ((available - total_knob_width) / (row.len() + 1) as f32).max(0.0)
                    } else {
                        0.0
                    };
                    ui.horizontal(|ui| {
                        ui.add_space(gap);
                        for spec in row.iter() {
                            industrial_knob(
                                ui,
                                spec.label,
                                exciter_param_ref(params, spec.id),
                                spec.min,
                                spec.max,
                                setter,
                                SAFETY_YELLOW,
                                scale,
                                true,
                            );
                            ui.add_space(gap);
                        }
                    });
                    ui.add_space(height_pct(scale, 0.0078125));
                }
            });
        }

        ui.add_space(height_pct(scale, 0.0052083335));

        // Envelope (variant per family)
        render_envelope(ui, params, setter, exciter.family(), scale);

        ui.add_space(height_pct(scale, 0.0052083335));

        // Gesture modifiers
        let recessed = recessed_panel(scale);
        recessed.show(ui, |ui| {
            section_heading(ui, "Gesture Modifiers", SAFETY_YELLOW, scale);
            industrial_fader(
                ui,
                "Env Amount",
                &params.env_amount,
                0.0,
                1.0,
                setter,
                OFF_WHITE,
                scale,
            );
            industrial_fader(
                ui,
                "Vel To Peak",
                &params.velocity_to_peak,
                0.0,
                1.0,
                setter,
                OFF_WHITE,
                scale,
            );
            industrial_fader(
                ui,
                "Global Time",
                &params.global_time_scale,
                0.1,
                10.0,
                setter,
                OFF_WHITE,
                scale,
            );
            industrial_fader(
                ui,
                "Vel To Level",
                &params.velocity_to_level,
                0.0,
                1.0,
                setter,
                OFF_WHITE,
                scale,
            );
            industrial_fader(
                ui,
                "Vel To Time",
                &params.velocity_to_time,
                0.0,
                1.0,
                setter,
                OFF_WHITE,
                scale,
            );
            industrial_fader(
                ui,
                "Curve",
                &params.curve_tension,
                -1.0,
                1.0,
                setter,
                OFF_WHITE,
                scale,
            );
        });
    });
}

fn render_envelope(
    ui: &mut egui::Ui,
    params: &CorrosionParams,
    setter: &ParamSetter,
    family: ExciterFamily,
    scale: f32,
) {
    let recessed = recessed_panel(scale);
    recessed.show(ui, |ui| match family {
        ExciterFamily::Hit => {
            section_heading(ui, "Force Envelope (AD)", SAFETY_YELLOW, scale);
            ui.label(
                egui::RichText::new("One-shot impact envelope")
                    .size(font_size(scale, 0.0074074073))
                    .color(MUTED_GREY),
            );
            ui.add_space(height_pct(scale, 0.0052083335));
            let fader_w = width_pct(scale, 0.055555556);
            let gap = width_pct(scale, 0.018518519);
            let avail = ui.available_width();
            let total = 2.0 * fader_w + gap;
            let offset = ((avail - total) / 2.0).max(0.0);
            ui.horizontal(|ui| {
                ui.add_space(offset);
                industrial_vfader(
                    ui,
                    "Attack",
                    &params.env_attack,
                    0.001,
                    2.0,
                    setter,
                    SAFETY_YELLOW,
                    scale,
                );
                ui.add_space(gap);
                industrial_vfader(
                    ui,
                    "Release",
                    &params.env_release,
                    0.01,
                    5.0,
                    setter,
                    SAFETY_YELLOW,
                    scale,
                );
            });
        }
        ExciterFamily::Friction => {
            section_heading(ui, "Force Envelope (MSEG)", SAFETY_YELLOW, scale);
            ui.label(
                egui::RichText::new("6-stage gesture envelope")
                    .size(font_size(scale, 0.0074074073))
                    .color(MUTED_GREY),
            );
            ui.add_space(height_pct(scale, 0.0052083335));
            // Four faders per row (Onset Time and Onset Level side by side,
            // `m01-m04-m05-clarify-parameters`), at the ADSR panel's spacing.
            let fader_w = width_pct(scale, 0.055555556);
            let gap = width_pct(scale, 0.0074074073);
            let avail = ui.available_width();
            let offset_for =
                |faders: f32| ((avail - (faders * fader_w + (faders - 1.0) * gap)) / 2.0).max(0.0);
            ui.horizontal(|ui| {
                ui.add_space(offset_for(4.0));
                industrial_vfader(
                    ui,
                    "Onset",
                    &params.mseg_onset,
                    0.001,
                    1.0,
                    setter,
                    SAFETY_YELLOW,
                    scale,
                );
                ui.add_space(gap);
                industrial_vfader(
                    ui,
                    "Onset Lvl",
                    &params.mseg_onset_level,
                    0.0,
                    1.0,
                    setter,
                    SAFETY_YELLOW,
                    scale,
                );
                ui.add_space(gap);
                industrial_vfader(
                    ui,
                    "Attack",
                    &params.mseg_attack,
                    0.001,
                    2.0,
                    setter,
                    SAFETY_YELLOW,
                    scale,
                );
                ui.add_space(gap);
                industrial_vfader(
                    ui,
                    "Hold",
                    &params.mseg_hold,
                    0.0,
                    2.0,
                    setter,
                    SAFETY_YELLOW,
                    scale,
                );
            });
            ui.horizontal(|ui| {
                ui.add_space(offset_for(4.0));
                industrial_vfader(
                    ui,
                    "Decay",
                    &params.mseg_decay,
                    0.01,
                    5.0,
                    setter,
                    SAFETY_YELLOW,
                    scale,
                );
                ui.add_space(gap);
                industrial_vfader(
                    ui,
                    "Sustain",
                    &params.mseg_sustain,
                    0.0,
                    1.0,
                    setter,
                    SAFETY_YELLOW,
                    scale,
                );
                ui.add_space(gap);
                industrial_vfader(
                    ui,
                    "Release",
                    &params.mseg_release,
                    0.01,
                    5.0,
                    setter,
                    SAFETY_YELLOW,
                    scale,
                );
                ui.add_space(gap);
                industrial_vfader(
                    ui,
                    "Snap",
                    &params.release_snap,
                    0.0,
                    1.0,
                    setter,
                    SAFETY_YELLOW,
                    scale,
                );
            });
            ui.add_space(height_pct(scale, 0.0052083335));
            industrial_combo(
                ui,
                "loop-mode",
                "Loop",
                &params.loop_mode,
                &LOOP_MODE_ITEMS,
                setter,
                SAFETY_YELLOW,
                scale,
            );
            ui.horizontal(|ui| {
                let combo_width = ui.available_width() / 2.0;
                ui.allocate_ui_with_layout(
                    egui::vec2(combo_width, ui.available_height()),
                    egui::Layout::top_down(egui::Align::LEFT),
                    |ui| {
                        industrial_combo(
                            ui,
                            "loop-start",
                            "Start",
                            &params.loop_start_stage,
                            &LOOP_STAGE_ITEMS,
                            setter,
                            SAFETY_YELLOW,
                            scale,
                        );
                    },
                );
                ui.allocate_ui_with_layout(
                    egui::vec2(combo_width, ui.available_height()),
                    egui::Layout::top_down(egui::Align::LEFT),
                    |ui| {
                        industrial_combo(
                            ui,
                            "loop-end",
                            "End",
                            &params.loop_end_stage,
                            &LOOP_STAGE_ITEMS,
                            setter,
                            SAFETY_YELLOW,
                            scale,
                        );
                    },
                );
            });
        }
        ExciterFamily::Specialty => {
            section_heading(ui, "Force Envelope (ADSR)", SAFETY_YELLOW, scale);
            ui.label(
                egui::RichText::new("ADSR force shaping")
                    .size(font_size(scale, 0.0074074073))
                    .color(MUTED_GREY),
            );
            ui.add_space(height_pct(scale, 0.0052083335));
            let fader_w = width_pct(scale, 0.055555556);
            let gap = width_pct(scale, 0.0074074073);
            let avail = ui.available_width();
            let total = 4.0 * fader_w + 3.0 * gap;
            let offset = ((avail - total) / 2.0).max(0.0);
            ui.horizontal(|ui| {
                ui.add_space(offset);
                industrial_vfader(
                    ui,
                    "Attack",
                    &params.env_attack,
                    0.001,
                    2.0,
                    setter,
                    SAFETY_YELLOW,
                    scale,
                );
                ui.add_space(gap);
                industrial_vfader(
                    ui,
                    "Decay",
                    &params.env_decay,
                    0.01,
                    5.0,
                    setter,
                    SAFETY_YELLOW,
                    scale,
                );
                ui.add_space(gap);
                industrial_vfader(
                    ui,
                    "Sustain",
                    &params.env_sustain,
                    0.0,
                    1.0,
                    setter,
                    SAFETY_YELLOW,
                    scale,
                );
                ui.add_space(gap);
                industrial_vfader(
                    ui,
                    "Release",
                    &params.env_release,
                    0.01,
                    5.0,
                    setter,
                    SAFETY_YELLOW,
                    scale,
                );
            });
        }
    });
}

// ---------------------------------------------------------------------------
// Resonator column
// ---------------------------------------------------------------------------

fn render_resonator_column(
    ui: &mut egui::Ui,
    params: &CorrosionParams,
    setter: &ParamSetter,
    scale: f32,
) {
    let panel = metal_panel(scale);
    panel.show(ui, |ui| {
        // Column header with accent border
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new("RESONATOR")
                    .size(font_size(scale, 0.014814815))
                    .color(OFF_WHITE)
                    .strong(),
            );
        });
        let rect = ui.available_rect_before_wrap();
        ui.painter().line_segment(
            [rect.left_top(), egui::pos2(rect.right(), rect.left_top().y)],
            egui::Stroke::new(width_pct(scale, 0.0018518518), RUST_ORANGE),
        );
        ui.add_space(height_pct(scale, 0.0052083335));

        // Model selector
        let object = Object::from_int(params.object.value());
        let object_items: Vec<(i32, &'static str)> = (0..=8)
            .map(|value| (value, Object::from_int(value).name()))
            .collect();
        industrial_combo(
            ui,
            "resonator-model",
            "Material",
            &params.object,
            &object_items,
            setter,
            RUST_ORANGE,
            scale,
        );

        // Description
        let panel_spec = resonator_panel(object);
        ui.label(
            egui::RichText::new(panel_spec.description)
                .size(font_size(scale, 0.0074074073))
                .color(MUTED_GREY),
        );
        ui.add_space(height_pct(scale, 0.0052083335));

        // Resonator controls (knobs)
        if !panel_spec.controls.is_empty() {
            let recessed = recessed_panel(scale);
            recessed.show(ui, |ui| {
                section_heading(ui, panel_spec.title, RUST_ORANGE, scale);
                ui.add_space(width_pct(scale, 0.0074074073));
                let controls = panel_spec.controls;
                let knob_count = controls.len();
                let cols = if knob_count <= 3 {
                    knob_count
                } else {
                    (knob_count as f32).sqrt().ceil() as usize
                };
                let knob_width = width_pct(scale, 0.053703703);
                for row in controls.chunks(cols) {
                    let available = ui.available_width();
                    let total_knob_width = row.len() as f32 * knob_width;
                    let gap = if row.len() > 0 {
                        ((available - total_knob_width) / (row.len() + 1) as f32).max(0.0)
                    } else {
                        0.0
                    };
                    ui.horizontal(|ui| {
                        ui.add_space(gap);
                        for spec in row.iter() {
                            industrial_knob(
                                ui,
                                spec.label,
                                resonator_param_ref(params, spec.id),
                                spec.min,
                                spec.max,
                                setter,
                                RUST_ORANGE,
                                scale,
                                true,
                            );
                            ui.add_space(gap);
                        }
                    });
                    ui.add_space(height_pct(scale, 0.0078125));
                }
            });
        }

        // Brightness tilts every object's mode gains, so it sits with the
        // object's own controls rather than in one object's panel
        // (`h05-expose-missing-gui-controls`).
        industrial_fader(
            ui,
            "Brightness",
            &params.res_brightness,
            0.0,
            1.0,
            setter,
            OFF_WHITE,
            scale,
        );

        ui.add_space(height_pct(scale, 0.0052083335));

        // Environmental Exposure (rust/damage/heat/sludge/thickness)
        let recessed = recessed_panel(scale);
        recessed.show(ui, |ui| {
            section_heading(ui, "Environmental Exposure", DANGER_RED, scale);
            industrial_fader(
                ui,
                "Rust",
                &params.rust,
                0.0,
                5.0,
                setter,
                RUST_ORANGE,
                scale,
            );
            industrial_fader(
                ui,
                "Damage",
                &params.damage,
                0.0,
                10.0,
                setter,
                OFF_WHITE,
                scale,
            );
            industrial_fader(
                ui,
                "Heat",
                &params.heat,
                0.0,
                1.0,
                setter,
                DANGER_RED,
                scale,
            );
            industrial_fader(
                ui,
                "Sludge",
                &params.sludge,
                0.0,
                1.0,
                setter,
                SAFETY_YELLOW,
                scale,
            );
            industrial_fader(
                ui,
                "Thickness",
                &params.thickness,
                0.0,
                1.0,
                setter,
                MUTED_GREY,
                scale,
            );
        });

        ui.add_space(height_pct(scale, 0.0052083335));

        // Mechanical Linkage
        let recessed = recessed_panel(scale);
        recessed.show(ui, |ui| {
            section_heading(ui, "Mechanical Linkage", OFF_WHITE, scale);
            industrial_fader(
                ui,
                "Strike Pos",
                &params.strike_position,
                0.0,
                1.0,
                setter,
                OFF_WHITE,
                scale,
            );
            industrial_fader(
                ui,
                "Coupling",
                &params.coupling_stiffness,
                0.0,
                1.0,
                setter,
                OFF_WHITE,
                scale,
            );
            industrial_fader(
                ui,
                "Pos Wander",
                &params.position_wander,
                0.0,
                1.0,
                setter,
                OFF_WHITE,
                scale,
            );
            industrial_fader_text(
                ui,
                "Wander Rate",
                &params.position_wander_rate,
                0.1,
                5.0,
                setter,
                OFF_WHITE,
                scale,
                FaderText::ParamRange,
            );
            industrial_fader(
                ui,
                "Pos Env",
                &params.position_envelope,
                0.0,
                1.0,
                setter,
                OFF_WHITE,
                scale,
            );
            industrial_fader(
                ui,
                "Anchor",
                &params.fundamental_anchor,
                0.0,
                1.0,
                setter,
                OFF_WHITE,
                scale,
            );
        });
    });
}

// ---------------------------------------------------------------------------
// Processing column
// ---------------------------------------------------------------------------

fn render_processing_column(
    ui: &mut egui::Ui,
    params: &CorrosionParams,
    setter: &ParamSetter,
    scale: f32,
    dot_colour: egui::Color32,
) {
    let panel = metal_panel(scale);
    panel.show(ui, |ui| {
        // Column header
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new("PROCESSING")
                    .size(font_size(scale, 0.014814815))
                    .color(OFF_WHITE)
                    .strong(),
            );
        });
        let rect = ui.available_rect_before_wrap();
        ui.painter().line_segment(
            [rect.left_top(), egui::pos2(rect.right(), rect.left_top().y)],
            egui::Stroke::new(width_pct(scale, 0.0018518518), CONCRETE),
        );
        ui.add_space(height_pct(scale, 0.0052083335));

        // Filter Bank (knobs)
        let recessed = recessed_panel(scale);
        recessed.show(ui, |ui| {
            section_heading(ui, "Filter Bank", OFF_WHITE, scale);
            ui.add_space(width_pct(scale, 0.0074074073));
            let large_knob_w = width_pct(scale, 0.053703703);
            let cutoff_offset = ((ui.available_width() - large_knob_w) / 2.0).max(0.0);
            ui.horizontal(|ui| {
                ui.add_space(cutoff_offset);
                industrial_knob(
                    ui,
                    "Cutoff",
                    &params.filter_cutoff,
                    20.0,
                    20000.0,
                    setter,
                    DANGER_RED,
                    scale,
                    true,
                );
            });
            ui.add_space(height_pct(scale, 0.0052083335));
            let small_knob_w = width_pct(scale, 0.044444445);
            let pair_w = 2.0 * small_knob_w + width_pct(scale, 0.022222223);
            let pair_offset = ((ui.available_width() - pair_w) / 2.0).max(0.0);
            ui.horizontal(|ui| {
                ui.add_space(pair_offset);
                industrial_knob(
                    ui,
                    "Resonance",
                    &params.filter_resonance,
                    0.0,
                    1.0,
                    setter,
                    OFF_WHITE,
                    scale,
                    false,
                );
                ui.add_space(width_pct(scale, 0.022222223));
                industrial_knob(
                    ui,
                    "Tolerance",
                    &params.component_tolerance,
                    0.0,
                    1.0,
                    setter,
                    OFF_WHITE,
                    scale,
                    false,
                );
            });
        });

        ui.add_space(height_pct(scale, 0.0052083335));

        // Overdrive Unit
        let recessed = recessed_panel(scale);
        recessed.show(ui, |ui| {
            section_heading(ui, "Overdrive Unit", OFF_WHITE, scale);
            industrial_fader(
                ui,
                "Drive Amt",
                &params.drive_amount,
                0.0,
                5.0,
                setter,
                OFF_WHITE,
                scale,
            );
            industrial_fader(
                ui,
                "Bias Starve",
                &params.bias_starvation,
                0.0,
                1.0,
                setter,
                OFF_WHITE,
                scale,
            );
            industrial_fader(
                ui,
                "Chaos",
                &params.chaos_depth,
                0.0,
                1.0,
                setter,
                OFF_WHITE,
                scale,
            );
            industrial_fader(
                ui,
                "Legacy Drive",
                &params.drive,
                0.0,
                5.0,
                setter,
                OFF_WHITE,
                scale,
            );
        });

        ui.add_space(height_pct(scale, 0.0052083335));

        // Dispersion (Body and spread)
        let recessed = recessed_panel(scale);
        recessed.show(ui, |ui| {
            section_heading(ui, "Dispersion", OFF_WHITE, scale);
            industrial_fader(
                ui,
                "Chassis Mat",
                &params.chassis_material,
                0.0,
                1.0,
                setter,
                OFF_WHITE,
                scale,
            );
            industrial_fader(
                ui,
                "Chassis Vol",
                &params.chassis_volume,
                0.0,
                1.0,
                setter,
                OFF_WHITE,
                scale,
            );
            industrial_fader(
                ui,
                "Spread",
                &params.spread_width,
                0.0,
                1.0,
                setter,
                OFF_WHITE,
                scale,
            );
            industrial_fader(
                ui,
                "Proximity",
                &params.listener_proximity,
                0.0,
                1.0,
                setter,
                OFF_WHITE,
                scale,
            );
        });

        ui.add_space(height_pct(scale, 0.0052083335));

        // Space
        let recessed = recessed_panel(scale);
        recessed.show(ui, |ui| {
            section_heading(ui, "Space", OFF_WHITE, scale);
            industrial_combo(
                ui,
                "space-mode",
                "Mode",
                &params.space_mode,
                &SPACE_MODE_ITEMS,
                setter,
                OFF_WHITE,
                scale,
            );
            industrial_fader(
                ui,
                "Amount",
                &params.space_amount,
                0.0,
                1.0,
                setter,
                OFF_WHITE,
                scale,
            );
            match params.space_mode.value() {
                1 => {
                    industrial_fader(
                        ui,
                        "Factory Size",
                        &params.factory_size,
                        0.0,
                        1.0,
                        setter,
                        OFF_WHITE,
                        scale,
                    );
                    industrial_fader(
                        ui,
                        "Machinery",
                        &params.machinery_clutter,
                        0.0,
                        1.0,
                        setter,
                        OFF_WHITE,
                        scale,
                    );
                    industrial_fader(
                        ui,
                        "Wall Impedance",
                        &params.wall_impedance,
                        0.0,
                        1.0,
                        setter,
                        OFF_WHITE,
                        scale,
                    );
                }
                2 => {
                    industrial_fader(
                        ui,
                        "Spring Tension",
                        &params.spring_tension,
                        0.0,
                        1.0,
                        setter,
                        OFF_WHITE,
                        scale,
                    );
                    industrial_fader(
                        ui,
                        "Wire Stiffness",
                        &params.wire_stiffness,
                        0.0,
                        1.0,
                        setter,
                        OFF_WHITE,
                        scale,
                    );
                    industrial_fader(
                        ui,
                        "Tank Size",
                        &params.spring_tank_size,
                        0.0,
                        1.0,
                        setter,
                        OFF_WHITE,
                        scale,
                    );
                }
                3 => {
                    // Sync names its division, or "Off" while Delay Time
                    // runs free (`h03-default-tempo-sync-off`).
                    industrial_fader_text(
                        ui,
                        "Sync",
                        &params.sync_rate,
                        0.0,
                        1.0,
                        setter,
                        OFF_WHITE,
                        scale,
                        FaderText::Param,
                    );
                    industrial_fader(
                        ui,
                        "Delay Time",
                        &params.delay_time,
                        0.0,
                        1.0,
                        setter,
                        OFF_WHITE,
                        scale,
                    );
                    industrial_fader(
                        ui,
                        "Movement",
                        &params.machinery_movement,
                        0.0,
                        1.0,
                        setter,
                        OFF_WHITE,
                        scale,
                    );
                    industrial_fader(
                        ui,
                        "HF Damping",
                        &params.high_frequency_damping,
                        0.0,
                        1.0,
                        setter,
                        OFF_WHITE,
                        scale,
                    );
                }
                _ => {}
            }
        });

        ui.add_space(height_pct(scale, 0.0052083335));

        // Brickwall Limiter (danger-red bordered)
        let limiter_frame = egui::Frame::new()
            .fill(RECESSED_BG)
            .inner_margin(egui::Margin::same((height_pct(scale, 0.0078125)) as i8))
            .stroke(egui::Stroke::new(
                width_pct(scale, 0.0018518518),
                DANGER_RED,
            ));
        limiter_frame.show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new("BRICKWALL LIMITER")
                        .size(font_size(scale, 0.009259259))
                        .color(DANGER_RED)
                        .strong(),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let (dot_rect, _) = ui.allocate_exact_size(
                        egui::vec2(
                            width_pct(scale, 0.0074074073),
                            width_pct(scale, 0.0074074073),
                        ),
                        egui::Sense::hover(),
                    );
                    note_diode_dot(dot_colour);
                    ui.painter().circle_filled(
                        dot_rect.center(),
                        height_pct(scale, 0.0052083335),
                        dot_colour,
                    );
                });
            });
            let rect = ui.available_rect_before_wrap();
            ui.painter().line_segment(
                [rect.left_top(), egui::pos2(rect.right(), rect.left_top().y)],
                egui::Stroke::new(1.0, DANGER_RED),
            );
            ui.add_space(width_pct(scale, 0.0018518518));
            industrial_fader(
                ui,
                "Ceiling",
                &params.analog_ceiling,
                0.5,
                1.0,
                setter,
                DANGER_RED,
                scale,
            );
            industrial_fader(
                ui,
                "Softness",
                &params.diode_softness,
                0.0,
                1.0,
                setter,
                OFF_WHITE,
                scale,
            );
            industrial_fader(
                ui,
                "Asymmetry",
                &params.diode_asymmetry,
                0.0,
                1.0,
                setter,
                OFF_WHITE,
                scale,
            );
        });
    });
}

/// The four macros, each a global bias across a cluster of destinations
/// (neutral at 0.5), in one strip above the footer
/// (`h05-expose-missing-gui-controls`).
fn render_macro_strip(
    ui: &mut egui::Ui,
    params: &CorrosionParams,
    setter: &ParamSetter,
    scale: f32,
) {
    let macros: [(&str, &FloatParam); 4] = [
        ("MASS", &params.macro_mass),
        ("CORROSION", &params.macro_corrosion),
        ("VIOLENCE", &params.macro_violence),
        ("BRIGHTNESS", &params.macro_brightness),
    ];
    recessed_panel(scale).show(ui, |ui| {
        section_heading(ui, "Macros", SAFETY_YELLOW, scale);
        let knob_width = width_pct(scale, 0.053703703);
        let gap = ((ui.available_width() - knob_width * macros.len() as f32)
            / (macros.len() + 1) as f32)
            .max(0.0);
        ui.horizontal(|ui| {
            ui.add_space(gap);
            for (label, param) in macros {
                industrial_knob(
                    ui,
                    label,
                    param,
                    0.0,
                    1.0,
                    setter,
                    SAFETY_YELLOW,
                    scale,
                    false,
                );
                ui.add_space(gap);
            }
        });
    });
}

fn render_footer(ui: &mut egui::Ui, scale: f32) {
    ui.add_space(height_pct(scale, 0.0052083335));
    let rect = ui.available_rect_before_wrap();
    let painter = ui.painter();
    // Top border
    painter.line_segment(
        [
            egui::pos2(rect.min.x, rect.min.y),
            egui::pos2(rect.max.x, rect.min.y),
        ],
        egui::Stroke::new(width_pct(scale, 0.0018518518), CONCRETE),
    );
    // Background
    let footer_rect = egui::Rect::from_min_max(
        rect.min,
        egui::pos2(rect.max.x, rect.min.y + width_pct(scale, 0.018518519)),
    );
    painter.rect_filled(footer_rect, 0.0, CHARCOAL);
    // Text
    painter.text(
        egui::pos2(
            footer_rect.min.x + width_pct(scale, 0.0074074073),
            footer_rect.center().y,
        ),
        egui::Align2::LEFT_CENTER,
        concat!("CORROSION ENGINE v", env!("CARGO_PKG_VERSION")),
        egui::FontId::proportional(font_size(scale, 0.0074074073)),
        MUTED_GREY,
    );
    painter.text(
        egui::pos2(
            footer_rect.max.x - width_pct(scale, 0.0074074073),
            footer_rect.center().y,
        ),
        egui::Align2::RIGHT_CENTER,
        "Industrial Physical Modeling",
        egui::FontId::proportional(font_size(scale, 0.0074074073)),
        MUTED_GREY,
    );
    // Claim the footer's space so the keyboard strip lands below it.
    ui.allocate_rect(footer_rect, egui::Sense::hover());
}

// ---------------------------------------------------------------------------
// Keyboard strip (`add-editor-keyboard`)
// ---------------------------------------------------------------------------

/// The strip's height at 100 % UI scale, and the gap above it.
const KEYBOARD_STRIP_BASE_HEIGHT: f32 = 64.0;
const KEYBOARD_STRIP_BASE_GAP: f32 = 8.0;
/// Black keys' width and length, relative to a white key.
const BLACK_KEY_WIDTH: f32 = 0.6;
const BLACK_KEY_LENGTH: f32 = 0.62;
/// Mouse velocity at the top of a key (it reaches 1.0 at the bottom).
const KEY_TOP_VELOCITY: f32 = 0.25;

/// The keyboard strip's editor-side state.
struct KeyboardStrip {
    sender: crate::gui_notes::NoteSender,
    /// The note the mouse holds, if any.
    mouse_note: Option<u8>,
    /// Whether the strip was live last frame: window focused and the
    /// pointer over the editor.
    focused: bool,
    /// The kit editor's state (`per-key-kits`).
    kit: KitEditor,
}

/// The kit bar's state (`per-key-kits`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct KitEditor {
    /// The key the kit bar acts on.
    selected: Option<u8>,
    /// Every key plays and is selectable, not only the kit zone.
    full_keyboard: bool,
    /// The pitch the editor's sound was last heard at: the last note
    /// played outside Kit mode, or a loaded pad's key plus its tune.
    /// Assign sets the tune from it.
    last_auditioned: Option<u8>,
}

impl KeyboardStrip {
    fn new(shared: Arc<crate::gui_notes::EditorNotes>) -> Self {
        Self {
            sender: crate::gui_notes::NoteSender::new(shared),
            mouse_note: None,
            focused: true,
            kit: KitEditor::default(),
        }
    }

    /// The window opened again: the audio thread released the editor's
    /// notes when it closed.
    fn reopened(&mut self) {
        self.sender.forget_held();
        self.mouse_note = None;
        self.focused = true;
    }

    /// Release everything the strip holds (focus lost).
    fn release_all(&mut self) {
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
const KIT_BAR_BASE_HEIGHT: f32 = 24.0;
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
fn render_kit_bar(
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
fn render_keyboard_strip(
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
mod tests {
    /// A host stand-in for headless editor renders: it accepts every
    /// parameter gesture and does nothing with it.
    struct NullGui;

    impl nih_plug::prelude::GuiContext for NullGui {
        fn plugin_api(&self) -> nih_plug::prelude::PluginApi {
            nih_plug::prelude::PluginApi::Clap
        }
        fn request_resize(&self) -> bool {
            false
        }
        unsafe fn raw_begin_set_parameter(&self, _param: nih_plug::prelude::ParamPtr) {}
        unsafe fn raw_set_parameter_normalized(
            &self,
            _param: nih_plug::prelude::ParamPtr,
            _normalized: f32,
        ) {
        }
        unsafe fn raw_end_set_parameter(&self, _param: nih_plug::prelude::ParamPtr) {}
        fn get_state(&self) -> nih_plug::prelude::PluginState {
            unimplemented!("not used by headless renders")
        }
        fn set_state(&self, _state: nih_plug::prelude::PluginState) {}
    }

    /// A host that records resize requests and accepts or refuses them.
    struct ResizeRecordingGui {
        accept: bool,
        requests: std::sync::atomic::AtomicUsize,
    }

    impl nih_plug::prelude::GuiContext for ResizeRecordingGui {
        fn plugin_api(&self) -> nih_plug::prelude::PluginApi {
            nih_plug::prelude::PluginApi::Vst3
        }
        fn request_resize(&self) -> bool {
            self.requests
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            self.accept
        }
        unsafe fn raw_begin_set_parameter(&self, _param: nih_plug::prelude::ParamPtr) {}
        unsafe fn raw_set_parameter_normalized(
            &self,
            _param: nih_plug::prelude::ParamPtr,
            _normalized: f32,
        ) {
        }
        unsafe fn raw_end_set_parameter(&self, _param: nih_plug::prelude::ParamPtr) {}
        fn get_state(&self) -> nih_plug::prelude::PluginState {
            unimplemented!("not used by resize tests")
        }
        fn set_state(&self, _state: nih_plug::prelude::PluginState) {}
    }

    /// Changing UI Scale asks the host to resize its window (it used to
    /// only send a viewport command, so the host window kept its size and the
    /// contents shrank inside it), and the host reads the new size from the
    /// editor state.
    #[test]
    fn ui_scale_change_requests_a_host_resize() {
        let editor_state = nih_plug_egui::EguiState::from_size(810, 630);
        let mut state = super::EditorUiState::new(1, (810, 630));
        let host = ResizeRecordingGui {
            accept: true,
            requests: std::sync::atomic::AtomicUsize::new(0),
        };

        // Same scale: nothing to do.
        assert_eq!(
            super::request_window_size(&mut state, 1, &editor_state, &host),
            None
        );
        assert_eq!(host.requests.load(std::sync::atomic::Ordering::Relaxed), 0);

        // 75 % -> 100 %: one request, the new size reported to the host.
        assert_eq!(
            super::request_window_size(&mut state, 2, &editor_state, &host),
            Some((1080, 840))
        );
        assert_eq!(host.requests.load(std::sync::atomic::Ordering::Relaxed), 1);
        assert_eq!(editor_state.size(), (1080, 840));

        // Asked once per change, not every frame.
        assert_eq!(
            super::request_window_size(&mut state, 2, &editor_state, &host),
            None
        );
        assert_eq!(host.requests.load(std::sync::atomic::Ordering::Relaxed), 1);

        // A host that refuses: the embedded window isn't resized.
        let refusing = ResizeRecordingGui {
            accept: false,
            requests: std::sync::atomic::AtomicUsize::new(0),
        };
        assert_eq!(
            super::request_window_size(&mut state, 0, &editor_state, &refusing),
            None
        );
        assert_eq!(
            refusing.requests.load(std::sync::atomic::Ordering::Relaxed),
            1
        );
    }

    /// A new instance opens at 75 % (810 x 630, with the keyboard strip),
    /// small enough for a host window on a 1080p screen.
    #[test]
    fn editor_opens_at_75_percent_by_default() {
        let params = crate::params::CorrosionParams::default();
        assert_eq!(params.ui_scale.value(), 1);
        assert_eq!(params.editor_state.size(), (810, 630));
        assert_eq!(
            super::scaled_editor_size(super::ui_scale_factor(1)),
            (810, 630)
        );
    }

    /// Right edge of the editor's content rendered headlessly, with the
    /// editor's own style, in a window `window` points wide and tall when UI
    /// Scale asks for `requested`.
    fn rendered_right_edge(
        params: &crate::params::CorrosionParams,
        requested: f32,
        window: (f32, f32),
    ) -> f32 {
        use nih_plug_egui::egui;
        let gui = NullGui;
        let setter = nih_plug::prelude::ParamSetter::new(&gui);
        let mut state = super::EditorUiState::new(1, (810, 576));
        let scale = super::layout_scale(requested, window.0);
        let ctx = crate::gui::editor::editor_test_context();
        super::apply_editor_style(&ctx, scale);
        let mut right = 0.0;
        for _ in 0..2 {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(window.0, window.1),
                )),
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    super::render_ui(ui, params, &setter, &mut state, scale);
                    right = ui.min_rect().max.x;
                });
            });
        }
        right
    }

    /// The editor's content is never wider than its window, at every UI
    /// Scale and for every exciter, and also when the window is narrower
    /// than the scale asks for (a host that refused the resize, or a DPI
    /// mismatch). The header's mode selectors used to make it about 1.7
    /// times wider than the window, pushing the third column off-screen.
    #[test]
    fn editor_content_fits_the_window_width() {
        use crate::params::exciter_param;
        let mut failures = Vec::new();
        for exciter in 1..=16 {
            let params = crate::params::CorrosionParams {
                exciter: exciter_param(exciter),
                ..Default::default()
            };
            let mut windows: Vec<(String, f32, (f32, f32))> = (0..=4)
                .map(|ui_scale| {
                    let requested = super::ui_scale_factor(ui_scale);
                    let (w, h) = super::scaled_editor_size(requested);
                    (
                        format!("UI Scale {ui_scale}"),
                        requested,
                        (w as f32, h as f32),
                    )
                })
                .collect();
            windows.push(("100 % in a 810-wide window".into(), 1.0, (810.0, 576.0)));
            windows.push((
                "100 % at 150 % DPI (720 points)".into(),
                1.0,
                (720.0, 512.0),
            ));
            for (label, requested, window) in windows {
                let right = rendered_right_edge(&params, requested, window);
                if right > window.0 + 1.0 {
                    failures.push(format!(
                        "exciter {exciter}, {label}: content reaches {right:.0} in a {:.0}-wide window",
                        window.0
                    ));
                }
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }

    #[test]
    fn layout_scale_never_exceeds_the_window() {
        assert_eq!(super::layout_scale(0.75, 810.0), 0.75);
        assert_eq!(super::layout_scale(0.75, 1080.0), 0.75);
        assert!((super::layout_scale(1.0, 810.0) - 0.75).abs() < 1e-6);
        assert_eq!(super::layout_scale(1.0, 0.0), 1.0);
    }

    // --- The limiter panel's diode dot (`add-asymmetric-diode-stage`) ---

    /// Renders one editor frame at `time` seconds and returns the colour the
    /// diode dot was drawn in.
    fn draw_dot(state: &mut super::EditorUiState, time: f64) -> nih_plug_egui::egui::Color32 {
        let params = crate::params::CorrosionParams::default();
        let gui = NullGui;
        let setter = nih_plug::prelude::ParamSetter::new(&gui);
        super::DRAWN_DIODE_DOT.with(|dot| dot.set(None));
        let ctx = crate::gui::editor::editor_test_context();
        let input = nih_plug_egui::egui::RawInput {
            screen_rect: Some(nih_plug_egui::egui::Rect::from_min_size(
                nih_plug_egui::egui::Pos2::ZERO,
                nih_plug_egui::egui::vec2(super::editor_width(1.0), super::editor_height(1.0)),
            )),
            time: Some(time),
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            nih_plug_egui::egui::CentralPanel::default().show(ctx, |ui| {
                super::render_ui(ui, &params, &setter, state, 1.0);
            });
        });
        super::DRAWN_DIODE_DOT
            .with(|dot| dot.get())
            .expect("the limiter panel draws its dot")
    }

    fn dot_state() -> super::EditorUiState {
        super::EditorUiState::new(2, (super::BASE_EDITOR_WIDTH, super::BASE_EDITOR_HEIGHT))
    }

    /// Runs a 200 Hz sine at `amplitude` through a default Render clipper for
    /// 0.1 s and publishes its reduction to `meter`, as the plugin does.
    fn clip_into(meter: &crate::dsp::DiodeMeter, amplitude: f32) {
        let mut clipper = crate::dsp::OversampledClipper::new();
        clipper.set_sample_rate(48_000.0);
        clipper.set_oversample_factor(16);
        clipper.set_parameters(0.9661, 0.5, 0.25);
        clipper.reset();
        for i in 0..4_800 {
            let x = amplitude * (std::f32::consts::TAU * 200.0 * i as f32 / 48_000.0).sin();
            clipper.process(x);
        }
        meter.publish(clipper.take_block_reduction_db());
    }

    fn resting() -> nih_plug_egui::egui::Color32 {
        super::DANGER_RED.linear_multiply(0.3)
    }

    #[test]
    fn diode_dot_rests_when_the_signal_stays_under_the_knee() {
        let mut state = dot_state();
        clip_into(&state.diode_meter, 0.2);
        assert_eq!(draw_dot(&mut state, 0.0), resting());
    }

    #[test]
    fn diode_dot_is_full_when_the_stage_clips_hard() {
        let mut state = dot_state();
        // A sine at eight times the ceiling loses well over 6 dB.
        clip_into(&state.diode_meter, 8.0 * 0.9661);
        assert_eq!(draw_dot(&mut state, 0.0), super::DANGER_RED);
    }

    #[test]
    fn diode_dot_falls_back_within_a_second() {
        let mut state = dot_state();
        clip_into(&state.diode_meter, 8.0 * 0.9661);
        assert_eq!(draw_dot(&mut state, 0.0), super::DANGER_RED);
        // No more reduction: the dot dims frame by frame, steadily, and is
        // back at rest within a second.
        let mut previous = super::DANGER_RED.r();
        let mut at_rest = None;
        for frame in 1..=60 {
            let time = f64::from(frame) / 60.0;
            let colour = draw_dot(&mut state, time);
            assert!(colour.r() <= previous, "brightened at {time:.3} s");
            previous = colour.r();
            if colour == resting() && at_rest.is_none() {
                at_rest = Some(time);
            }
        }
        let at_rest = at_rest.expect("back at rest within a second");
        assert!(at_rest > 0.1, "dropped to rest at once ({at_rest:.3} s)");
    }

    /// IDs of the parameters the editor draws a widget for, rendering one
    /// frame of the real editor UI headlessly with `params`.
    fn drawn_parameter_ids(params: &crate::params::CorrosionParams) -> Vec<String> {
        use nih_plug::prelude::Params;
        super::DRAWN_PARAMS.with(|drawn| drawn.borrow_mut().clear());
        let gui = NullGui;
        let setter = nih_plug::prelude::ParamSetter::new(&gui);
        let mut state =
            super::EditorUiState::new(2, (super::BASE_EDITOR_WIDTH, super::BASE_EDITOR_HEIGHT));
        let ctx = crate::gui::editor::editor_test_context();
        let input = nih_plug_egui::egui::RawInput {
            screen_rect: Some(nih_plug_egui::egui::Rect::from_min_size(
                nih_plug_egui::egui::Pos2::ZERO,
                nih_plug_egui::egui::vec2(super::editor_width(1.0), super::editor_height(1.0)),
            )),
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            nih_plug_egui::egui::CentralPanel::default().show(ctx, |ui| {
                super::render_ui(ui, params, &setter, &mut state, 1.0);
            });
        });
        let drawn = super::DRAWN_PARAMS.with(|drawn| drawn.borrow().clone());
        params
            .param_map()
            .into_iter()
            .filter(|(_, ptr, _)| drawn.contains(ptr))
            .map(|(id, _, _)| id)
            .collect()
    }

    // --- Inline help (`add-parameter-tooltips`) ---

    /// Every editor configuration whose panels differ: each exciter, object
    /// and Space mode.
    fn panel_variants() -> Vec<crate::params::CorrosionParams> {
        use crate::params::{exciter_param, object_param};
        let mut variants = Vec::new();
        for exciter in 1..=16 {
            variants.push(crate::params::CorrosionParams {
                exciter: exciter_param(exciter),
                ..Default::default()
            });
        }
        for object in 0..9 {
            variants.push(crate::params::CorrosionParams {
                object: object_param(object),
                ..Default::default()
            });
        }
        for mode in 0..4 {
            variants.push(crate::params::CorrosionParams {
                space_mode: nih_plug::prelude::IntParam::new(
                    "Space Mode",
                    mode,
                    nih_plug::prelude::IntRange::Linear { min: 0, max: 3 },
                ),
                ..Default::default()
            });
        }
        variants
    }

    /// Sentences in `text`: terminators followed by a space, plus the last.
    fn sentence_count(text: &str) -> usize {
        let inner = text
            .trim()
            .matches(". ")
            .chain(text.trim().matches("! "))
            .chain(text.trim().matches("? "))
            .count();
        inner + 1
    }

    /// Spec "Help coverage check": every control drawn for every exciter,
    /// object and Space mode has help of one or two sentences, short enough
    /// for a tooltip.
    #[test]
    fn every_drawn_control_has_help() {
        use nih_plug::prelude::Params;
        let mut failures = std::collections::BTreeSet::new();
        for params in panel_variants() {
            super::DRAWN_HELP.with(|help| help.borrow_mut().clear());
            let drawn = drawn_parameter_ids(&params);
            let help = super::DRAWN_HELP.with(|help| help.borrow().clone());
            let exciter = params.exciter.value();
            let object = params.object.value();
            for (id, ptr, _) in params.param_map() {
                if !drawn.contains(&id) {
                    continue;
                }
                let context = format!("{id} (exciter {exciter}, object {object})");
                match help.get(&ptr) {
                    None => {
                        failures.insert(format!("{context}: no help"));
                    }
                    Some(text) if text.trim().is_empty() => {
                        failures.insert(format!("{context}: empty help"));
                    }
                    Some(text) if sentence_count(text) > 2 => {
                        failures.insert(format!("{context}: more than two sentences: {text}"));
                    }
                    Some(text) if text.chars().count() > 200 => {
                        failures.insert(format!(
                            "{context}: {} characters: {text}",
                            text.chars().count()
                        ));
                    }
                    Some(_) => {}
                }
            }
        }
        assert!(
            failures.is_empty(),
            "{} problems:\n{}",
            failures.len(),
            failures.into_iter().collect::<Vec<_>>().join("\n")
        );
    }

    /// `FIXED_CONTROLS` (`add-user-guide`) matches the editor: for every
    /// exciter, object and Space mode, each drawn control that isn't one of
    /// the model's slots has an entry shown in that configuration, drawn
    /// with that entry's help, and every entry shown there is drawn.
    #[test]
    fn fixed_controls_match_the_editor() {
        use super::{fixed_control_shown, help_for, FIXED_CONTROLS};
        use crate::params::{ExciterType, Object};
        use nih_plug::prelude::{Param, Params};
        let mut failures = std::collections::BTreeSet::new();
        for params in panel_variants() {
            super::DRAWN_HELP.with(|help| help.borrow_mut().clear());
            let drawn = drawn_parameter_ids(&params);
            let help = super::DRAWN_HELP.with(|help| help.borrow().clone());
            let exciter = ExciterType::from_int(params.exciter.value());
            let object = Object::from_int(params.object.value());
            let space = params.space_mode.value();
            let context = format!("{} / {} / space {space}", exciter.name(), object.name());
            let slots: Vec<_> = super::exciter_panel(exciter)
                .controls
                .iter()
                .map(|spec| super::exciter_param_ref(&params, spec.id).as_ptr())
                .chain(
                    super::resonator_panel(object)
                        .controls
                        .iter()
                        .map(|spec| super::resonator_param_ref(&params, spec.id).as_ptr()),
                )
                .collect();
            for (id, ptr, _) in params.param_map() {
                let entries: Vec<_> = FIXED_CONTROLS
                    .iter()
                    .filter(|c| c.id == id && fixed_control_shown(c, exciter, space))
                    .collect();
                let is_drawn = drawn.contains(&id);
                if slots.contains(&ptr) {
                    if !entries.is_empty() {
                        failures.insert(format!("{context}: {id} is a slot and a fixed control"));
                    }
                    continue;
                }
                match (is_drawn, entries.is_empty()) {
                    (true, true) => {
                        failures.insert(format!("{context}: {id} drawn, not in FIXED_CONTROLS"));
                    }
                    (false, false) => {
                        failures.insert(format!("{context}: {id} in FIXED_CONTROLS, not drawn"));
                    }
                    (true, false) => {
                        let text = help.get(&ptr).cloned().unwrap_or_default();
                        // A selector shows the help for its selected option.
                        let options: Vec<&str> = super::selector_items(&id)
                            .into_iter()
                            .map(|(_, name)| name)
                            .collect();
                        let matches = |label: &str| {
                            help_for(label) == text
                                || options
                                    .iter()
                                    .any(|o| super::selector_help(label, o) == text)
                        };
                        if !entries.iter().any(|c| matches(c.label)) {
                            failures.insert(format!(
                                "{context}: {id} drawn with help {text:?}, which no entry's label gives"
                            ));
                        }
                    }
                    (false, true) => {}
                }
            }
        }
        assert!(
            failures.is_empty(),
            "{} problems:\n{}",
            failures.len(),
            failures.into_iter().collect::<Vec<_>>().join("\n")
        );
    }

    /// Every exciter and object slot spec carries help, including models a
    /// render might not reach.
    #[test]
    fn every_slot_spec_has_help() {
        use crate::params::{ExciterType, Object};
        let mut missing = Vec::new();
        for exciter in 1..=16 {
            let exciter = ExciterType::from_int(exciter);
            for spec in super::exciter_panel(exciter).controls {
                if super::help_for(spec.label).trim().is_empty() {
                    missing.push(format!("{} / {}", exciter.name(), spec.label));
                }
            }
        }
        for object in 0..9 {
            let object = Object::from_int(object);
            for spec in super::resonator_panel(object).controls {
                if super::help_for(spec.label).trim().is_empty() {
                    missing.push(format!("{} / {}", object.name(), spec.label));
                }
            }
        }
        assert!(missing.is_empty(), "no help: {missing:?}");
    }

    /// Renders the default editor at 100 % for `frames` frames, the pointer
    /// at `pointer`, 0.1 s apart, and returns every text shape's string from
    /// the last frame (tooltips included).
    fn texts_with_pointer_at(
        params: &crate::params::CorrosionParams,
        pointer: Option<nih_plug_egui::egui::Pos2>,
    ) -> Vec<String> {
        text_rects_with_pointer_at(params, pointer)
            .into_iter()
            .map(|(text, _)| text)
            .collect()
    }

    /// Like `texts_with_pointer_at`, with each text's screen rect.
    fn text_rects_with_pointer_at(
        params: &crate::params::CorrosionParams,
        pointer: Option<nih_plug_egui::egui::Pos2>,
    ) -> Vec<(String, nih_plug_egui::egui::Rect)> {
        use nih_plug_egui::egui;
        let gui = NullGui;
        let setter = nih_plug::prelude::ParamSetter::new(&gui);
        let mut state =
            super::EditorUiState::new(2, (super::BASE_EDITOR_WIDTH, super::BASE_EDITOR_HEIGHT));
        let ctx = crate::gui::editor::editor_test_context();
        super::apply_editor_style(&ctx, 1.0);
        let mut texts = Vec::new();
        for frame in 0..12 {
            let mut events = Vec::new();
            if let Some(pos) = pointer {
                events.push(egui::Event::PointerMoved(pos));
            }
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(super::editor_width(1.0), super::editor_height(1.0)),
                )),
                time: Some(frame as f64 * 0.1),
                events,
                ..Default::default()
            };
            let output = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    super::render_ui(ui, params, &setter, &mut state, 1.0);
                });
            });
            texts = output
                .shapes
                .iter()
                .filter_map(|clipped| match &clipped.shape {
                    egui::Shape::Text(text) => Some((
                        text.galley.job.text.clone(),
                        text.galley.rect.translate(text.pos.to_vec2()),
                    )),
                    _ => None,
                })
                .collect();
        }
        texts
    }

    /// The badge and widget rects of the Cutoff knob, and its help text.
    fn cutoff_badge(
        params: &crate::params::CorrosionParams,
    ) -> (nih_plug_egui::egui::Rect, nih_plug_egui::egui::Rect, String) {
        use nih_plug::prelude::Param;
        let _ = texts_with_pointer_at(params, None);
        let ptr = params.filter_cutoff.as_ptr();
        let (badge, widget) = super::DRAWN_BADGES
            .with(|badges| badges.borrow().get(&ptr).copied())
            .expect("the Cutoff knob draws a help badge");
        let help = super::DRAWN_HELP
            .with(|help| help.borrow().get(&ptr).cloned())
            .expect("the Cutoff knob has help");
        (badge, widget, help)
    }

    /// Spec "Hovering the badge shows help".
    #[test]
    fn hovering_the_badge_shows_help() {
        let params = crate::params::CorrosionParams::default();
        let (badge, _, help) = cutoff_badge(&params);
        let texts = texts_with_pointer_at(&params, Some(badge.center()));
        assert!(
            texts.iter().any(|t| t.contains(&help)),
            "no tooltip with {help:?}"
        );
    }

    /// The header's Output, Width and Body faders have room: each label and
    /// its badge fit over its own fader, the faders don't touch, they sit
    /// inside the window, and their tracks are tall enough to set by hand.
    #[test]
    fn header_faders_have_room() {
        use nih_plug::prelude::Param;
        let params = crate::params::CorrosionParams::default();
        let _ = texts_with_pointer_at(&params, None);
        let rects: Vec<_> = [
            params.output.as_ptr(),
            params.width.as_ptr(),
            params.body.as_ptr(),
        ]
        .iter()
        .map(|ptr| {
            super::DRAWN_BADGES
                .with(|badges| badges.borrow().get(ptr).copied())
                .expect("header fader draws a help badge")
        })
        .collect();
        for (badge, fader) in &rects {
            assert!(
                badge.max.x <= fader.max.x && badge.min.x >= fader.min.x,
                "badge {badge:?} outside its fader {fader:?}"
            );
            assert!(
                fader.height() >= 75.0,
                "fader only {} px tall",
                fader.height()
            );
            assert!(
                fader.max.x <= super::editor_width(1.0),
                "fader {fader:?} past the window"
            );
        }
        for pair in rects.windows(2) {
            assert!(
                pair[0].1.max.x < pair[1].1.min.x,
                "faders touch: {:?} {:?}",
                pair[0].1,
                pair[1].1
            );
        }
    }

    /// The brand text ends clear of the preset bank's panel, which starts a
    /// few pixels left of its first control ("User").
    #[test]
    fn brand_text_clears_the_preset_bank() {
        let params = crate::params::CorrosionParams::default();
        let texts = text_rects_with_pointer_at(&params, None);
        let rect = |name: &str| {
            texts
                .iter()
                .find(|(t, _)| t == name)
                .map(|(_, r)| *r)
                .unwrap_or_else(|| panic!("no {name:?} drawn"))
        };
        let brand = rect("INDUSTRIAL RESONATOR");
        let user = rect("User");
        assert!(
            brand.max.x + 12.0 <= user.min.x,
            "brand text ends at {}, preset bank's User at {}",
            brand.max.x,
            user.min.x
        );
    }

    /// The help opens above its badge, so the pointer resting on the badge
    /// doesn't cover it.
    #[test]
    fn help_opens_above_the_badge() {
        let params = crate::params::CorrosionParams::default();
        let (badge, _, help) = cutoff_badge(&params);
        let texts = text_rects_with_pointer_at(&params, Some(badge.center()));
        let (_, rect) = texts
            .iter()
            .find(|(text, _)| text.contains(&help))
            .expect("the help tooltip is shown");
        assert!(
            rect.bottom() <= badge.top(),
            "help at {rect:?}, badge at {badge:?}"
        );
    }

    /// Spec "Hovering the control does not show help".
    #[test]
    fn hovering_the_knob_shows_no_help() {
        let params = crate::params::CorrosionParams::default();
        let (badge, widget, help) = cutoff_badge(&params);
        // The knob's centre, well away from the badge under its label.
        let knob =
            nih_plug_egui::egui::pos2(widget.center().x, widget.min.y + widget.width() * 0.3);
        assert!(!badge.contains(knob));
        let texts = texts_with_pointer_at(&params, Some(knob));
        assert!(
            !texts.iter().any(|t| t.contains(&help)),
            "the knob body opened the help tooltip"
        );
    }

    /// Help text each drawn parameter got in one frame of the editor
    /// rendered with `params`.
    fn drawn_help(
        params: &crate::params::CorrosionParams,
    ) -> std::collections::HashMap<nih_plug::prelude::ParamPtr, String> {
        super::DRAWN_HELP.with(|help| help.borrow_mut().clear());
        let _ = drawn_parameter_ids(params);
        super::DRAWN_HELP.with(|help| help.borrow().clone())
    }

    /// Spec "Help changes with the exciter": each exciter control's tooltip
    /// is the help for that control as the selected exciter uses it, and two
    /// models with different controls show different help.
    #[test]
    fn help_follows_the_selected_exciter() {
        use crate::params::{exciter_param, ExciterType};
        use nih_plug::prelude::Param;
        let mut panels = Vec::new();
        for value in 1..=16 {
            let params = crate::params::CorrosionParams {
                exciter: exciter_param(value),
                ..Default::default()
            };
            let help = drawn_help(&params);
            let exciter = ExciterType::from_int(value);
            let mut texts = Vec::new();
            for spec in super::exciter_panel(exciter).controls {
                let ptr = super::exciter_param_ref(&params, spec.id).as_ptr();
                let expected = super::help_for(spec.label);
                assert_eq!(
                    help.get(&ptr).map(String::as_str),
                    Some(expected),
                    "{} / {}",
                    exciter.name(),
                    spec.label
                );
                texts.push(expected);
            }
            panels.push((exciter.name(), texts));
        }
        let panel = |name: &str| {
            &panels
                .iter()
                .find(|(n, _)| *n == name)
                .unwrap_or_else(|| panic!("no exciter named {name}"))
                .1
        };
        assert_ne!(
            panel("Hand Strike"),
            panel("Bow"),
            "Hand Strike and Bow show the same help"
        );
    }

    /// Spec "Help changes with the object": the same for the object panel.
    #[test]
    fn help_follows_the_selected_object() {
        use crate::params::{object_param, Object};
        use nih_plug::prelude::Param;
        let mut panels = Vec::new();
        for value in 0..9 {
            let params = crate::params::CorrosionParams {
                object: object_param(value),
                ..Default::default()
            };
            let help = drawn_help(&params);
            let object = Object::from_int(value);
            let mut texts = Vec::new();
            for spec in super::resonator_panel(object).controls {
                let ptr = super::resonator_param_ref(&params, spec.id).as_ptr();
                let expected = super::help_for(spec.label);
                assert_eq!(
                    help.get(&ptr).map(String::as_str),
                    Some(expected),
                    "{} / {}",
                    object.name(),
                    spec.label
                );
                texts.push(expected);
            }
            panels.push(texts);
        }
        for (i, a) in panels.iter().enumerate() {
            for b in &panels[i + 1..] {
                assert_ne!(a, b, "two objects show the same slot help");
            }
        }
    }

    /// Spec "Selector help describes the selection": each selector's
    /// tooltip describes the option it shows, so every option of a selector
    /// has its own text, and exciter and object options use their panel's
    /// description.
    #[test]
    fn selector_help_describes_the_selection() {
        use crate::params::{
            exciter_param, limiter_mode_param, object_param, play_mode_param, quality_mode_param,
            ExciterType, Object,
        };
        use nih_plug::prelude::{IntParam, IntRange, Param};
        type Edit = fn(&mut crate::params::CorrosionParams, i32);
        type Ptr = fn(&crate::params::CorrosionParams) -> nih_plug::prelude::ParamPtr;
        let selectors: [(&str, std::ops::RangeInclusive<i32>, Edit, Ptr); 6] = [
            (
                "Model Type",
                1..=16,
                |p, v| p.exciter = exciter_param(v),
                |p| p.exciter.as_ptr(),
            ),
            (
                "Material",
                0..=8,
                |p, v| p.object = object_param(v),
                |p| p.object.as_ptr(),
            ),
            (
                "MODE",
                0..=3,
                |p, v| p.quality_mode = quality_mode_param(v),
                |p| p.quality_mode.as_ptr(),
            ),
            (
                "NOTE MODE",
                0..=2,
                |p, v| p.play_mode = play_mode_param(v),
                |p| p.play_mode.as_ptr(),
            ),
            (
                "LIMITER",
                0..=1,
                |p, v| p.limiter_mode = limiter_mode_param(v),
                |p| p.limiter_mode.as_ptr(),
            ),
            (
                "Loop",
                0..=2,
                |p, v| {
                    // Loop is drawn only for friction exciters (the MSEG panel).
                    let bow = (1..=16)
                        .find(|&e| ExciterType::from_int(e).name() == "Bow")
                        .expect("a Bow exciter");
                    p.exciter = exciter_param(bow);
                    p.loop_mode = IntParam::new("Loop Mode", v, IntRange::Linear { min: 0, max: 2 })
                },
                |p| p.loop_mode.as_ptr(),
            ),
        ];
        for (label, values, edit, ptr) in selectors {
            let mut seen = std::collections::BTreeMap::new();
            for value in values {
                let mut params = crate::params::CorrosionParams::default();
                edit(&mut params, value);
                let help = drawn_help(&params)
                    .get(&ptr(&params))
                    .cloned()
                    .unwrap_or_default();
                assert!(!help.is_empty(), "{label} = {value}: no help");
                match label {
                    "Model Type" => assert_eq!(
                        help,
                        super::exciter_panel(ExciterType::from_int(value)).description,
                        "{label} = {value}"
                    ),
                    "Material" => assert_eq!(
                        help,
                        super::resonator_panel(Object::from_int(value)).description,
                        "{label} = {value}"
                    ),
                    _ => {}
                }
                if let Some(other) = seen.insert(help.clone(), value) {
                    panic!("{label}: options {other} and {value} share the help {help:?}");
                }
            }
        }
    }

    /// Slot labels that more than one model uses, checked by hand to mean
    /// the same thing in each (help is looked up by label, so a shared
    /// label shares its tooltip).
    const SHARED_SLOT_LABELS: &[&str] = &["Mallet Mass"];

    /// Help is keyed by label, so two models that reuse a label with a
    /// different meaning would silently show the wrong tooltip. Every slot
    /// label shared between models has to be listed in `SHARED_SLOT_LABELS`
    /// after checking that it means the same thing.
    #[test]
    fn shared_slot_labels_are_reviewed() {
        use crate::params::{ExciterType, Object};
        let mut users: std::collections::BTreeMap<String, Vec<String>> = Default::default();
        for exciter in 1..=16 {
            let exciter = ExciterType::from_int(exciter);
            for spec in super::exciter_panel(exciter).controls {
                users
                    .entry(spec.label.to_ascii_lowercase())
                    .or_default()
                    .push(exciter.name().to_string());
            }
        }
        for object in 0..9 {
            let object = Object::from_int(object);
            for spec in super::resonator_panel(object).controls {
                users
                    .entry(spec.label.to_ascii_lowercase())
                    .or_default()
                    .push(object.name().to_string());
            }
        }
        let reviewed: Vec<String> = SHARED_SLOT_LABELS
            .iter()
            .map(|l| l.to_ascii_lowercase())
            .collect();
        let unreviewed: Vec<String> = users
            .iter()
            .filter(|(label, models)| models.len() > 1 && !reviewed.contains(label))
            .map(|(label, models)| format!("{label:?} in {}", models.join(", ")))
            .collect();
        assert!(
            unreviewed.is_empty(),
            "slot labels shared between models; give each its own label or, if it \
             means the same in both, add it to SHARED_SLOT_LABELS: {unreviewed:?}"
        );
        for label in &reviewed {
            assert!(
                users.get(label).is_some_and(|m| m.len() > 1),
                "{label:?} is in SHARED_SLOT_LABELS but no longer shared"
            );
        }
    }

    /// The Cutoff knob's help badge side, with the editor laid out at
    /// `scale` in a window that fits it.
    fn cutoff_badge_side(scale: f32) -> f32 {
        use nih_plug::prelude::Param;
        let params = crate::params::CorrosionParams::default();
        let window = (super::editor_width(scale), super::editor_height(scale));
        let _ = rendered_right_edge(&params, scale, window);
        let ptr = params.filter_cutoff.as_ptr();
        let (badge, _) = super::DRAWN_BADGES
            .with(|badges| badges.borrow().get(&ptr).copied())
            .expect("the Cutoff knob draws a help badge");
        assert!(
            (badge.width() - badge.height()).abs() < 1e-3,
            "badge isn't square"
        );
        badge.width()
    }

    /// Spec "Badge scales with the UI": the badge's size is proportional to
    /// the UI scale (the content-fits-the-window part of the scenario is
    /// `editor_content_fits_the_window_width`).
    #[test]
    fn badge_scales_with_the_ui() {
        let base = cutoff_badge_side(1.0);
        assert!(base > 4.0, "badge is {base} points at 100 %");
        for scale in [0.5, 0.75, 1.5, 2.0] {
            let side = cutoff_badge_side(scale);
            let ratio = side / base;
            assert!(
                (ratio - scale).abs() < 0.02 * scale,
                "at {scale}× the badge is {side:.2} points ({ratio:.3}× the 100 % size)"
            );
        }
    }

    /// Every parameter the editor draws for some exciter, object and space
    /// mode (their panels differ).
    fn all_drawn_parameter_ids() -> std::collections::BTreeSet<String> {
        use crate::params::{exciter_param, object_param};
        let mut ids = std::collections::BTreeSet::new();
        let mut render = |edit: &dyn Fn(&mut crate::params::CorrosionParams)| {
            let mut params = crate::params::CorrosionParams::default();
            edit(&mut params);
            ids.extend(drawn_parameter_ids(&params));
        };
        for exciter in 1..=16 {
            render(&|p| p.exciter = exciter_param(exciter));
        }
        for object in 0..9 {
            render(&|p| p.object = object_param(object));
        }
        for mode in 0..4 {
            render(&|p| {
                p.space_mode = nih_plug::prelude::IntParam::new(
                    "Space Mode",
                    mode,
                    nih_plug::prelude::IntRange::Linear { min: 0, max: 3 },
                )
            });
        }
        ids
    }

    /// Height of the editor's content for `params` at 100 % scale, from a
    /// headless render.
    fn rendered_content_height(params: &crate::params::CorrosionParams) -> f32 {
        let gui = NullGui;
        let setter = nih_plug::prelude::ParamSetter::new(&gui);
        let mut state =
            super::EditorUiState::new(2, (super::BASE_EDITOR_WIDTH, super::BASE_EDITOR_HEIGHT));
        let ctx = crate::gui::editor::editor_test_context();
        super::apply_editor_style(&ctx, 1.0);
        let input = nih_plug_egui::egui::RawInput {
            screen_rect: Some(nih_plug_egui::egui::Rect::from_min_size(
                nih_plug_egui::egui::Pos2::ZERO,
                nih_plug_egui::egui::vec2(super::editor_width(1.0), super::editor_height(1.0)),
            )),
            ..Default::default()
        };
        let mut height = 0.0;
        let _ = ctx.run(input, |ctx| {
            nih_plug_egui::egui::CentralPanel::default().show(ctx, |ui| {
                super::render_ui(ui, params, &setter, &mut state, 1.0);
                height = ui.min_rect().height();
            });
        });
        height
    }

    /// Bottom of the web page body (`render_page_body`) for `params` in a
    /// screen `screen_height` points tall, at 100 % scale.
    fn page_body_bottom(params: &crate::params::CorrosionParams, screen_height: f32) -> f32 {
        let gui = NullGui;
        let setter = nih_plug::prelude::ParamSetter::new(&gui);
        let mut state =
            super::EditorUiState::new(2, (super::BASE_EDITOR_WIDTH, super::BASE_EDITOR_HEIGHT));
        let ctx = crate::gui::editor::editor_test_context();
        super::apply_editor_style(&ctx, 1.0);
        let mut bottom = 0.0;
        // Two frames: egui settles some sizes on the second.
        for _ in 0..2 {
            let input = nih_plug_egui::egui::RawInput {
                screen_rect: Some(nih_plug_egui::egui::Rect::from_min_size(
                    nih_plug_egui::egui::Pos2::ZERO,
                    nih_plug_egui::egui::vec2(super::editor_width(1.0), screen_height),
                )),
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                nih_plug_egui::egui::CentralPanel::default().show(ctx, |ui| {
                    super::render_page_body(ui, params, &setter, &mut state, 1.0);
                    bottom = ui.cursor().top();
                });
            });
        }
        bottom
    }

    /// The web editor fills the page's width at any UI Scale.
    #[test]
    fn web_page_fills_the_width() {
        assert_eq!(super::page_scale(1080.0), 1.0);
        assert_eq!(super::page_scale(1920.0), 1920.0 / 1080.0);
        assert_eq!(super::page_scale(540.0), 0.5);
        assert_eq!(super::page_scale(100.0), 0.25);
        assert_eq!(super::page_scale(0.0), 1.0);
    }

    /// The web page sizes the canvas to the editor's content, so the
    /// content's height must not depend on the canvas height (no feedback
    /// loop), and it must hold every panel and the keyboard strip.
    #[test]
    fn web_page_body_height_is_independent_of_the_canvas() {
        let tonal = crate::params::CorrosionParams::default();
        let kit = crate::params::CorrosionParams {
            play_mode: nih_plug::prelude::IntParam::new(
                "Note Mode",
                super::PlayMode::Kit as i32,
                nih_plug::prelude::IntRange::Linear { min: 0, max: 2 },
            ),
            ..Default::default()
        };
        for params in [&tonal, &kit] {
            let short = page_body_bottom(params, 600.0);
            let tall = page_body_bottom(params, 2400.0);
            assert!(
                (short - tall).abs() < 0.5,
                "page height follows the canvas: {short} vs {tall}"
            );
            let strip = super::KEYBOARD_STRIP_BASE_HEIGHT + super::KEYBOARD_STRIP_BASE_GAP;
            assert!(
                short >= rendered_content_height(params) + strip,
                "page {short} is shorter than its panels and strip"
            );
        }
        assert!(page_body_bottom(&kit, 900.0) > page_body_bottom(&tonal, 900.0));
    }

    #[test]
    #[ignore]
    fn print_editor_content_height() {
        use crate::params::{exciter_param, object_param};
        for exciter in 1..=16 {
            for object in 0..9 {
                let params = crate::params::CorrosionParams {
                    exciter: exciter_param(exciter),
                    object: object_param(object),
                    space_mode: nih_plug::prelude::IntParam::new(
                        "Space Mode",
                        3,
                        nih_plug::prelude::IntRange::Linear { min: 0, max: 3 },
                    ),
                    ..Default::default()
                };
                println!(
                    "HEIGHT {exciter} {object}: {:.0}",
                    rendered_content_height(&params)
                );
            }
        }
    }

    #[test]
    fn saved_preset_appears_without_reopening() {
        let dir = std::env::temp_dir().join(format!(
            "corrosion-editor-save-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mut state =
            super::EditorUiState::new(2, (super::BASE_EDITOR_WIDTH, super::BASE_EDITOR_HEIGHT));
        state.user_preset_dir = Some(dir.clone());
        state.refresh_user_presets();
        let factory = state.factory_presets.len();
        let params = crate::params::CorrosionParams::default();

        state.save_name = "My Grind".to_string();
        state.save(&params, false);
        assert_eq!(state.preset_count(), factory + 1);
        assert_eq!(state.preset_name(factory), "My Grind");
        assert_eq!(state.selected_preset, factory, "the new preset is selected");
        assert_eq!(state.save_message.as_ref().map(|m| m.1), Some(false));

        // Saving the same name asks first, and Cancel keeps one file.
        state.save(&params, false);
        assert!(state.confirm_overwrite);
        assert_eq!(state.preset_count(), factory + 1);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn randomize_sets_only_its_seven_parameters() {
        use nih_plug::prelude::{Param, Params};
        let params = crate::params::CorrosionParams::default();
        let mut noise = crate::dsp::utils::noise::Noise::new(5);
        let patch =
            crate::randomizer::randomize(crate::randomizer::RandomizerMode::Full, &mut noise);
        let ptrs: Vec<_> = super::randomizer_assignments(&params, &patch)
            .iter()
            .map(|(param, _)| param.as_ptr())
            .collect();
        let mut ids: Vec<String> = params
            .param_map()
            .into_iter()
            .filter(|(_, ptr, _)| ptrs.contains(ptr))
            .map(|(id, _, _)| id)
            .collect();
        ids.sort();
        assert_eq!(
            ids,
            ["body", "damage", "drive", "output", "rust", "size", "width"]
        );
    }

    #[test]
    fn sync_fader_shows_the_parameter_text() {
        use crate::params::sync_rate_param;
        for (value, text) in [(0.0, "Off"), (0.3, "1/8"), (1.0, "2/1")] {
            let param = sync_rate_param(value);
            assert_eq!(
                super::fader_value_text(&param, 0.0, 1.0, super::FaderText::Param),
                text
            );
        }
    }

    #[test]
    fn editor_covers_every_parameter() {
        // `h05-expose-missing-gui-controls`: every parameter is either drawn
        // by the editor or listed, with a reason, as host-only.
        use nih_plug::prelude::Params;
        let drawn = all_drawn_parameter_ids();
        let host_only: Vec<&str> = super::HOST_ONLY_PARAMS.iter().map(|(id, _)| *id).collect();
        let missing: Vec<String> = crate::params::CorrosionParams::default()
            .param_map()
            .into_iter()
            .map(|(id, _, _)| id)
            .filter(|id| !drawn.contains(id) && !host_only.contains(&id.as_str()))
            .collect();
        assert!(
            missing.is_empty(),
            "no editor control and not host-only: {missing:?}"
        );
        let both: Vec<&str> = host_only
            .iter()
            .copied()
            .filter(|id| drawn.contains(*id))
            .collect();
        assert!(both.is_empty(), "drawn but listed as host-only: {both:?}");
    }

    use super::{
        exciter_panel, knob_drag_value, load_factory_presets, persist_editor_size, resonator_panel,
        scaled_editor_size, ui_scale_factor,
    };
    use crate::params::{exciter_model_items, ExciterType, Object};
    use nih_plug_egui::EguiState;

    #[test]
    fn ui_scale_resizes_window_from_base_dimensions() {
        // 768 of panels plus the 72-point keyboard strip (`add-editor-keyboard`).
        assert_eq!(scaled_editor_size(ui_scale_factor(0)), (540, 420));
        assert_eq!(scaled_editor_size(ui_scale_factor(1)), (810, 630));
        assert_eq!(scaled_editor_size(ui_scale_factor(2)), (1080, 840));
        assert_eq!(scaled_editor_size(ui_scale_factor(3)), (1350, 1050));
        assert_eq!(scaled_editor_size(ui_scale_factor(4)), (1620, 1260));
    }

    /// UI Scale steps by 5 % from 50 to 150 % (maintainer, 2026-11-13).
    /// The original five sizes keep indices 0–4, 80–95 % keep 5–8, and the
    /// rest take 9–20, so saved projects and presets keep their scale; the
    /// menu lists every choice in size order, and the host shows each one's
    /// percentage.
    #[test]
    fn ui_scale_steps_by_five_percent() {
        use nih_plug::prelude::Param;
        assert_eq!(scaled_editor_size(ui_scale_factor(5)), (864, 672));
        assert_eq!(scaled_editor_size(ui_scale_factor(8)), (1026, 798));

        let percents: Vec<u32> = crate::params::UI_SCALE_CHOICES
            .iter()
            .map(|(_, _, factor)| (factor * 100.0).round() as u32)
            .collect();
        assert_eq!(percents, (50..=150).step_by(5).collect::<Vec<_>>());

        // Indices stored by earlier versions keep their size.
        for (index, percent) in [
            (0, 50),
            (1, 75),
            (2, 100),
            (3, 125),
            (4, 150),
            (5, 80),
            (6, 85),
            (7, 90),
            (8, 95),
        ] {
            assert_eq!(
                (ui_scale_factor(index) * 100.0).round() as u32,
                percent,
                "index {index}"
            );
        }
        let mut indices: Vec<i32> = crate::params::UI_SCALE_CHOICES
            .iter()
            .map(|c| c.0)
            .collect();
        indices.sort();
        assert_eq!(
            indices,
            (0..=20).collect::<Vec<_>>(),
            "each index once, no gaps"
        );

        for (index, name, factor) in crate::params::UI_SCALE_CHOICES {
            assert_eq!(name, format!("{}%", (factor * 100.0).round() as u32));
            assert_eq!(ui_scale_factor(index), factor, "{name}");
            let param = crate::params::ui_scale_param(index);
            assert_eq!(param.value(), index, "{name} is kept, not clamped");
            assert_eq!(
                param.normalized_value_to_string(param.unmodulated_normalized_value(), false),
                name
            );
            assert_eq!(
                param
                    .string_to_normalized_value(name)
                    .map(|n| param.preview_plain(n)),
                Some(index)
            );
        }
    }

    #[test]
    fn ui_scale_persists_host_facing_editor_size() {
        let editor_state = EguiState::from_size(1080, 840);

        persist_editor_size(&editor_state, scaled_editor_size(ui_scale_factor(1)));

        assert_eq!(editor_state.size(), (810, 630));
    }

    #[test]
    fn exciter_panel_resolves_algorithm_specific_control_counts() {
        assert_eq!(exciter_panel(ExciterType::HandStrike).controls.len(), 4);
        assert_eq!(exciter_panel(ExciterType::HardMallet).controls.len(), 3);
        assert_eq!(exciter_panel(ExciterType::MetalChain).controls.len(), 5);
        assert_eq!(exciter_panel(ExciterType::Bow).controls.len(), 4);
    }

    #[test]
    fn exciter_dropdown_items_are_spec_models_not_categories() {
        let names: Vec<_> = exciter_model_items()
            .iter()
            .map(|(_, name)| *name)
            .collect();

        assert_eq!(names[0], "Hand Strike");
        assert!(names.contains(&"Bow"));
        assert!(!names.contains(&"Hit"));
        assert!(!names.contains(&"Scrape"));
        assert!(!names.contains(&"Other"));
        for (value, name) in exciter_model_items() {
            assert_eq!(ExciterType::from_int(*value).name(), *name);
        }
    }

    #[test]
    fn resonator_panel_resolves_object_specific_control_counts() {
        assert_eq!(resonator_panel(Object::Pipe).controls.len(), 3);
        assert_eq!(resonator_panel(Object::Tank).controls.len(), 4);
        assert_eq!(resonator_panel(Object::IndustrialCog).controls.len(), 3);
    }

    /// The ID of the parameter `param` points at in `params`.
    fn param_id(params: &super::CorrosionParams, param: &super::FloatParam) -> String {
        use nih_plug::prelude::{ParamPtr, Params};
        params
            .param_map()
            .into_iter()
            .find(|(_, ptr, _)| matches!(ptr, ParamPtr::FloatParam(p) if std::ptr::eq(*p, param)))
            .map(|(id, _, _)| id)
            .expect("panel parameter is in the parameter map")
    }

    #[test]
    fn experimental_generator_varies_what_the_panels_show() {
        // The generator (no GUI) keeps its own lists of exciter slot and
        // object character parameters; they must be the panels' controls.
        use super::{exciter_param_ref, resonator_param_ref, CorrosionParams};
        use crate::presets::factory::{exciter_slot_ids, object_character_ids};
        let params = CorrosionParams::default();
        for exciter in 1..=16 {
            let panel: Vec<String> = exciter_panel(ExciterType::from_int(exciter))
                .controls
                .iter()
                .map(|c| param_id(&params, exciter_param_ref(&params, c.id)))
                .collect();
            assert_eq!(exciter_slot_ids(exciter), panel, "exciter {exciter}");
        }
        for object in 0..9 {
            let object = Object::from_int(object);
            let panel: Vec<String> = resonator_panel(object)
                .controls
                .iter()
                .map(|c| param_id(&params, resonator_param_ref(&params, c.id)))
                .filter(|id| id != "size" && id != "res_damping")
                .collect();
            assert_eq!(object_character_ids(object), panel, "{}", object.name());
        }
    }

    #[test]
    fn factory_preset_loader_finds_factory_bank() {
        // Every embedded preset file loads, in all its folders. The bank
        // itself (counts, grid) is checked by `presets::factory`'s tests.
        fn count(dir: &include_dir::Dir<'_>) -> usize {
            dir.files()
                .filter(|f| {
                    f.path()
                        .extension()
                        .is_some_and(|e| e == "corrosion-preset")
                })
                .count()
                + dir.dirs().map(count).sum::<usize>()
        }
        let presets = load_factory_presets();
        assert_eq!(presets.len(), count(&super::FACTORY_PRESETS_DIR));
        assert_eq!(presets.len(), 214);
    }

    /// An editor state whose user preset folder is a fresh temporary folder.
    fn state_with_user_dir(tag: &str) -> (super::EditorUiState, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!(
            "corrosion-editor-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let mut state =
            super::EditorUiState::new(2, (super::BASE_EDITOR_WIDTH, super::BASE_EDITOR_HEIGHT));
        state.user_preset_dir = Some(dir.clone());
        state.refresh_user_presets();
        (state, dir)
    }

    fn folder_names(nodes: &[super::MenuNode]) -> Vec<&str> {
        nodes
            .iter()
            .filter_map(|n| match n {
                super::MenuNode::Folder(name, _) => Some(name.as_str()),
                super::MenuNode::Preset(_) => None,
            })
            .collect()
    }

    fn submenu<'a>(nodes: &'a [super::MenuNode], name: &str) -> &'a [super::MenuNode] {
        nodes
            .iter()
            .find_map(|n| match n {
                super::MenuNode::Folder(n, children) if n == name => Some(children.as_slice()),
                _ => None,
            })
            .unwrap_or_else(|| panic!("no {name} submenu"))
    }

    #[test]
    fn factory_folders_are_submenus() {
        let (state, dir) = state_with_user_dir("menu");
        let menu = state.menu();
        assert_eq!(
            folder_names(&menu),
            [
                "Bass",
                "Lead",
                "Chords",
                "Drones",
                "Percussion",
                "Drums",
                "Experimental",
                "User"
            ]
        );
        assert!(menu
            .iter()
            .all(|n| matches!(n, super::MenuNode::Folder(..))));
        let experimental = submenu(&menu, "Experimental");
        let exciters: Vec<&str> = (1..=16)
            .map(crate::presets::factory::exciter_name)
            .collect();
        assert_eq!(folder_names(experimental), exciters);
        for exciter in exciters {
            let presets = submenu(experimental, exciter);
            assert_eq!(presets.len(), 9, "{exciter}");
            assert!(presets
                .iter()
                .all(|n| matches!(n, super::MenuNode::Preset(_))));
        }
        assert_eq!(submenu(&menu, "Bass").len(), 12);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn user_subfolders_are_submenus() {
        let (mut state, dir) = state_with_user_dir("subfolders");
        let params = crate::params::CorrosionParams::default();
        let preset = |name: &str| crate::presets::Preset::from_params(name, &params);
        preset("Root Hit")
            .save(dir.join("root.corrosion-preset"))
            .unwrap();
        preset("Deep Sub")
            .save(dir.join("Basses").join("deep.corrosion-preset"))
            .unwrap();
        state.refresh_user_presets();
        let menu = state.menu();
        let user = submenu(&menu, "User");
        assert_eq!(folder_names(user), ["Basses"]);
        let basses = submenu(user, "Basses");
        let name_of = |node: &super::MenuNode| match node {
            super::MenuNode::Preset(i) => state.preset_name(*i).to_string(),
            super::MenuNode::Folder(n, _) => panic!("unexpected folder {n}"),
        };
        assert_eq!(basses.iter().map(name_of).collect::<Vec<_>>(), ["Deep Sub"]);
        // The root preset sits directly in User, after its submenus.
        assert_eq!(name_of(&user[1]), "Root Hit");
        assert_eq!(user.len(), 2);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn arrows_stay_in_the_folder() {
        let (state, dir) = state_with_user_dir("arrows");
        let in_folder = |folder: &[&str]| -> Vec<usize> {
            (0..state.preset_count())
                .filter(|&i| state.entry(i).folder == folder)
                .collect()
        };
        let bass = in_folder(&["Bass"]);
        assert_eq!(bass.len(), 12);
        let (first, last) = (bass[0], *bass.last().unwrap());
        assert_eq!(
            state.step_in_folder(last, 1),
            first,
            "next wraps to the first Bass"
        );
        assert_eq!(
            state.step_in_folder(first, -1),
            last,
            "previous wraps to the last"
        );
        assert_eq!(state.step_in_folder(first, 1), bass[1]);
        let bow = in_folder(&["Experimental", "Bow"]);
        assert_eq!(bow.len(), 9);
        assert_eq!(state.step_in_folder(*bow.last().unwrap(), 1), bow[0]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn save_into_a_user_subfolder() {
        let (mut state, dir) = state_with_user_dir("save-folder");
        std::fs::create_dir_all(dir.join("Basses")).unwrap();
        state.refresh_user_presets();
        // The folder selector offers only the user folder and its subfolders.
        assert_eq!(state.user_folders, ["", "Basses"]);
        let labels: Vec<String> = state
            .user_folders
            .iter()
            .map(|f| super::user_folder_label(f))
            .collect();
        assert_eq!(labels, ["User", "User / Basses"]);

        state.save_folder = "Basses".to_string();
        state.save_name = "Deep Sub".to_string();
        state.save(&crate::params::CorrosionParams::default(), false);
        assert!(dir
            .join("Basses")
            .join("Deep Sub.corrosion-preset")
            .exists());
        let selected = state.entry(state.selected_preset);
        assert_eq!(selected.name, "Deep Sub");
        assert_eq!(selected.folder, ["User", "Basses"]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn folders_added_outside_the_editor_appear_on_refresh() {
        // The editor state outlives reopening the window, so a folder made
        // in the file manager is picked up when the menu or the folder
        // selector opens; the selected preset stays selected.
        let (mut state, dir) = state_with_user_dir("refresh");
        let bass = (0..state.preset_count())
            .find(|&i| state.entry(i).folder == ["Bass"])
            .unwrap();
        state.selected_preset = bass;
        let selected = state.preset_name(bass).to_string();
        std::fs::create_dir_all(dir.join("Basses")).unwrap();
        crate::presets::Preset::from_params("Deep Sub", &crate::params::CorrosionParams::default())
            .save(dir.join("Basses").join("deep.corrosion-preset"))
            .unwrap();
        assert_eq!(state.user_folders, [""]);
        state.refresh_user_presets_keeping_selection();
        assert_eq!(state.user_folders, ["", "Basses"]);
        assert_eq!(state.preset_name(state.selected_preset), selected);
        let menu = state.menu();
        assert_eq!(folder_names(submenu(&menu, "User")), ["Basses"]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn open_folder_is_disabled_without_a_user_folder() {
        let (enabled, tooltip) = super::open_folder_button(None);
        assert!(!enabled);
        assert!(tooltip.contains("No user preset folder"), "{tooltip}");
        let (enabled, tooltip) =
            super::open_folder_button(Some(std::path::Path::new("/home/me/presets")));
        assert!(enabled);
        assert!(tooltip.contains("/home/me/presets"), "{tooltip}");
    }

    // ---- Import and Export (`add-preset-import-export`) ----

    /// A preset file called `name` in `dir`, as Export or the web app writes it.
    fn preset_file(dir: &std::path::Path, file: &str, name: &str) -> std::path::PathBuf {
        let path = dir.join(file);
        crate::Preset::from_params(name, &crate::CorrosionParams::default())
            .save(&path)
            .unwrap();
        path
    }

    #[test]
    fn import_is_disabled_without_a_user_folder_or_while_a_dialog_is_open() {
        assert!(super::import_button(true, true).0);
        let (enabled, tip) = super::import_button(true, false);
        assert!(!enabled && tip.contains("No user preset folder"), "{tip}");
        let (enabled, tip) = super::import_button(false, true);
        assert!(!enabled && tip.contains("already open"), "{tip}");
    }

    #[test]
    fn no_file_dialog_points_to_open_folder() {
        use super::super::file_dialog::Answer;
        let (mut state, dir) = state_with_user_dir("nodialog");
        assert!(state.finish_import(Answer::Unavailable).is_none());
        let (message, is_error) = state.save_message.clone().unwrap();
        assert!(is_error && message.contains("Open folder"), "{message}");
        state.save_message = None;
        state.finish_export(Answer::Unavailable, &crate::CorrosionParams::default());
        let (message, is_error) = state.save_message.clone().unwrap();
        assert!(is_error && message.contains("Open folder"), "{message}");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_cancelled_dialog_says_nothing() {
        use super::super::file_dialog::Answer;
        let (mut state, dir) = state_with_user_dir("cancel");
        assert!(state.finish_import(Answer::Cancelled).is_none());
        state.finish_export(Answer::Cancelled, &crate::CorrosionParams::default());
        assert_eq!(state.save_message, None);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn import_lists_selects_and_returns_the_last_preset() {
        use super::super::file_dialog::Answer;
        let (mut state, dir) = state_with_user_dir("import");
        let downloads = dir
            .join("..")
            .join(format!("{}-dl", dir.file_name().unwrap().to_string_lossy()));
        std::fs::create_dir_all(&downloads).unwrap();
        std::fs::create_dir_all(dir.join("Basses")).unwrap();
        state.refresh_user_presets();
        state.save_folder = "Basses".to_string();
        let files = vec![
            preset_file(&downloads, "a.corrosion-preset", "First"),
            preset_file(&downloads, "b.corrosion-preset", "Deep Sub"),
        ];
        let preset = state.finish_import(Answer::Picked(files)).expect("imports");
        assert_eq!(preset.name, "Deep Sub");
        let entry = state.entry(state.selected_preset);
        assert_eq!(
            (entry.name.as_str(), entry.folder.clone()),
            ("Deep Sub", vec!["User".to_string(), "Basses".to_string()])
        );
        assert_eq!(
            state.save_message,
            Some(("Imported 2 presets".to_string(), false))
        );
        std::fs::remove_dir_all(downloads).unwrap();
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn import_reports_skipped_files() {
        use crate::presets::ImportReport;
        let one = crate::Preset::from_params("One", &crate::CorrosionParams::default());
        let report = |imported: usize, skipped: usize| ImportReport {
            imported: vec![std::path::PathBuf::new(); imported],
            last: (imported > 0).then(|| one.clone()),
            skipped,
        };
        assert_eq!(
            super::import_message(&report(1, 0)),
            ("Imported \"One\"".to_string(), false)
        );
        assert_eq!(
            super::import_message(&report(1, 1)),
            (
                "Imported \"One\", 1 file skipped (not a preset)".to_string(),
                false
            )
        );
        assert_eq!(
            super::import_message(&report(3, 2)),
            (
                "Imported 3 presets, 2 files skipped (not presets)".to_string(),
                false
            )
        );
        assert_eq!(
            super::import_message(&report(0, 1)),
            ("That file isn't a preset".to_string(), true)
        );
        assert_eq!(
            super::import_message(&report(0, 2)),
            ("None of those files is a preset".to_string(), true)
        );
    }

    #[test]
    fn export_writes_the_sound_named_after_the_chosen_file() {
        use super::super::file_dialog::Answer;
        let (mut state, dir) = state_with_user_dir("export");
        let louder = crate::Preset {
            output: 3.0,
            ..crate::Preset::from_params("x", &crate::CorrosionParams::default())
        }
        .into_params();
        state.finish_export(Answer::Picked(vec![dir.join("Night Shift")]), &louder);
        let written = dir.join("Night Shift.corrosion-preset");
        let back = crate::Preset::load(&written).unwrap();
        assert_eq!(back.name, "Night Shift");
        assert_eq!(back.output, 3.0);
        let (message, is_error) = state.save_message.clone().unwrap();
        assert!(
            !is_error && message.starts_with("Exported \"Night Shift\""),
            "{message}"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn export_proposes_the_typed_name_else_the_selected_preset() {
        let (mut state, dir) = state_with_user_dir("exportname");
        state.selected_preset = 0;
        assert_eq!(
            state.export_file_name(),
            crate::presets::sanitize_file_name(state.preset_name(0))
        );
        state.save_name = "  My: Sound ".to_string();
        assert_eq!(state.export_file_name(), "My_ Sound");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn knob_drag_value_is_monotonic_with_vertical_motion() {
        let start = 0.5;
        let min = 0.0;
        let max = 1.0;
        let scale = 1.0;

        let dragged_up = knob_drag_value(start, -20.0, min, max, scale);
        let dragged_down = knob_drag_value(start, 20.0, min, max, scale);

        assert!(dragged_up > start);
        assert!(dragged_down < start);
    }

    #[test]
    fn knob_drag_value_clamps_to_range() {
        assert_eq!(knob_drag_value(0.5, -500.0, 0.0, 1.0, 1.0), 1.0);
        assert_eq!(knob_drag_value(0.5, 500.0, 0.0, 1.0, 1.0), 0.0);
    }

    // --- Keyboard strip (`add-editor-keyboard`) ---

    mod keyboard_strip {
        use super::NullGui;
        use crate::gui_notes::{EditorNoteEvent, EditorNotes, KEY_VELOCITY};
        use nih_plug_egui::egui;
        use std::sync::Arc;

        const SCALE: f32 = 0.75;

        /// The editor window at a UI scale (75 % unless a test picks
        /// another), driven frame by frame.
        struct Harness {
            scale: f32,
            /// Filled rectangles the last frame painted, in paint order.
            rects: Vec<(egui::Rect, egui::Color32)>,
            ctx: egui::Context,
            state: super::super::EditorUiState,
            shared: Arc<EditorNotes>,
            params: crate::params::CorrosionParams,
            frame: u32,
            /// Parameter values the editor set (`per-key-kits` loads pads).
            gui: SetRecorder,
        }

        /// A host that records the normalized values the editor sets.
        #[derive(Default)]
        struct SetRecorder {
            sets: std::sync::Mutex<Vec<(nih_plug::prelude::ParamPtr, f32)>>,
        }

        // SAFETY: test-only; the pointers are compared, never dereferenced
        // from another thread.
        unsafe impl Send for SetRecorder {}
        unsafe impl Sync for SetRecorder {}

        impl nih_plug::prelude::GuiContext for SetRecorder {
            fn plugin_api(&self) -> nih_plug::prelude::PluginApi {
                nih_plug::prelude::PluginApi::Clap
            }
            fn request_resize(&self) -> bool {
                false
            }
            unsafe fn raw_begin_set_parameter(&self, _param: nih_plug::prelude::ParamPtr) {}
            unsafe fn raw_set_parameter_normalized(
                &self,
                param: nih_plug::prelude::ParamPtr,
                normalized: f32,
            ) {
                self.sets.lock().unwrap().push((param, normalized));
            }
            unsafe fn raw_end_set_parameter(&self, _param: nih_plug::prelude::ParamPtr) {}
            fn get_state(&self) -> nih_plug::prelude::PluginState {
                unimplemented!("not used by headless renders")
            }
            fn set_state(&self, _state: nih_plug::prelude::PluginState) {}
        }

        impl Harness {
            fn new() -> Self {
                Self::at_scale(SCALE)
            }

            fn at_scale(scale: f32) -> Self {
                let shared = Arc::new(EditorNotes::new());
                let state = super::super::EditorUiState {
                    keyboard: super::super::KeyboardStrip::new(shared.clone()),
                    ..super::super::EditorUiState::new(1, super::super::scaled_editor_size(scale))
                };
                let ctx = crate::gui::editor::editor_test_context();
                super::super::apply_editor_style(&ctx, scale);
                let mut harness = Self {
                    scale,
                    rects: Vec::new(),
                    ctx,
                    state,
                    shared,
                    params: crate::params::CorrosionParams::default(),
                    frame: 0,
                    gui: SetRecorder::default(),
                };
                harness.run(Vec::new(), true);
                harness
            }

            /// One frame with `events`; returns the drawn texts and where.
            fn run(
                &mut self,
                events: Vec<egui::Event>,
                focused: bool,
            ) -> Vec<(String, egui::Pos2)> {
                let scale = self.scale;
                let (w, h) = super::super::scaled_editor_size(scale);
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(w as f32, h as f32),
                    )),
                    time: Some(f64::from(self.frame) * 0.02),
                    focused,
                    events,
                    ..Default::default()
                };
                self.frame += 1;
                let setter = nih_plug::prelude::ParamSetter::new(&self.gui);
                let (state, params) = (&mut self.state, &self.params);
                let output = self.ctx.run(input, |ctx| {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::NONE)
                        .show(ctx, |ui| {
                            super::super::render_window_body(ui, params, &setter, state, scale);
                        });
                });
                self.rects = output
                    .shapes
                    .iter()
                    .filter_map(|clipped| match &clipped.shape {
                        egui::Shape::Rect(rect) => Some((rect.rect, rect.fill)),
                        _ => None,
                    })
                    .collect();
                output
                    .shapes
                    .iter()
                    .filter_map(|clipped| match &clipped.shape {
                        // Only what is visible: the scroll view clips the
                        // panels below its edge.
                        egui::Shape::Text(text) if clipped.clip_rect.contains(text.pos) => {
                            Some((text.galley.job.text.clone(), text.pos))
                        }
                        _ => None,
                    })
                    .collect()
            }

            fn keys(&self) -> (egui::Rect, Vec<(u8, egui::Rect)>) {
                super::super::DRAWN_KEYBOARD
                    .with(|drawn| drawn.borrow().clone())
                    .expect("the keyboard strip was drawn")
            }

            fn key_rect(&self, note: u8) -> egui::Rect {
                self.keys()
                    .1
                    .into_iter()
                    .find(|(n, _)| *n == note)
                    .map(|(_, rect)| rect)
                    .unwrap()
            }

            fn sent(&self) -> Vec<EditorNoteEvent> {
                let mut events = Vec::new();
                self.shared.drain(|event| events.push(event));
                events
            }

            fn press_at(&mut self, pos: egui::Pos2) {
                self.run(
                    vec![egui::Event::PointerMoved(pos), button(pos, true)],
                    true,
                );
            }
        }

        fn button(pos: egui::Pos2, pressed: bool) -> egui::Event {
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            }
        }

        fn key(letter: egui::Key, pressed: bool, repeat: bool) -> egui::Event {
            egui::Event::Key {
                key: letter,
                physical_key: None,
                pressed,
                repeat,
                modifiers: egui::Modifiers::NONE,
            }
        }

        fn on(note: u8, velocity: u8) -> EditorNoteEvent {
            EditorNoteEvent::On { note, velocity }
        }

        fn off(note: u8) -> EditorNoteEvent {
            EditorNoteEvent::Off { note }
        }

        /// Spec "The strip is the bottom-most element": pinned to the
        /// window's bottom edge under the panels' scroll view, whatever the
        /// panels' height.
        #[test]
        fn the_strip_is_pinned_to_the_bottom() {
            let harness = Harness::new();
            let (rect, _) = harness.keys();
            let (w, h) = super::super::scaled_editor_size(SCALE);
            assert_eq!((w, h), (810, 630));
            assert!(rect.max.y <= h as f32 + 0.5, "strip ends at {}", rect.max.y);
            assert!(rect.max.y >= h as f32 - 1.0, "strip ends at {}", rect.max.y);
            let strip_top = h as f32
                - (super::super::KEYBOARD_STRIP_BASE_HEIGHT
                    + super::super::KEYBOARD_STRIP_BASE_GAP)
                    * SCALE;
            assert!(rect.min.y >= strip_top - 0.5);
            assert!((rect.width() - w as f32).abs() < 1.0);
        }

        /// Spec "On-screen keyboard strip": at every UI scale the strip is
        /// pinned to the window's bottom edge, inside it, and as wide as it.
        #[test]
        fn the_strip_fits_at_every_ui_scale() {
            for (ui_scale, _, _) in crate::params::UI_SCALE_CHOICES {
                let scale = super::super::ui_scale_factor(ui_scale);
                let harness = Harness::at_scale(scale);
                let (rect, keys) = harness.keys();
                let (w, h) = super::super::scaled_editor_size(scale);
                assert!(
                    rect.max.y <= h as f32 + 0.5 && rect.max.y >= h as f32 - 1.0,
                    "UI Scale {ui_scale}: strip ends at {} in a {h}-tall window",
                    rect.max.y
                );
                assert!(
                    (rect.height() - super::super::KEYBOARD_STRIP_BASE_HEIGHT * scale).abs() < 0.5,
                    "UI Scale {ui_scale}: strip is {} tall",
                    rect.height()
                );
                assert!(
                    rect.min.x >= -0.5 && rect.max.x <= w as f32 + 0.5,
                    "UI Scale {ui_scale}: strip spans {:?} in a {w}-wide window",
                    rect.x_range()
                );
                assert!((rect.width() - w as f32).abs() < 1.0);
                assert_eq!(keys.len(), 49);
            }
        }

        /// The fill painted last under `pos`, among the strip's shapes.
        fn fill_at(harness: &Harness, pos: egui::Pos2) -> egui::Color32 {
            harness
                .rects
                .iter()
                .rev()
                // Outlines are rects with a transparent fill: skip them.
                .find(|(rect, fill)| rect.contains(pos) && *fill != egui::Color32::TRANSPARENT)
                .map(|&(_, fill)| fill)
                .expect("something is painted there")
        }

        /// Spec "Held notes light up": a note the audio thread publishes as
        /// held (host MIDI) is drawn in the highlight colour, and drawn plain
        /// again once it is no longer held; the same for a black key.
        #[test]
        fn held_notes_are_drawn_lit() {
            let mut harness = Harness::new();
            let white = harness.key_rect(64).center_bottom() - egui::vec2(0.0, 3.0);
            let black = harness.key_rect(66).center();
            harness.run(Vec::new(), true);
            let (white_plain, black_plain) = (fill_at(&harness, white), fill_at(&harness, black));
            harness.shared.publish_held([64u8, 66].into_iter());
            harness.run(Vec::new(), true);
            assert_ne!(fill_at(&harness, white), white_plain, "E4 is not lit");
            assert_ne!(fill_at(&harness, black), black_plain, "F#4 is not lit");
            assert_eq!(fill_at(&harness, black), super::super::DANGER_RED);
            harness.shared.publish_held(std::iter::empty());
            harness.run(Vec::new(), true);
            assert_eq!(fill_at(&harness, white), white_plain);
            assert_eq!(fill_at(&harness, black), black_plain);
        }

        /// Specs "The strip covers C3 to C6" and "The strip covers C2 to
        /// C6" (`per-key-kits` widened it to 36–84).
        #[test]
        fn the_strip_covers_c2_to_c6() {
            let harness = Harness::new();
            let (_, keys) = harness.keys();
            let mut notes: Vec<u8> = keys.iter().map(|&(n, _)| n).collect();
            notes.sort_unstable();
            assert_eq!(notes, (36..=84).collect::<Vec<_>>());
            assert!((48..=84).all(|n| notes.contains(&n)));
            for &(note, rect) in &keys {
                let short = rect.height() < harness.keys().0.height() - 0.5;
                assert_eq!(
                    short,
                    matches!(note % 12, 1 | 3 | 6 | 8 | 10),
                    "note {note}"
                );
            }
        }

        #[test]
        fn mapped_keys_show_their_letters() {
            let mut harness = Harness::new();
            let texts = harness.run(Vec::new(), true);
            let (strip, _) = harness.keys();
            let letters: Vec<&str> = texts
                .iter()
                .filter(|(_, pos)| strip.expand(1.0).contains(*pos))
                .map(|(text, _)| text.as_str())
                .collect();
            assert_eq!(letters.len(), 13, "{letters:?}");
            for letter in [
                "A", "W", "S", "E", "D", "F", "T", "G", "Y", "H", "U", "J", "K",
            ] {
                assert!(letters.contains(&letter), "{letter} missing: {letters:?}");
            }
        }

        /// Spec "Click and release".
        #[test]
        fn click_and_release() {
            let mut harness = Harness::new();
            let pos = harness.key_rect(60).center_bottom() - egui::vec2(0.0, 4.0);
            harness.press_at(pos);
            harness.run(vec![button(pos, false)], true);
            let sent = harness.sent();
            assert!(
                matches!(sent[0], EditorNoteEvent::On { note: 60, .. }),
                "{sent:?}"
            );
            assert_eq!(&sent[1..], &[off(60)]);
        }

        /// Spec "Drag across keys".
        #[test]
        fn drag_across_keys() {
            let mut harness = Harness::new();
            let from = harness.key_rect(60).center_bottom() - egui::vec2(0.0, 4.0);
            let to = harness.key_rect(62).center_bottom() - egui::vec2(0.0, 4.0);
            harness.press_at(from);
            harness.run(vec![egui::Event::PointerMoved(to)], true);
            harness.run(vec![button(to, false)], true);
            let sent = harness.sent();
            assert_eq!(sent.len(), 4, "{sent:?}");
            assert!(matches!(sent[0], EditorNoteEvent::On { note: 60, .. }));
            assert_eq!(sent[1], off(60));
            assert!(matches!(sent[2], EditorNoteEvent::On { note: 62, .. }));
            assert_eq!(sent[3], off(62));
        }

        /// Spec "Velocity follows the press position".
        #[test]
        fn velocity_follows_the_press_position() {
            let mut harness = Harness::new();
            let rect = harness.key_rect(64);
            let mut velocity_at = |y: f32| {
                let pos = egui::pos2(rect.center().x, y);
                harness.press_at(pos);
                harness.run(vec![button(pos, false)], true);
                match harness.sent()[0] {
                    EditorNoteEvent::On { velocity, .. } => velocity,
                    other => panic!("{other:?}"),
                }
            };
            let top = velocity_at(rect.min.y + 1.0);
            let bottom = velocity_at(rect.max.y - 1.0);
            assert!(bottom > top, "top {top}, bottom {bottom}");
        }

        /// Spec "Black key over white key".
        #[test]
        fn black_key_over_white_key() {
            let mut harness = Harness::new();
            let black = harness.key_rect(61);
            let white = harness.key_rect(60);
            let pos = egui::pos2(black.min.x + 1.0, black.center().y);
            assert!(white.contains(pos), "not an overlap");
            harness.press_at(pos);
            assert!(matches!(
                harness.sent()[0],
                EditorNoteEvent::On { note: 61, .. }
            ));
        }

        /// Spec "The home row plays C4 to C5", through the editor's events.
        #[test]
        fn computer_keys_play_through_the_editor() {
            use egui::Key::*;
            let mut harness = Harness::new();
            harness.run(
                vec![
                    egui::Event::PointerMoved(over_editor()),
                    key(A, true, false),
                    key(K, true, false),
                ],
                true,
            );
            harness.run(vec![key(A, true, true)], true);
            harness.run(vec![key(A, false, false), key(K, false, false)], true);
            assert_eq!(
                harness.sent(),
                vec![on(60, KEY_VELOCITY), on(72, KEY_VELOCITY), off(60), off(72)]
            );
        }

        /// A point over the editor, away from the strip and any widget.
        fn over_editor() -> egui::Pos2 {
            egui::pos2(400.0, 5.0)
        }

        /// Spec "Keys need the pointer over the editor": baseview reports no
        /// focus loss on Windows or X11, so the pointer stands in for focus.
        #[test]
        fn keys_need_the_pointer_over_the_editor() {
            use egui::Key::*;
            let mut harness = Harness::new();
            harness.run(vec![egui::Event::PointerGone], true);
            harness.run(vec![key(A, true, false)], true);
            harness.run(vec![key(A, false, false)], true);
            assert!(harness.sent().is_empty());
            harness.run(vec![egui::Event::PointerMoved(over_editor())], true);
            harness.run(vec![key(A, true, false)], true);
            assert_eq!(harness.sent(), vec![on(60, KEY_VELOCITY)]);
        }

        /// Spec "The pointer leaving releases held notes".
        #[test]
        fn the_pointer_leaving_releases_held_notes() {
            use egui::Key::*;
            let mut harness = Harness::new();
            harness.run(
                vec![
                    egui::Event::PointerMoved(over_editor()),
                    key(D, true, false),
                ],
                true,
            );
            assert_eq!(harness.sent(), vec![on(64, KEY_VELOCITY)]);
            harness.run(vec![egui::Event::PointerGone], true);
            assert_eq!(harness.sent(), vec![off(64)]);
            // The key-up lands elsewhere; coming back and pressing D plays.
            harness.run(vec![egui::Event::PointerMoved(over_editor())], true);
            harness.run(vec![key(D, true, false)], true);
            assert_eq!(harness.sent(), vec![on(64, KEY_VELOCITY)]);
        }

        /// Spec "Unfocused editor ignores keys".
        #[test]
        fn an_unfocused_editor_ignores_keys() {
            use egui::Key::*;
            let mut harness = Harness::new();
            harness.run(
                vec![
                    egui::Event::PointerMoved(over_editor()),
                    key(A, true, false),
                    key(S, true, false),
                ],
                false,
            );
            harness.run(vec![key(A, false, false), key(S, false, false)], false);
            assert!(harness.sent().is_empty());
        }

        /// Spec "Typing a preset name does not play".
        #[test]
        fn typing_a_preset_name_does_not_play() {
            use egui::Key::*;
            let mut harness = Harness::new();
            let texts = harness.run(Vec::new(), true);
            let (_, hint) = texts
                .iter()
                .find(|(text, _)| text == "Preset name")
                .expect("the preset name field is drawn");
            let field = *hint + egui::vec2(4.0, 4.0);
            harness.run(
                vec![egui::Event::PointerMoved(field), button(field, true)],
                true,
            );
            harness.run(vec![button(field, false)], true);
            assert!(
                harness.ctx.wants_keyboard_input(),
                "the field did not take focus"
            );
            let _ = harness.sent();
            for (letter, text) in [(A, "a"), (W, "w"), (S, "s")] {
                harness.run(
                    vec![key(letter, true, false), egui::Event::Text(text.into())],
                    true,
                );
                harness.run(vec![key(letter, false, false)], true);
            }
            assert!(harness.sent().is_empty());
            assert_eq!(harness.state.save_name, "aws");
        }

        /// X11 auto-repeat arrives as a key-up and key-down pair in the same
        /// frame, and baseview doesn't flag it: it must not retrigger.
        #[test]
        fn x11_auto_repeat_pairs_do_not_retrigger() {
            use egui::Key::*;
            let mut harness = Harness::new();
            harness.run(
                vec![
                    egui::Event::PointerMoved(over_editor()),
                    key(D, true, false),
                ],
                true,
            );
            for _ in 0..4 {
                harness.run(vec![key(D, false, false), key(D, true, false)], true);
            }
            harness.run(vec![key(D, false, false)], true);
            assert_eq!(harness.sent(), vec![on(64, KEY_VELOCITY), off(64)]);
            // A release and a press of different keys in one frame both count.
            harness.run(vec![key(D, true, false)], true);
            harness.run(vec![key(D, false, false), key(F, true, false)], true);
            assert_eq!(
                harness.sent(),
                vec![on(64, KEY_VELOCITY), off(64), on(65, KEY_VELOCITY)]
            );
        }

        /// Spec "Losing focus releases held notes".
        #[test]
        fn losing_focus_releases_held_notes() {
            use egui::Key::*;
            let mut harness = Harness::new();
            let pos = harness.key_rect(67).center_bottom() - egui::vec2(0.0, 4.0);
            harness.run(
                vec![
                    egui::Event::PointerMoved(over_editor()),
                    key(A, true, false),
                ],
                true,
            );
            harness.press_at(pos);
            let _ = harness.sent();
            harness.run(vec![egui::Event::WindowFocused(false)], false);
            let mut sent = harness.sent();
            sent.sort_by_key(|event| match event {
                EditorNoteEvent::On { note, .. } | EditorNoteEvent::Off { note } => *note,
            });
            assert_eq!(sent, vec![off(60), off(67)]);
            harness.run(vec![key(A, false, false), button(pos, false)], true);
            assert!(harness.sent().is_empty());
        }

        /// The kit editor (`per-key-kits`).
        mod kit {
            use super::{button, key, off, on, EditorNoteEvent, Harness};
            use crate::kit::KitPad;
            use crate::params::{play_mode_param, PlayMode};
            use nih_plug::prelude::Params;
            use nih_plug_egui::egui;

            fn kit_mode(harness: &mut Harness) {
                harness.params.play_mode = play_mode_param(PlayMode::Kit.to_int());
                harness.run(Vec::new(), true);
                harness.run(Vec::new(), true);
            }

            fn key_point(harness: &Harness, note: u8) -> egui::Pos2 {
                harness.key_rect(note).center_bottom() - egui::vec2(0.0, 4.0)
            }

            /// Press and release a key.
            fn tap(harness: &mut Harness, note: u8) {
                let pos = key_point(harness, note);
                harness.press_at(pos);
                harness.run(vec![button(pos, false)], true);
            }

            /// Where `text` is drawn, if it is.
            fn text_pos(harness: &mut Harness, text: &str) -> Option<egui::Pos2> {
                harness
                    .run(Vec::new(), true)
                    .into_iter()
                    .find(|(t, _)| t == text)
                    .map(|(_, pos)| pos)
            }

            /// Click the button labelled `text`.
            fn click(harness: &mut Harness, text: &str) {
                let pos = text_pos(harness, text).unwrap_or_else(|| panic!("no {text:?} drawn"))
                    + egui::vec2(2.0, 2.0);
                harness.run(
                    vec![egui::Event::PointerMoved(pos), button(pos, true)],
                    true,
                );
                harness.run(vec![button(pos, false)], true);
            }

            fn pad(harness: &Harness, key: u8) -> Option<KitPad> {
                harness.params.kit.read().unwrap().pad(key).cloned()
            }

            /// The Tonal / Kit / Drone selector is named for what it sets:
            /// what a note does.
            #[test]
            fn the_note_mode_selector_is_named_note_mode() {
                let mut harness = Harness::new();
                assert!(
                    text_pos(&mut harness, "NOTE MODE").is_some(),
                    "no NOTE MODE label"
                );
                assert!(
                    text_pos(&mut harness, "PLAY").is_none(),
                    "old PLAY label drawn"
                );
                assert_eq!(
                    nih_plug::prelude::Param::name(&harness.params.play_mode),
                    "Note Mode"
                );
                // Each option's tooltip says what it does.
                for (mode, says) in [
                    ("Tonal", "fade out even while the key is held"),
                    ("Kit", "its own pad"),
                    ("Drone", "Struck exciters still decay"),
                ] {
                    let help = crate::gui::editor::selector_help("NOTE MODE", mode);
                    assert!(help.contains(says), "{mode}: {help:?}");
                }
            }

            /// Spec "Pads are assigned from the editor": the kit bar is
            /// drawn only in Kit mode.
            #[test]
            fn the_kit_bar_shows_only_in_kit_mode() {
                let mut harness = Harness::new();
                for text in ["Assign", "Clear", "Full keyboard"] {
                    assert!(text_pos(&mut harness, text).is_none(), "{text} in Tonal");
                }
                kit_mode(&mut harness);
                for text in ["Assign", "Clear", "Full keyboard"] {
                    assert!(text_pos(&mut harness, text).is_some(), "no {text} in Kit");
                }
                // The strip stays pinned to the bottom with the bar above it.
                let (rect, _) = harness.keys();
                let (_, h) = super::super::super::scaled_editor_size(harness.scale);
                assert!(rect.max.y <= h as f32 + 0.5);
            }

            /// Spec "Assign the current sound".
            #[test]
            fn assign_takes_the_tune_from_the_last_auditioned_note() {
                let mut harness = Harness::new();
                tap(&mut harness, 72);
                kit_mode(&mut harness);
                tap(&mut harness, 42);
                assert_eq!(harness.state.keyboard.kit.selected, Some(42));
                click(&mut harness, "Assign");
                let stored = pad(&harness, 42).expect("a pad on 42");
                assert_eq!(stored.tune, 30);
                let expected = KitPad::from_params(42, &harness.params, 30, 0.0);
                assert_eq!(stored, expected);
                assert!(
                    harness.params.kit_table.get(42).is_some(),
                    "the table has no pad"
                );
            }

            /// Spec "Clear a pad".
            #[test]
            fn clear_removes_the_pad() {
                let mut harness = Harness::new();
                kit_mode(&mut harness);
                tap(&mut harness, 38);
                click(&mut harness, "Assign");
                assert!(pad(&harness, 38).is_some());
                click(&mut harness, "Clear");
                assert!(pad(&harness, 38).is_none());
                assert!(harness.params.kit_table.get(38).is_none());
            }

            /// Spec "Selecting a pad loads it".
            #[test]
            fn selecting_a_pad_loads_it_and_assign_keeps_it() {
                let mut harness = Harness::new();
                kit_mode(&mut harness);
                let mut sound = crate::presets::factory::base("Stick");
                sound.exciter = 5;
                sound.object = crate::params::Object::SheetMetal;
                sound.size = 1.3;
                let stored = KitPad::from_params(38, &sound.into_params(), -5, -2.0);
                {
                    let mut kit = harness.params.kit.write().unwrap();
                    kit.set(stored.clone());
                    harness.params.kit_table.load(&kit);
                }
                harness.gui.sets.lock().unwrap().clear();
                tap(&mut harness, 38);
                // The editor set every pad parameter but the macros to the
                // pad's value.
                let sets: std::collections::HashMap<_, _> =
                    harness.gui.sets.lock().unwrap().iter().copied().collect();
                let pad_params = stored.params().unwrap();
                let loaded: std::collections::HashMap<String, f32> = pad_params
                    .param_map()
                    .into_iter()
                    // SAFETY: pointers from `pad_params`, alive here.
                    .map(|(id, ptr, _)| (id, unsafe { ptr.modulated_plain_value() }))
                    .collect();
                for (id, ptr, _) in harness.params.param_map() {
                    let expected = crate::kit::is_pad_param(&id)
                        && !crate::kit::PAD_MACRO_PARAMS.contains(&id.as_str());
                    let set = sets.get(&ptr).copied();
                    if expected {
                        // SAFETY: pointers from the harness's params.
                        let want = unsafe { ptr.preview_normalized(loaded[&id]) };
                        assert_eq!(set, Some(want), "{id}");
                    } else {
                        assert_eq!(set, None, "{id} should not be set");
                    }
                }
                assert_eq!(harness.state.keyboard.kit.last_auditioned, Some(33));
                // Re-assigning the loaded sound (the values the editor set)
                // leaves the pad as it was.
                let again = KitPad::from_params(38, &pad_params, 33 - 38, -2.0);
                assert_eq!(again.values, stored.values);
                assert_eq!(again.tune, stored.tune);
            }

            /// `harden-preset-file-input` (N9): selecting a pad whose
            /// values can't be built loads nothing and doesn't panic.
            #[test]
            fn selecting_a_pad_that_cannot_be_built_loads_nothing() {
                let mut harness = Harness::new();
                kit_mode(&mut harness);
                let mut bad = KitPad::from_params(38, &harness.params, 0, 0.0);
                bad.values.insert("exciter".into(), 1e10);
                {
                    let mut kit = harness.params.kit.write().unwrap();
                    kit.set(bad);
                    harness.params.kit_table.load(&kit);
                }
                assert!(harness.params.kit_table.get(38).is_none());
                harness.gui.sets.lock().unwrap().clear();
                tap(&mut harness, 38);
                assert!(
                    harness.gui.sets.lock().unwrap().is_empty(),
                    "the editor set parameters from a bad pad"
                );
            }

            /// Spec "Keys outside the zone are locked" and "The toggle
            /// unlocks the keyboard".
            #[test]
            fn keys_outside_the_zone_are_locked_until_full_keyboard() {
                let mut harness = Harness::new();
                kit_mode(&mut harness);
                tap(&mut harness, 40);
                harness.sent();
                let white_open = super::fill_at(&harness, key_point(&harness, 40));
                let white_locked = super::fill_at(&harness, key_point(&harness, 60));
                assert_ne!(white_open, white_locked, "key 60 isn't greyed");
                tap(&mut harness, 60);
                assert!(harness.sent().is_empty(), "a locked key played");
                assert_eq!(harness.state.keyboard.kit.selected, Some(40));

                click(&mut harness, "Full keyboard");
                tap(&mut harness, 60);
                let sent = harness.sent();
                assert!(
                    matches!(sent[0], EditorNoteEvent::On { note: 60, .. }),
                    "{sent:?}"
                );
                assert_eq!(harness.state.keyboard.kit.selected, Some(60));
            }

            /// Spec "In Kit mode the home row plays the kit zone".
            #[test]
            fn computer_keys_play_the_kit_zone_in_kit_mode() {
                use egui::Key::{A, K};
                let mut harness = Harness::new();
                kit_mode(&mut harness);
                harness.run(
                    vec![
                        egui::Event::PointerMoved(egui::pos2(400.0, 5.0)),
                        key(A, true, false),
                    ],
                    true,
                );
                harness.run(vec![key(A, false, false)], true);
                harness.run(vec![key(K, true, false)], true);
                harness.run(vec![key(K, false, false)], true);
                assert_eq!(
                    harness.sent(),
                    vec![
                        on(36, crate::gui_notes::KEY_VELOCITY),
                        off(36),
                        on(48, 100),
                        off(48)
                    ]
                );
                let texts = harness.run(Vec::new(), true);
                let a_key = harness.key_rect(36);
                assert!(
                    texts
                        .iter()
                        .any(|(t, pos)| t == "A" && a_key.x_range().contains(pos.x)),
                    "A is not drawn on key 36"
                );
            }
        }
    }
}
