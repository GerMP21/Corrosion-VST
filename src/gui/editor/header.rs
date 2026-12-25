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
                    let output_track = vfader_global(
                        ui,
                        "OUTPUT",
                        &params.output,
                        output_text,
                        setter,
                        SAFETY_YELLOW,
                        scale,
                    );
                    state.output_meter.show(ui, output_track, scale);
                    ui.add_space(fader_gap);
                    vfader_global(
                        ui,
                        "WIDTH",
                        &params.width,
                        plain_text,
                        setter,
                        RUST_ORANGE,
                        scale,
                    );
                    ui.add_space(fader_gap);
                    vfader_global(
                        ui,
                        "BODY",
                        &params.body,
                        plain_text,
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

/// A header fader's drag in progress. The fader sits at `anchor_share` plus
/// the pointer's travel since `anchor_y`, a tenth of it while `fine`.
#[derive(Clone, Copy)]
struct HeaderDrag {
    /// Not clamped, so a pointer that ran past an end finds the fader again
    /// where it left it.
    anchor_share: f32,
    anchor_y: f32,
    fine: bool,
    /// Where the fader is.
    share: f32,
}

/// How much of the pointer's travel a header fader follows with Shift held.
const FINE_DRAG: f32 = 0.1;

impl HeaderDrag {
    /// Moves to the pointer's `y` on a track `height` tall, with Shift held
    /// or not (`fine`). When Shift changes, the fader goes on from where it
    /// is, without a jump.
    fn follow(&mut self, y: f32, height: f32, fine: bool) -> f32 {
        if fine != self.fine {
            self.anchor_share = self.share;
            self.anchor_y = y;
            self.fine = fine;
        }
        let rate = if self.fine { FINE_DRAG } else { 1.0 };
        let travel = (self.anchor_y - y) / height;
        self.share = (self.anchor_share + rate * travel).clamp(0.0, 1.0);
        self.share
    }
}

/// Small vertical fader for global controls (Output, Width, Body), over the
/// parameter's own range and taper, so it sits where the host's position
/// does. Returns its track.
fn vfader_global(
    ui: &mut egui::Ui,
    label: &str,
    param: &FloatParam,
    value_text: impl Fn(f32) -> String,
    setter: &ParamSetter,
    accent: egui::Color32,
    scale: f32,
) -> egui::Rect {
    note_drawn(param.as_ptr());
    let track_width = width_pct(scale, 0.009259259);
    let track_height = height_pct(scale, GLOBAL_FADER_TRACK_HEIGHT);
    let desired = egui::vec2(
        width_pct(scale, GLOBAL_FADER_WIDTH),
        track_height + height_pct(scale, GLOBAL_VFADER_TRACK_TOP + 0.018229166),
    );

    let (rect, response) = ui.allocate_exact_size(desired, egui::Sense::click_and_drag());
    let cx = rect.center().x;
    let track_top = rect.min.y + height_pct(scale, GLOBAL_VFADER_TRACK_TOP);
    let track_rect = egui::Rect::from_min_max(
        egui::pos2(cx - track_width * 0.5, track_top),
        egui::pos2(cx + track_width * 0.5, track_top + track_height),
    );

    let share = param.unmodulated_normalized_value();
    let set_share = |share: f32| {
        let value = param.preview_plain(share);
        if (value - param.unmodulated_plain_value()).abs() > f32::EPSILON {
            setter.set_parameter(param, value);
        }
    };
    let share_at = |y: f32| 1.0 - (y - track_top) / track_height;

    // Drag and click: the fader goes to the pointer. With Shift it moves
    // from where it is, ten times finer.
    let (shift, origin) = ui.input(|input| (input.modifiers.shift, input.pointer.press_origin()));
    let pointer = response.interact_pointer_pos();
    if response.drag_started() {
        if let Some(pointer) = pointer {
            let anchor_y = origin.unwrap_or(pointer).y;
            let drag = HeaderDrag {
                anchor_share: if shift { share } else { share_at(anchor_y) },
                anchor_y,
                fine: shift,
                share,
            };
            ui.data_mut(|data| data.insert_temp(response.id, drag));
        }
        setter.begin_set_parameter(param);
    }
    if response.dragged() {
        let drag = ui.data(|data| data.get_temp::<HeaderDrag>(response.id));
        if let (Some(mut drag), Some(pointer)) = (drag, pointer) {
            set_share(drag.follow(pointer.y, track_height, shift));
            ui.data_mut(|data| data.insert_temp(response.id, drag));
        }
    }
    if response.drag_stopped() {
        ui.data_mut(|data| data.remove::<HeaderDrag>(response.id));
        setter.end_set_parameter(param);
    }
    if response.clicked() && !shift {
        setter.begin_set_parameter(param);
        if let Some(pointer) = pointer {
            set_share(share_at(pointer.y).clamp(0.0, 1.0));
        }
        setter.end_set_parameter(param);
    }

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
    painter.rect_filled(track_rect, width_pct(scale, 0.0018518518), RECESSED_BG);
    painter.rect_stroke(
        track_rect,
        width_pct(scale, 0.0018518518),
        egui::Stroke::new(1.0, CONCRETE),
        egui::StrokeKind::Outside,
    );

    // Fill
    let fill_rect = egui::Rect::from_min_max(
        egui::pos2(
            track_rect.min.x + 1.0,
            track_rect.max.y - track_height * share,
        ),
        egui::pos2(track_rect.max.x - 1.0, track_rect.max.y - 1.0),
    );
    if fill_rect.height() > 0.0 {
        painter.rect_filled(fill_rect, 0.0, accent.linear_multiply(0.8));
        painter.line_segment(
            [fill_rect.left_top(), fill_rect.right_top()],
            egui::Stroke::new(width_pct(scale, 0.0018518518), OFF_WHITE),
        );
    }

    // Value below the track: the setting, not what the host modulates it to
    painter.text(
        egui::pos2(cx, rect.max.y),
        egui::Align2::CENTER_BOTTOM,
        value_text(param.unmodulated_plain_value()),
        egui::FontId::proportional(font_size(scale, 0.0074074073)),
        accent,
    );
    track_rect
}

/// Output's value text: decibels, or "-inf dB" where the fader is silent.
fn output_text(gain: f32) -> String {
    let db = util::gain_to_db(gain);
    if db <= util::MINUS_INFINITY_DB {
        "-inf dB".to_string()
    } else {
        format!("{db:+.1} dB")
    }
}

/// Width's and Body's value text.
fn plain_text(value: f32) -> String {
    format!("{value:.2}")
}
