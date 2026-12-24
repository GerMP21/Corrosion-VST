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
    state.loaded_preset = params.loaded_preset.clone();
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
    let knob = nih_plug_egui::egui::pos2(widget.center().x, widget.min.y + widget.width() * 0.3);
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
    assert_eq!(
        state.selected_preset,
        Some(factory),
        "the new preset is selected"
    );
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
    let patch = crate::randomizer::randomize(crate::randomizer::RandomizerMode::Full, &mut noise);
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
    let selected = state.entry(state.selected_preset.unwrap());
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
    state.select(bass);
    let selected = state.preset_name(bass).to_string();
    std::fs::create_dir_all(dir.join("Basses")).unwrap();
    crate::presets::Preset::from_params("Deep Sub", &crate::params::CorrosionParams::default())
        .save(dir.join("Basses").join("deep.corrosion-preset"))
        .unwrap();
    assert_eq!(state.user_folders, [""]);
    state.refresh_user_presets_keeping_selection();
    assert_eq!(state.user_folders, ["", "Basses"]);
    assert_eq!(state.preset_name(state.selected_preset.unwrap()), selected);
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
    let entry = state.entry(state.selected_preset.unwrap());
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
    let params = crate::params::CorrosionParams::default();
    assert_eq!(state.export_file_name(&params), "Init", "nothing loaded");
    state.select(0);
    assert_eq!(
        state.export_file_name(&params),
        crate::presets::sanitize_file_name(state.preset_name(0))
    );
    state.save_name = "  My: Sound ".to_string();
    assert_eq!(state.export_file_name(&params), "My_ Sound");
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
        fn run(&mut self, events: Vec<egui::Event>, focused: bool) -> Vec<(String, egui::Pos2)> {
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
            - (super::super::KEYBOARD_STRIP_BASE_HEIGHT + super::super::KEYBOARD_STRIP_BASE_GAP)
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

/// The vertical faders' thumb and travel (`keep-fader-thumb-off-labels`).
mod vertical_fader {
    use nih_plug_egui::egui;
    use std::cell::Cell;

    /// A host that keeps the last normalized value set.
    #[derive(Default)]
    struct LastSet(Cell<Option<f32>>);

    // SAFETY: each test uses its recorder on its own thread only.
    unsafe impl Send for LastSet {}
    unsafe impl Sync for LastSet {}

    impl nih_plug::prelude::GuiContext for LastSet {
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
            normalized: f32,
        ) {
            self.0.set(Some(normalized));
        }
        unsafe fn raw_end_set_parameter(&self, _param: nih_plug::prelude::ParamPtr) {}
        fn get_state(&self) -> nih_plug::prelude::PluginState {
            unimplemented!("not used here")
        }
        fn set_state(&self, _state: nih_plug::prelude::PluginState) {}
    }

    /// What one fader drew: its thumb with the border, its track, and its
    /// texts (label, badge, value).
    struct Drawn {
        thumb: egui::Rect,
        track: egui::Rect,
        texts: Vec<(String, egui::Rect)>,
        /// The last value set over the frames (Snap is linear in 0..1).
        set: Option<f32>,
    }

    /// Draws Release Snap's fader at `value`, one frame per event list.
    fn draw(value: f32, scale: f32, frames: &[Vec<egui::Event>]) -> Drawn {
        let params = crate::params::CorrosionParams {
            release_snap: crate::params::release_snap_param(value),
            ..Default::default()
        };
        let gui = LastSet::default();
        let setter = nih_plug::prelude::ParamSetter::new(&gui);
        let ctx = crate::gui::editor::editor_test_context();
        super::super::apply_editor_style(&ctx, scale);
        let mut drawn = None;
        for (frame, events) in frames.iter().enumerate() {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(600.0, 600.0),
                )),
                time: Some(frame as f64 * 0.05),
                events: events.clone(),
                ..Default::default()
            };
            let output = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.add_space(100.0);
                    super::super::industrial_vfader(
                        ui,
                        "Snap",
                        &params.release_snap,
                        0.0,
                        1.0,
                        &setter,
                        super::super::SAFETY_YELLOW,
                        scale,
                    );
                });
            });
            let mut thumb = egui::Rect::NOTHING;
            let mut track = egui::Rect::NOTHING;
            let mut texts = Vec::new();
            for clipped in &output.shapes {
                match &clipped.shape {
                    // Fill and border are two shapes over the same rect.
                    egui::Shape::Rect(r) if r.fill == super::super::THUMB_BG => thumb = r.rect,
                    egui::Shape::Rect(r) if r.fill == super::super::CHARCOAL => track = r.rect,
                    egui::Shape::Text(t) => texts.push((
                        t.galley.job.text.clone(),
                        t.galley.rect.translate(t.pos.to_vec2()),
                    )),
                    _ => {}
                }
            }
            let border = super::super::width_pct(scale, 0.0018518518);
            drawn = Some((thumb.expand(border), track, texts));
        }
        let (thumb, track, texts) = drawn.expect("a frame");
        assert!(thumb.is_positive() && track.is_positive());
        Drawn {
            thumb,
            track,
            texts,
            set: gui.0.get(),
        }
    }

    fn at_rest(value: f32, scale: f32) -> Drawn {
        draw(value, scale, &[vec![], vec![]])
    }

    fn press(pos: egui::Pos2, pressed: bool) -> egui::Event {
        egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        }
    }

    /// The value after a click at `pos`.
    fn click(value: f32, pos: egui::Pos2) -> Option<f32> {
        draw(
            value,
            1.0,
            &[
                vec![],
                vec![egui::Event::PointerMoved(pos)],
                vec![press(pos, true)],
                vec![press(pos, false)],
            ],
        )
        .set
    }

    /// The value after a drag from `from` to `to`.
    fn drag(value: f32, from: egui::Pos2, to: egui::Pos2) -> Option<f32> {
        draw(
            value,
            1.0,
            &[
                vec![],
                vec![egui::Event::PointerMoved(from)],
                vec![press(from, true)],
                vec![egui::Event::PointerMoved(to)],
                vec![press(to, false)],
            ],
        )
        .set
    }

    /// Release Snap sits at its maximum by default, where the thumb used to
    /// cover its label; at the minimum it covered the value.
    #[test]
    fn the_thumb_covers_neither_the_label_nor_the_value() {
        for scale in [0.5, 0.75, 1.0, 1.5] {
            for value in [0.0, 0.25, 0.5, 1.0] {
                let drawn = at_rest(value, scale);
                assert!(
                    drawn.texts.iter().any(|(text, _)| text == "SNAP") && drawn.texts.len() >= 3,
                    "label, badge and value are drawn: {:?}",
                    drawn.texts
                );
                for (text, rect) in &drawn.texts {
                    assert!(
                        !drawn.thumb.intersects(*rect),
                        "scale {scale}, value {value}: thumb {:?} over {text:?} {rect:?}",
                        drawn.thumb
                    );
                }
            }
        }
    }

    /// Clicking or dragging puts the thumb's centre at the pointer.
    #[test]
    fn the_thumb_follows_the_pointer() {
        let track = at_rest(0.5, 1.0).track;
        for share in [0.2, 0.4, 0.7] {
            let target = track.center_top() + egui::vec2(0.0, share * track.height());
            for set in [click(0.5, target), drag(0.5, track.center(), target)] {
                let value = set.expect("the value changed");
                let thumb = at_rest(value, 1.0).thumb.center();
                assert!(
                    (thumb.y - target.y).abs() < 0.1,
                    "share {share}: thumb at {}, pointer at {}",
                    thumb.y,
                    target.y
                );
            }
        }
    }

    /// Past either end of the track the parameter is at exactly its limit.
    #[test]
    fn dragging_past_an_end_reaches_the_limit() {
        let track = at_rest(0.5, 1.0).track;
        let above = track.center_top() - egui::vec2(0.0, 40.0);
        let below = track.center_bottom() + egui::vec2(0.0, 40.0);
        assert_eq!(drag(0.5, track.center(), above), Some(1.0));
        assert_eq!(drag(0.5, track.center(), below), Some(0.0));
    }
}

/// The name the preset browser shows (`show-loaded-preset-name`).
mod loaded_preset {
    /// Every text of a new editor on `params`.
    fn shown(params: &crate::params::CorrosionParams) -> Vec<String> {
        super::texts_with_pointer_at(params, None)
    }

    #[test]
    fn a_new_instance_shows_init() {
        let texts = shown(&crate::params::CorrosionParams::default());
        assert!(
            !texts.iter().any(|t| t.starts_with("Bass / ")),
            "no preset was loaded: {texts:?}"
        );
        assert!(texts.iter().any(|t| t == "Init"), "{texts:?}");
    }

    use crate::params::CorrosionParams;
    use crate::presets::LoadedPreset;

    fn loaded(folder: &[&str], name: &str) -> LoadedPreset {
        LoadedPreset {
            folder: folder.iter().map(|f| f.to_string()).collect(),
            name: name.to_string(),
        }
    }

    /// An editor state on `params`, as the plugin window builds it, with a
    /// fresh user folder.
    fn state_on(
        params: &CorrosionParams,
        tag: &str,
    ) -> (super::super::EditorUiState, std::path::PathBuf) {
        let (mut state, dir) = super::state_with_user_dir(tag);
        state.loaded_preset = params.loaded_preset.clone();
        state.sync_selection();
        (state, dir)
    }

    #[test]
    fn nothing_is_selected_before_a_load() {
        let params = CorrosionParams::default();
        let (state, dir) = state_on(&params, "none");
        assert_eq!(state.selected_preset, None);
        // The arrows start at the bank's ends.
        assert_eq!(state.arrow_target(1), 0);
        assert_eq!(state.arrow_target(-1), state.factory_presets.len() - 1);
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// A kit's pads are part of the sound. (A changed parameter is checked
    /// in `web/engine/tests/bridge.rs`: only the web build can set one
    /// outside a host.)
    #[test]
    fn a_sound_from_no_preset_is_unsaved() {
        let params = CorrosionParams::default();
        assert!(crate::presets::is_default_patch(&params));
        let pad = crate::kit::KitPad::from_params(36, &params, 0, 0.0);
        params.kit.write().unwrap().set(pad);
        assert!(shown(&params).iter().any(|t| t == "Unsaved sound"));
    }

    #[test]
    fn a_loaded_preset_is_named_and_highlighted() {
        let params = CorrosionParams::default();
        let (mut state, dir) = state_on(&params, "loaded");
        let index = (0..state.preset_count())
            .find(|&i| state.entry(i).folder == ["Experimental", "Bow"])
            .unwrap();
        state.select(index);
        let expected = loaded(&["Experimental", "Bow"], state.preset_name(index));
        assert_eq!(*params.loaded_preset.read().unwrap(), Some(expected));
        // Another editor on the same parameters (the window reopened).
        let (reopened, dir2) = state_on(&params, "reopened");
        assert_eq!(reopened.selected_preset, Some(index));
        std::fs::remove_dir_all(dir).unwrap();
        std::fs::remove_dir_all(dir2).unwrap();
    }

    /// The host restores another state while the editor is open.
    #[test]
    fn a_restored_name_replaces_the_shown_one() {
        let params = CorrosionParams::default();
        let (mut state, dir) = state_on(&params, "restore");
        state.select(3);
        let other = state.entry(20).clone();
        *params.loaded_preset.write().unwrap() = Some(LoadedPreset {
            folder: other.folder,
            name: other.name,
        });
        state.sync_selection();
        assert_eq!(state.selected_preset, Some(20));
        *params.loaded_preset.write().unwrap() = None;
        state.sync_selection();
        assert_eq!(state.selected_preset, None);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_missing_preset_keeps_its_name() {
        let params = CorrosionParams::default();
        *params.loaded_preset.write().unwrap() = Some(loaded(&["User", "Gone"], "Old Friend"));
        let texts = shown(&params);
        assert!(
            texts.iter().any(|t| t == "User / Gone / Old Friend"),
            "{texts:?}"
        );
        let (state, dir) = state_on(&params, "missing");
        assert_eq!(state.selected_preset, None);
        assert_eq!(state.export_file_name(&params), "Old Friend");
        assert_eq!(state.arrow_target(1), 0);
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Two user presets of the same name in one folder: the arrows still
    /// step past the second.
    #[test]
    fn the_arrows_pass_presets_of_the_same_name() {
        let params = CorrosionParams::default();
        let (mut state, dir) = state_on(&params, "twins");
        for file in ["a", "b", "c"] {
            let name = if file == "c" { "Zed" } else { "Twin" };
            super::preset_file(&dir, &format!("{file}.corrosion-preset"), name);
        }
        state.refresh_user_presets();
        let first = state.factory_presets.len();
        state.select(first);
        let mut seen = Vec::new();
        for _ in 0..3 {
            let next = state.arrow_target(1);
            state.select(next);
            state.sync_selection();
            seen.push(state.selected_preset.unwrap());
        }
        seen.sort_unstable();
        assert_eq!(seen, [first, first + 1, first + 2]);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

/// The header's Output, Width and Body faders, drawn by the whole editor
/// (`output-meter-and-fader-taper`).
mod header_faders {
    use super::super::EditorUiState;
    use crate::params::{output_param, CorrosionParams};
    use nih_plug::prelude::{util, Param, ParamPtr};
    use nih_plug_egui::egui;

    /// A host stand-in that remembers what was set, per frame.
    #[derive(Default)]
    struct Recorder(std::sync::Mutex<Vec<(ParamPtr, f32)>>);

    // SAFETY: the pointers are only compared.
    unsafe impl Send for Recorder {}
    unsafe impl Sync for Recorder {}

    impl nih_plug::prelude::GuiContext for Recorder {
        fn plugin_api(&self) -> nih_plug::prelude::PluginApi {
            nih_plug::prelude::PluginApi::Clap
        }
        fn request_resize(&self) -> bool {
            false
        }
        unsafe fn raw_begin_set_parameter(&self, _param: ParamPtr) {}
        unsafe fn raw_set_parameter_normalized(&self, param: ParamPtr, normalized: f32) {
            self.0.lock().unwrap().push((param, normalized));
        }
        unsafe fn raw_end_set_parameter(&self, _param: ParamPtr) {}
        fn get_state(&self) -> nih_plug::prelude::PluginState {
            unimplemented!("not used here")
        }
        fn set_state(&self, _state: nih_plug::prelude::PluginState) {}
    }

    /// What one header fader drew in the last frame.
    pub(super) struct Fader {
        pub cell: egui::Rect,
        pub track: egui::Rect,
        /// The filled share of the track (0 empty, 1 full).
        pub share: f32,
        /// Every filled rectangle inside the cell beside the track.
        pub beside: Vec<(egui::Rect, egui::Color32)>,
    }

    pub(super) struct Drawn {
        /// Output, Width, Body.
        pub faders: [Fader; 3],
        pub texts: Vec<(String, egui::Rect)>,
        pub lines: Vec<[egui::Pos2; 2]>,
        /// Whether the frame asked for another one at once.
        pub repaints: bool,
        /// The last normalized value set in each frame.
        pub set: Vec<Option<(ParamPtr, f32)>>,
    }

    /// One frame's input.
    #[derive(Clone, Default)]
    pub(super) struct Frame {
        pub events: Vec<egui::Event>,
        pub shift: bool,
        pub time: Option<f64>,
    }

    pub(super) fn draw_with(
        ctx: &egui::Context,
        state: &mut EditorUiState,
        params: &CorrosionParams,
        scale: f32,
        frames: &[Frame],
    ) -> Drawn {
        let gui = Recorder::default();
        let setter = nih_plug::prelude::ParamSetter::new(&gui);
        super::super::apply_editor_style(ctx, scale);
        let mut set = Vec::new();
        let mut last = None;
        for (index, frame) in frames.iter().enumerate() {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(
                        super::super::editor_width(scale),
                        super::super::BASE_EDITOR_HEIGHT as f32 * scale,
                    ),
                )),
                time: Some(frame.time.unwrap_or(index as f64 * 0.05)),
                modifiers: egui::Modifiers {
                    shift: frame.shift,
                    ..Default::default()
                },
                events: frame.events.clone(),
                ..Default::default()
            };
            last = Some(ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    super::super::render_ui(ui, params, &setter, state, scale);
                });
            }));
            set.push(gui.0.lock().unwrap().drain(..).last());
        }
        let output = last.expect("a frame");
        let mut fills = Vec::new();
        let mut texts = Vec::new();
        let mut lines = Vec::new();
        for clipped in &output.shapes {
            match &clipped.shape {
                egui::Shape::LineSegment { points, .. } => lines.push(*points),
                egui::Shape::Rect(r) if r.fill != egui::Color32::TRANSPARENT => {
                    fills.push((r.rect, r.fill))
                }
                egui::Shape::Text(t) => texts.push((
                    t.galley.job.text.clone(),
                    t.galley.rect.translate(t.pos.to_vec2()),
                )),
                _ => {}
            }
        }
        let fader = |ptr: ParamPtr| {
            let (_, cell) = super::super::DRAWN_BADGES
                .with(|badges| badges.borrow().get(&ptr).copied())
                .expect("the header draws the fader");
            let inside: Vec<_> = fills
                .iter()
                .filter(|(rect, _)| cell.contains_rect(*rect))
                .copied()
                .collect();
            let centred = |rect: &egui::Rect| (rect.center().x - cell.center().x).abs() < 0.5;
            let track = inside
                .iter()
                .find(|(rect, fill)| centred(rect) && *fill == super::super::RECESSED_BG)
                .expect("a track")
                .0;
            let top = inside
                .iter()
                .find(|(rect, fill)| centred(rect) && *fill != super::super::RECESSED_BG)
                .map_or(track.max.y, |(rect, _)| rect.min.y);
            Fader {
                cell,
                track,
                share: (track.max.y - top) / track.height(),
                beside: inside
                    .into_iter()
                    .filter(|(rect, _)| !centred(rect))
                    .collect(),
            }
        };
        Drawn {
            faders: [
                fader(params.output.as_ptr()),
                fader(params.width.as_ptr()),
                fader(params.body.as_ptr()),
            ],
            texts,
            lines,
            repaints: output.viewport_output[&egui::ViewportId::ROOT]
                .repaint_delay
                .is_zero(),
            set,
        }
    }

    fn draw(params: &CorrosionParams, scale: f32, frames: &[Frame]) -> Drawn {
        let ctx = crate::gui::editor::editor_test_context();
        draw_with(&ctx, &mut super::dot_state(), params, scale, frames)
    }

    fn at_rest(params: &CorrosionParams, scale: f32) -> Drawn {
        draw(params, scale, &[Frame::default(), Frame::default()])
    }

    fn with_output(db: f32) -> CorrosionParams {
        CorrosionParams {
            output: output_param(util::db_to_gain(db)),
            ..Default::default()
        }
    }

    fn moved(pos: egui::Pos2, shift: bool) -> Frame {
        Frame {
            events: vec![egui::Event::PointerMoved(pos)],
            shift,
            time: None,
        }
    }

    fn button(pos: egui::Pos2, pressed: bool, shift: bool) -> Frame {
        Frame {
            events: vec![egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers {
                    shift,
                    ..Default::default()
                },
            }],
            shift,
            time: None,
        }
    }

    /// The point on `track` at `share` of its travel.
    fn at(track: egui::Rect, share: f32) -> egui::Pos2 {
        egui::pos2(track.center().x, track.max.y - share * track.height())
    }

    /// Spec "Where levels sit": the fader is where the host shows Output.
    #[test]
    fn output_sits_where_the_host_shows_it() {
        for (db, expected) in [(-20.0, 0.44), (0.0, 0.575), (20.0, 0.76), (40.0, 1.0)] {
            let params = with_output(db);
            let share = at_rest(&params, 1.0).faders[0].share;
            assert!(
                (share - expected).abs() < 0.01,
                "{db} dB drawn at {share:.3}, expected {expected}"
            );
            assert!((share - params.output.unmodulated_normalized_value()).abs() < 0.01);
        }
    }

    /// Spec "Click": the clicked share is the host's position, and past the
    /// ends Output is at exactly its limits.
    #[test]
    fn clicking_output_sets_the_hosts_position() {
        let params = with_output(6.0);
        let track = at_rest(&params, 1.0).faders[0].track;
        let click = |pos| {
            let frames = [
                Frame::default(),
                moved(pos, false),
                button(pos, true, false),
                button(pos, false, false),
            ];
            let set = draw(&params, 1.0, &frames).set.into_iter().flatten().last();
            let (ptr, normalized) = set.expect("the click set a value");
            assert_eq!(ptr, params.output.as_ptr());
            normalized
        };
        for share in [0.2, 0.575, 0.9] {
            let set = click(at(track, share));
            assert!((set - share).abs() < 1e-3, "clicked {share}, set {set}");
        }
        assert_eq!(params.output.preview_plain(click(at(track, 1.02))), 100.0);
        assert_eq!(params.output.preview_plain(click(at(track, -0.02))), 0.0);
    }

    /// Width and Body are linear: they stay where they were.
    #[test]
    fn width_and_body_stay_where_they_were() {
        for (width, body) in [(-2.0, 0.0), (1.0, 2.62), (3.0, 5.0)] {
            let params = CorrosionParams {
                width: crate::params::width_param(width),
                body: crate::params::body_param(body),
                ..Default::default()
            };
            let drawn = at_rest(&params, 1.0);
            // An empty fill isn't drawn, and its frame takes the last point.
            for (fader, share) in [(1, (width + 2.0) / 5.0), (2, body / 5.0)] {
                let shown = drawn.faders[fader].share;
                assert!((shown - share).abs() < 0.02, "{shown} against {share}");
            }
        }
    }

    /// Specs "Values on a new instance" and "Every UI Scale".
    #[test]
    fn each_fader_shows_its_value_in_its_own_cell() {
        for (params, values) in [
            (CorrosionParams::default(), ["+20.0 dB", "0.50", "0.00"]),
            (with_output(-200.0), ["-inf dB", "0.50", "0.00"]),
            // The longest text the fader shows.
            (with_output(-58.8), ["-58.8 dB", "0.50", "0.00"]),
        ] {
            for scale in [0.5, 0.75, 1.0, 1.5] {
                let drawn = at_rest(&params, scale);
                for (fader, value) in drawn.faders.iter().zip(values) {
                    let inside: Vec<_> = drawn
                        .texts
                        .iter()
                        .filter(|(_, rect)| fader.cell.contains(rect.center()))
                        .collect();
                    let text = inside
                        .iter()
                        .find(|(text, _)| text == value)
                        .unwrap_or_else(|| panic!("no {value:?} at {scale}: {inside:?}"));
                    assert!(
                        fader.cell.contains_rect(text.1),
                        "{value} {:?} outside {:?} at {scale}",
                        text.1,
                        fader.cell
                    );
                    assert!(!text.1.intersects(fader.track), "{value} over the track");
                    assert_eq!(inside.len(), 3, "label, badge and value: {inside:?}");
                }
            }
        }
    }

    /// The frames of a drag from `from`, through `moves` (position, Shift).
    fn drag(from: egui::Pos2, shift: bool, moves: &[(egui::Pos2, bool)]) -> Vec<Frame> {
        let mut frames = vec![
            Frame::default(),
            moved(from, shift),
            button(from, true, shift),
        ];
        frames.extend(moves.iter().map(|(pos, shift)| moved(*pos, *shift)));
        frames
    }

    /// Spec "Fine drag".
    #[test]
    fn shift_drag_moves_a_tenth_of_the_travel() {
        let params = with_output(0.0);
        let track = at_rest(&params, 1.0).faders[0].track;
        let start = params.output.unmodulated_normalized_value();
        // Pressed far from the fader's position: it doesn't jump there.
        let from = at(track, 0.2);
        let to = from - egui::vec2(0.0, 10.0);
        let set = draw(&params, 1.0, &drag(from, true, &[(to, true)])).set;
        let (_, value) = set.into_iter().flatten().last().expect("it moved");
        let expected = start + 1.0 / track.height();
        assert!(
            (value - expected).abs() < 1e-4,
            "moved from {start} to {value}, expected {expected}"
        );
    }

    /// Without Shift the fader goes to the pointer, as before.
    #[test]
    fn a_plain_drag_follows_the_pointer() {
        let params = with_output(0.0);
        let track = at_rest(&params, 1.0).faders[0].track;
        let frames = drag(at(track, 0.2), false, &[(at(track, 0.7), false)]);
        let set = draw(&params, 1.0, &frames).set;
        let (_, value) = set.into_iter().flatten().last().expect("it moved");
        assert!((value - 0.7).abs() < 1e-3, "{value}");
    }

    /// The Cutoff knob, over a skewed parameter too, sits where the host
    /// shows it: 5015 Hz is half its travel, 1000 Hz about 22 %.
    #[test]
    fn the_cutoff_knob_follows_its_taper() {
        let with_cutoff = |hz| CorrosionParams {
            filter_cutoff: crate::params::filter_cutoff_param(hz),
            ..Default::default()
        };
        let knob = |params: &CorrosionParams, frames: &[Frame]| {
            let drawn = draw(params, 1.0, frames);
            let (_, cell) = super::super::DRAWN_BADGES
                .with(|badges| badges.borrow().get(&params.filter_cutoff.as_ptr()).copied())
                .expect("the Cutoff knob is drawn");
            (drawn, cell)
        };
        for (hz, share) in [
            (20.0, 0.0),
            (1000.0, 0.2215),
            (5015.0, 0.5),
            (20_000.0, 1.0f32),
        ] {
            let (drawn, cell) = knob(&with_cutoff(hz), &[Frame::default(), Frame::default()]);
            let [from, to] = *drawn
                .lines
                .iter()
                .find(|line| line.iter().all(|point| cell.contains(*point)))
                .expect("the knob's marker");
            let along = to - from;
            // The marker turns from -135 to +135 degrees, 0 straight up.
            let angle = along.x.atan2(-along.y).to_degrees();
            assert!(
                (angle - (share * 270.0 - 135.0)).abs() < 0.5,
                "{hz} Hz at {angle} degrees"
            );
        }

        // The whole travel is 150 points at 100 %: half of it from the bottom.
        let params = with_cutoff(20.0);
        let (_, cell) = knob(&params, &[Frame::default()]);
        let from = cell.center_top() + egui::vec2(0.0, 10.0);
        // A knob counts from where egui recognizes the drag.
        let start = from - egui::vec2(0.0, 10.0);
        let to = start - egui::vec2(0.0, 75.0);
        let (drawn, _) = knob(&params, &drag(from, false, &[(start, false), (to, false)]));
        let (ptr, value) = drawn.set.into_iter().flatten().last().expect("it moved");
        assert_eq!(ptr, params.filter_cutoff.as_ptr());
        assert!((value - 0.5).abs() < 0.01, "dragged to {value}");
    }

    /// Spec "Shift pressed mid-drag".
    #[test]
    fn changing_shift_mid_drag_does_not_jump() {
        let params = with_output(0.0);
        let track = at_rest(&params, 1.0).faders[0].track;
        let (from, far) = (at(track, 0.3), at(track, 0.8));
        let near = at(track, 0.5);
        let set = draw(
            &params,
            1.0,
            &drag(
                from,
                false,
                &[
                    (far, false),
                    (far, true),
                    (near, true),
                    (near, false),
                    (at(track, 0.4), false),
                ],
            ),
        )
        .set;
        let value = |frame: usize| set[frame].expect("the drag sets a value").1;
        let steps = [value(3), value(4), value(5), value(6), value(7)];
        for (got, expected) in steps.iter().zip([0.8, 0.8, 0.77, 0.77, 0.67]) {
            assert!((got - expected).abs() < 1e-3, "{steps:?}");
        }
    }
}

/// The output level meter beside the OUTPUT fader
/// (`output-meter-and-fader-taper`).
mod output_meter {
    use super::super::output_meter::OutputMeterView;
    use super::super::{EditorUiState, DANGER_RED, RECESSED_BG, SAFETY_YELLOW};
    use super::header_faders::{draw_with, Drawn, Frame};
    use crate::dsp::{OutputLevels, OutputMeter};
    use nih_plug::prelude::util::db_to_gain;
    use nih_plug_egui::egui;
    use std::sync::Arc;

    struct Harness {
        ctx: egui::Context,
        state: EditorUiState,
        meter: Arc<OutputMeter>,
        params: crate::params::CorrosionParams,
    }

    /// One bar: its level in dBFS and its colour (`None` when empty).
    type Bar = (f32, Option<egui::Color32>);

    impl Harness {
        fn new() -> Self {
            let meter = Arc::new(OutputMeter::new());
            let mut state = super::dot_state();
            state.output_meter = OutputMeterView::new(meter.clone());
            Self {
                ctx: crate::gui::editor::editor_test_context(),
                state,
                meter,
                params: Default::default(),
            }
        }

        fn publish(&self, left_db: f32, right_db: f32, over_ceiling_db: f32) {
            self.meter.publish(OutputLevels {
                left: db_to_gain(left_db),
                right: db_to_gain(right_db),
                over_ceiling_db,
            });
        }

        fn frame(&mut self, time: f64) -> Drawn {
            let frame = Frame {
                time: Some(time),
                ..Default::default()
            };
            draw_with(&self.ctx, &mut self.state, &self.params, 1.0, &[frame])
        }

        /// The left and right bars of a frame drawn at `time`.
        fn bars(&mut self, time: f64) -> [Bar; 2] {
            bars(&self.frame(time))
        }
    }

    fn bars(drawn: &Drawn) -> [Bar; 2] {
        let fader = &drawn.faders[0];
        let side = |left: bool| {
            let mine: Vec<_> = fader
                .beside
                .iter()
                .filter(|(rect, _)| (rect.center().x < fader.track.center().x) == left)
                .collect();
            let slot = mine
                .iter()
                .find(|(_, fill)| *fill == RECESSED_BG)
                .expect("the bar's place is drawn")
                .0;
            let bar = mine.iter().find(|(_, fill)| *fill != RECESSED_BG);
            let share = bar.map_or(0.0, |(rect, _)| rect.height() / slot.height());
            (-60.0 + 60.0 * share, bar.map(|(_, fill)| *fill))
        };
        [side(true), side(false)]
    }

    /// Spec "Known level".
    #[test]
    fn the_bars_stand_at_the_published_levels() {
        let mut harness = Harness::new();
        harness.publish(-12.0, -24.0, 0.0);
        let [left, right] = harness.bars(0.0);
        assert!((left.0 + 12.0).abs() < 0.5, "left at {:.2} dB", left.0);
        assert!((right.0 + 24.0).abs() < 0.5, "right at {:.2} dB", right.0);
        assert_eq!(
            (left.1, right.1),
            (Some(SAFETY_YELLOW), Some(SAFETY_YELLOW))
        );
    }

    /// Specs "Output pushed into the limiter" and "Under the ceiling".
    #[test]
    fn the_bars_turn_red_while_the_limiter_cuts() {
        let colour = |over: f32| {
            let mut harness = Harness::new();
            // The diode stage clipping hard has no say.
            harness.state.diode_meter.publish(12.0);
            harness.publish(-0.3, -0.3, over);
            harness.bars(0.0)[0].1.expect("a lit bar")
        };
        assert_eq!(colour(0.0), SAFETY_YELLOW);
        assert_eq!(colour(0.1), SAFETY_YELLOW);
        // Redder with every dB: yellow and red differ most in green.
        let greens = [0.0, 0.2, 2.0, 4.0, 6.0].map(|over| colour(over).g());
        assert!(greens.windows(2).all(|w| w[1] < w[0]), "{greens:?}");
        assert_eq!(colour(6.0), DANGER_RED);
        assert_eq!(colour(30.0), DANGER_RED);
    }

    /// Spec "Short peak".
    #[test]
    fn a_short_peak_falls_at_twenty_db_a_second() {
        let mut harness = Harness::new();
        harness.publish(0.0, 0.0, 6.0);
        assert!(harness.bars(0.0)[0].0 > -0.5);
        let mut last = Vec::new();
        for frame in 1..=60 {
            last = harness.bars(f64::from(frame) / 60.0).to_vec();
        }
        assert!(
            (last[0].0 + 20.0).abs() < 1.0,
            "{:.2} dB after 1 s",
            last[0].0
        );
        assert_eq!(last[0].1, Some(SAFETY_YELLOW), "the red fell too");
    }

    /// Spec "Silence": empty, still in view, and no more redraws.
    #[test]
    fn the_meter_rests_after_silence() {
        let mut harness = Harness::new();
        harness.publish(0.0, -10.0, 6.0);
        harness.frame(0.0);
        assert!(harness.frame(0.1).repaints, "falling bars keep redrawing");
        harness.frame(5.0);
        let drawn = harness.frame(5.1);
        assert_eq!(bars(&drawn), [(-60.0, None), (-60.0, None)]);
        assert!(!drawn.repaints, "the resting meter asks for redraws");
    }

    /// Spec "Window opened after a loud passage": what was published while
    /// the window was closed, and what it showed before, are dropped.
    #[test]
    fn the_meter_starts_empty_when_the_window_opens() {
        let mut harness = Harness::new();
        harness.publish(0.0, 0.0, 6.0);
        harness.frame(0.0);
        harness.publish(0.0, 0.0, 6.0);
        harness.state.output_meter.reopened();
        assert_eq!(harness.bars(0.1), [(-60.0, None), (-60.0, None)]);
    }

    /// The bars stay inside OUTPUT's cell, clear of its track and texts.
    #[test]
    fn the_bars_fit_beside_the_track() {
        for scale in [0.5, 0.75, 1.0, 1.5] {
            let mut harness = Harness::new();
            harness.publish(0.0, 0.0, 0.0);
            let drawn = draw_with(
                &harness.ctx,
                &mut harness.state,
                &harness.params,
                scale,
                &[Frame::default()],
            );
            let fader = &drawn.faders[0];
            assert_eq!(fader.beside.len(), 4, "two places and two bars");
            for (rect, _) in &fader.beside {
                assert!(!rect.intersects(fader.track));
                for (text, at) in &drawn.texts {
                    assert!(!rect.intersects(*at), "bar over {text:?} at {scale}");
                }
            }
        }
    }
}
