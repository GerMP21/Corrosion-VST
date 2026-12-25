//! The editor's own widgets: knobs, faders, combo boxes, ⓘ badges, panels and
//! headings.

use super::*;

/// Paint a decorative screw head at the given position.
pub(super) fn paint_screw(painter: &egui::Painter, center: egui::Pos2, radius: f32) {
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

/// The share of a control's travel (0 to 1) `value` sits at, over
/// `min..max`. A control over the parameter's whole range follows the
/// parameter's own taper, so it sits where the host's position does.
fn share_of(param: &FloatParam, value: f32, min: f32, max: f32) -> f32 {
    if spans_own_range(param, min, max) {
        param.preview_normalized(value)
    } else if (max - min).abs() > f32::EPSILON {
        ((value - min) / (max - min)).clamp(0.0, 1.0)
    } else {
        0.5
    }
}

/// The value at `share` of the travel: the inverse of `share_of`.
fn value_at_share(param: &FloatParam, share: f32, min: f32, max: f32) -> f32 {
    if spans_own_range(param, min, max) {
        param.preview_plain(share)
    } else {
        min + share * (max - min)
    }
}

/// Whether `min..max` is the parameter's whole range.
fn spans_own_range(param: &FloatParam, min: f32, max: f32) -> bool {
    param.preview_plain(0.0) == min && param.preview_plain(1.0) == max
}

/// Industrial knob widget. Returns response.
pub(super) fn industrial_knob(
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
pub(super) fn industrial_knob_text(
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
            start_share: share_of(param, display_value, min, max),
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
            let share = knob_drag_value(
                drag_state.start_share,
                pointer.y - drag_state.start_pointer_y,
                0.0,
                1.0,
                scale,
            );
            let new_value = value_at_share(param, share, min, max);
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

    let normalized = share_of(param, display_value, min, max);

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

pub(super) fn knob_drag_value(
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
pub(super) fn industrial_fader(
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
pub(super) enum FaderText {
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
pub(super) fn fader_value_text(param: &FloatParam, min: f32, max: f32, text: FaderText) -> String {
    if text != FaderText::Plain {
        param.normalized_value_to_string(param.unmodulated_normalized_value(), false)
    } else {
        format_value(param.value(), min, max)
    }
}

/// `industrial_fader`, showing the parameter's own display string unless
/// `text` is `Plain` (`h05-expose-missing-gui-controls`).
#[allow(clippy::too_many_arguments)]
pub(super) fn industrial_fader_text(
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

/// Where a vertical fader's track starts, below its label, as a share of
/// the layout height (was 0.0208; lowered to clear the label, maintainer
/// 2026-11-13).
const VFADER_TRACK_TOP: f32 = 0.028645834;

/// The same for the header's faders (was 0.0182).
pub(super) const GLOBAL_VFADER_TRACK_TOP: f32 = 0.026041668;

/// The travel of a vertical fader's thumb. The thumb stays inside the track,
/// so it never covers the label above or the value below. Drawing, dragging
/// and clicking share this mapping.
struct ThumbTravel {
    /// The thumb centre's y at the maximum.
    top: f32,
    /// The distance down to its y at the minimum.
    length: f32,
}

impl ThumbTravel {
    fn new(track_top: f32, track_height: f32, thumb_height: f32) -> Self {
        Self {
            top: track_top + thumb_height * 0.5,
            length: (track_height - thumb_height).max(f32::EPSILON),
        }
    }

    /// The thumb centre's y at `share` of the range (0 the minimum).
    fn y_at(&self, share: f32) -> f32 {
        self.top + (1.0 - share) * self.length
    }

    /// The share of the range with the thumb's centre at `y`, clamped to it.
    fn share_at(&self, y: f32) -> f32 {
        (1.0 - (y - self.top) / self.length).clamp(0.0, 1.0)
    }
}

/// Industrial vertical fader for envelope parameters.
pub(super) fn industrial_vfader(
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

    let track_top = rect.min.y + height_pct(scale, VFADER_TRACK_TOP);
    let travel = ThumbTravel::new(track_top, track_height, thumb_height);

    // Drag and click: the thumb's centre goes to the pointer.
    if response.drag_started() || response.clicked() {
        setter.begin_set_parameter(param);
    }
    if response.dragged() || response.clicked() {
        if let Some(pointer) = response.interact_pointer_pos() {
            let new_value = min + travel.share_at(pointer.y) * (max - min);
            if (new_value - value).abs() > f32::EPSILON {
                setter.set_parameter(param, new_value);
            }
        }
    }
    if response.drag_stopped() || response.clicked() {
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

    // Fill from the bottom to the thumb's centre
    let thumb_y = travel.y_at(normalized);
    let fill_rect = egui::Rect::from_min_max(
        egui::pos2(track_rect.min.x + 1.0, thumb_y),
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
pub(super) fn industrial_combo(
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

/// Paints `text` and a help badge right of it as one unit, placed by `align`
/// at `pos`. Hovering the badge, and only the badge, shows `help`.
#[allow(clippy::too_many_arguments)]
pub(super) fn paint_label_with_badge(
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
        egui::FontId::proportional(radius * 1.4 * crate::gui::fonts::UI_EM_SCALE),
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
pub(super) fn recessed_panel(scale: f32) -> egui::Frame {
    egui::Frame::new()
        .fill(RECESSED_BG)
        .inner_margin(egui::Margin::same(width_pct(scale, 0.005555556) as i8))
        .stroke(egui::Stroke::new(
            1.0,
            egui::Color32::from_rgb(0x22, 0x22, 0x22),
        ))
}

/// Draw a metal panel frame.
pub(super) fn metal_panel(scale: f32) -> egui::Frame {
    egui::Frame::new()
        .fill(egui::Color32::from_rgb(0x2A, 0x2A, 0x2A))
        .inner_margin(egui::Margin::same(width_pct(scale, 0.0074074073) as i8))
        .stroke(egui::Stroke::new(1.0, STEEL_LIGHT))
}

/// Draw a section heading with accent color.
pub(super) fn section_heading(ui: &mut egui::Ui, text: &str, accent: egui::Color32, scale: f32) {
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
