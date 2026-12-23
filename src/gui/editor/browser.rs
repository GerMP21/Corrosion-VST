//! The preset browser: the embedded factory bank, the user folders, the menus,
//! Save, Import and Export, and applying a preset to the live parameters.

use super::*;
use include_dir::{include_dir, Dir};

/// Factory presets embedded at compile time so the shipped `.vst3`/`.clap` is
/// self-contained. The previous `fs::read_dir(env!("CARGO_MANIFEST_DIR")/...)`
/// lookup only ever resolved on the build host — once the bundle was copied to
/// a user's plugin folder, the preset bank silently disappeared.
pub(super) static FACTORY_PRESETS_DIR: Dir<'_> =
    include_dir!("$CARGO_MANIFEST_DIR/presets/factory");

/// The message line when Import has no file dialog to show.
#[cfg(feature = "gui")]
pub(super) const NO_DIALOG_IMPORT: &str =
    "No file dialog on this system: copy preset files into Open folder instead";

/// The message line when Export has no file dialog to show.
#[cfg(feature = "gui")]
pub(super) const NO_DIALOG_EXPORT: &str =
    "No file dialog on this system: Save the preset, then find it with Open folder";

/// What the message line says after an import.
#[cfg(feature = "gui")]
pub(super) fn import_message(report: &crate::presets::ImportReport) -> (String, bool) {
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
pub(super) fn export_name(path: &std::path::Path) -> String {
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
pub(super) const USER_MENU: &str = "User";

/// Whether Open folder is enabled, and its tooltip.
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn open_folder_button(dir: Option<&std::path::Path>) -> (bool, String) {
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
pub(super) fn user_display_folder(folder: &str) -> Vec<String> {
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
pub(super) fn user_folder_label(folder: &str) -> String {
    user_display_folder(folder).join(" / ")
}

/// A preset index with its display folder.
type FolderedPreset = (Vec<String>, usize);

/// One node of the preset menu: a submenu, or a preset by index.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum MenuNode {
    Folder(String, Vec<MenuNode>),
    Preset(usize),
}

/// The menu for presets given as (display folder, index), in order: each
/// folder becomes a submenu at its first appearance, and presets at a level
/// follow its submenus. An index of `usize::MAX` makes a folder without
/// adding a preset.
pub(super) fn menu_tree(presets: &[FolderedPreset]) -> Vec<MenuNode> {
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
pub(super) struct PresetEntry {
    pub(super) name: String,
    pub(super) folder: Vec<String>,
    pub(super) source: PresetSource,
}

#[derive(Clone)]
pub(super) enum PresetSource {
    /// An embedded factory file's JSON.
    Factory(&'static str),
    User(Box<Preset>),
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
    use crate::gui::file_dialog::{self, Request};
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
pub(super) fn import_button(idle: bool, has_user_folder: bool) -> (bool, &'static str) {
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

pub(super) fn render_preset_loader(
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
pub(super) fn randomizer_assignments<'a>(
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
pub(super) fn load_factory_presets() -> Vec<PresetEntry> {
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
