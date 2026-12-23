//! The Processing column (filter, drive, Dispersion, Space and the brickwall
//! panel), the macro strip and the footer.

use super::*;

pub(super) fn render_processing_column(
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
pub(super) fn render_macro_strip(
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

pub(super) fn render_footer(ui: &mut egui::Ui, scale: f32) {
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
