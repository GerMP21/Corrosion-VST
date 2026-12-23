//! The Exciter column: the model, its own controls, the force envelope of its
//! family and the Gesture Modifiers.

use super::*;

pub(super) fn render_exciter_column(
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
