//! The header: brand, preset bank, Randomizer, the plugin-wide menus and the
//! Output, Width and Body faders.

use super::*;

pub(super) fn render_header(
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
                                .family(crate::gui::fonts::brand_family())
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
                        crate::gui::fonts::brand_family(),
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
