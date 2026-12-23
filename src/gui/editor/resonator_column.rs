//! The Resonator column: the object and its controls.

use super::*;

pub(super) fn render_resonator_column(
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
