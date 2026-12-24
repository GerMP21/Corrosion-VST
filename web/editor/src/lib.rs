//! Corrosion's editor in a web page (`add-web-app`): the plugin's egui
//! editor drawn by eframe into a `<canvas>`, with an [`EditorBridge`] as its
//! host. Each frame's changes go to the page as one command batch (the page
//! posts it to the engine's AudioWorklet); the engine's reports come back
//! through [`push_report`]. The page also hands over its stored user
//! presets and the session, and persists what the editor saves.

use std::cell::RefCell;
use std::sync::Arc;

use corrosion::dsp::{DiodeMeter, OutputMeter};
use corrosion::gui::WebEditor;
use corrosion::gui_notes::EditorNotes;
use corrosion::presets::browser::{self, BrowserPreset};
use corrosion::presets::LoadedPreset;
use corrosion::web::EditorBridge;
use corrosion::{CorrosionParams, Preset};
use wasm_bindgen::prelude::*;

/// What the page's calls leave for the editor's next frame.
#[derive(Default)]
struct Inbox {
    reports: Vec<Vec<u8>>,
    release_keys: bool,
    refresh_presets: bool,
    load: Option<Preset>,
    message: Option<(String, bool)>,
}

thread_local! {
    static INBOX: RefCell<Inbox> = RefCell::new(Inbox::default());
    /// The editor's parameters, for `current_preset_json`.
    static PARAMS: RefCell<Option<Arc<CorrosionParams>>> = const { RefCell::new(None) };
    /// Whether the last frame had the pointer over a popup or menu, for
    /// [`wants_wheel`].
    static WANTS_WHEEL: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// The last frame's sizing factors, for [`content_height_css`] and
    /// [`editor_metrics`].
    static METRICS: std::cell::Cell<Metrics> = const { std::cell::Cell::new(Metrics::ZERO) };
}

/// One frame's sizing factors (`fix-web-canvas-dpr`).
#[derive(Clone, Copy)]
struct Metrics {
    /// The editor's whole height, in egui points.
    content_points: f32,
    pixels_per_point: f32,
    zoom_factor: f32,
    device_pixel_ratio: f32,
    screen_width_points: f32,
}

impl Metrics {
    const ZERO: Self = Self {
        content_points: 0.0,
        pixels_per_point: 0.0,
        zoom_factor: 0.0,
        device_pixel_ratio: 0.0,
        screen_width_points: 0.0,
    };

    /// The editor's whole height in CSS pixels: points to physical pixels,
    /// then physical pixels to CSS pixels.
    fn content_css(&self) -> f32 {
        if self.device_pixel_ratio > 0.0 {
            self.content_points * self.pixels_per_point / self.device_pixel_ratio
        } else {
            0.0
        }
    }
}

fn with_inbox<T>(f: impl FnOnce(&mut Inbox) -> T) -> T {
    INBOX.with(|inbox| f(&mut inbox.borrow_mut()))
}

struct CorrosionApp {
    bridge: EditorBridge,
    editor: WebEditor,
    post: js_sys::Function,
    /// The canvas, sized to the editor's height so the page scrolls rather
    /// than the editor.
    canvas: web_sys::HtmlCanvasElement,
    /// The canvas height last set, in CSS pixels.
    canvas_height: f32,
}

/// Name the preset the sound came from, for the preset browser.
fn set_loaded(params: &CorrosionParams, loaded: Option<LoadedPreset>) {
    *params
        .loaded_preset
        .write()
        .unwrap_or_else(|e| e.into_inner()) = loaded;
}

impl CorrosionApp {
    fn new(
        canvas: web_sys::HtmlCanvasElement,
        post: js_sys::Function,
        seed: u32,
        session: Option<Preset>,
        loaded: Option<LoadedPreset>,
    ) -> Self {
        let params = Arc::new(CorrosionParams::default());
        let notes = Arc::new(EditorNotes::new());
        let diode_meter = Arc::new(DiodeMeter::new());
        let output_meter = Arc::new(OutputMeter::new());
        let bridge = EditorBridge::new(
            params.clone(),
            notes.clone(),
            diode_meter.clone(),
            output_meter.clone(),
        );
        if let Some(session) = session {
            // Before the editor's first frame: its batch carries the session
            // to the engine.
            bridge.load_preset(&session);
            set_loaded(&params, loaded);
        }
        PARAMS.with(|shared| *shared.borrow_mut() = Some(params.clone()));
        let editor = WebEditor::new(params, diode_meter, output_meter, notes, seed);
        Self {
            bridge,
            editor,
            post,
            canvas,
            canvas_height: 0.0,
        }
    }
}

/// Set `canvas`'s drawing buffer to its CSS size times the device pixel
/// ratio; returns whether it changed (`fix-web-canvas-dpr`).
///
/// eframe takes the buffer from the browser's `devicePixelContentBoxSize`
/// and egui's scale from `devicePixelRatio`, and reads the buffer at the
/// start of each frame. Where the two numbers disagree (headless Chromium's
/// ratio emulation reports a CSS-sized box at a ratio of 1.5; a forced
/// device scale reports the opposite), egui saw a canvas of the wrong width
/// and the editor came out cut off or too tall. Called every frame: the new
/// buffer counts from the next frame. Each height the editor sets wakes
/// eframe's resize observer, which puts the browser's size back, so after a
/// ratio change the two take a few frames (about a second in headless
/// Chromium) to settle. Setting the buffer doesn't change the CSS box, so it
/// doesn't wake that observer itself; a browser whose two numbers agree is
/// left as it is.
fn match_buffer_to_ratio(canvas: &web_sys::HtmlCanvasElement) -> bool {
    let ratio = web_sys::window().map_or(1.0, |w| w.device_pixel_ratio());
    let rect = canvas.get_bounding_client_rect();
    let width = (rect.width() * ratio).round() as u32;
    let height = (rect.height() * ratio).round() as u32;
    if width == 0 || height == 0 || (canvas.width() == width && canvas.height() == height) {
        return false;
    }
    canvas.set_width(width);
    canvas.set_height(height);
    true
}

impl eframe::App for CorrosionApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let inbox = with_inbox(std::mem::take);
        for report in &inbox.reports {
            self.bridge.apply_report(report);
        }
        if inbox.release_keys {
            self.editor.release_keys();
        }
        if let Some(preset) = &inbox.load {
            self.bridge.load_preset(preset);
            // `open_preset_file` put it in the user presets' root folder.
            set_loaded(
                self.bridge.params(),
                Some(LoadedPreset {
                    folder: vec!["User".into()],
                    name: preset.name.clone(),
                }),
            );
        }
        if inbox.refresh_presets || inbox.load.is_some() {
            self.editor.refresh_user_presets();
        }
        if let Some((message, is_error)) = inbox.message {
            self.editor.set_message(message, is_error);
        }
        self.editor.frame(ctx, &self.bridge.setter());
        WANTS_WHEEL.with(|wants| wants.set(WebEditor::wants_wheel(ctx)));
        let device_pixel_ratio = web_sys::window().map_or(1.0, |w| w.device_pixel_ratio()) as f32;
        let metrics = Metrics {
            content_points: self.editor.content_height(),
            pixels_per_point: ctx.pixels_per_point(),
            zoom_factor: ctx.zoom_factor(),
            device_pixel_ratio,
            screen_width_points: ctx.screen_rect().width(),
        };
        METRICS.with(|m| m.set(metrics));
        if match_buffer_to_ratio(&self.canvas) {
            ctx.request_repaint();
        }
        // Points to physical pixels, then physical pixels to CSS pixels: right
        // whether or not eframe's zoom factor includes the ratio.
        let height = metrics.content_css().ceil();
        if height > 0.0 && height != self.canvas_height {
            self.canvas_height = height;
            let _ = self
                .canvas
                .style()
                .set_property("height", &format!("{height}px"));
        }
        let batch = self.bridge.take_batch();
        if !batch.is_empty() {
            let bytes = js_sys::Uint8Array::from(batch.as_slice());
            let _ = self.post.call1(&JsValue::NULL, &bytes);
        }
        // The strip's highlights and the limiter dot follow the engine.
        ctx.request_repaint_after(std::time::Duration::from_millis(33));
    }
}

/// Start the editor in `canvas`. `post` receives each command batch (a
/// `Uint8Array`) for the engine; `seed` seeds the randomizer; `session` is
/// the last session's preset JSON, if any (an unreadable one is ignored), and
/// `loaded` what `loaded_preset_json` returned then.
#[wasm_bindgen]
pub async fn start(
    canvas: web_sys::HtmlCanvasElement,
    post: js_sys::Function,
    seed: u32,
    session: Option<String>,
    loaded: Option<String>,
) -> Result<(), JsValue> {
    let session = session.and_then(|json| Preset::from_json_str(&json).ok());
    let loaded = loaded.and_then(|json| serde_json::from_str(&json).ok());
    let options = eframe::WebOptions::default();
    let app_canvas = canvas.clone();
    eframe::WebRunner::new()
        .start(
            canvas,
            options,
            Box::new(move |cc| {
                // The editor's own fonts (Inter, IBM Plex Sans); egui's
                // defaults aren't built in.
                corrosion::gui::install_fonts(&cc.egui_ctx);
                Ok(Box::new(CorrosionApp::new(
                    app_canvas, post, seed, session, loaded,
                )))
            }),
        )
        .await
}

/// Whether a mouse-wheel event over the canvas belongs to the editor (the
/// pointer is over an open popup or menu). Otherwise the page keeps it and
/// scrolls.
#[wasm_bindgen]
pub fn wants_wheel() -> bool {
    WANTS_WHEEL.with(|wants| wants.get())
}

/// The editor's whole height in CSS pixels at the last frame's width: the
/// canvas must be at least this tall to show every panel and the keyboard.
#[wasm_bindgen]
pub fn content_height_css() -> f32 {
    METRICS.with(|m| m.get().content_css())
}

/// The last frame's sizing factors as JSON, for the device-pixel-ratio
/// check's report: `{content_points, pixels_per_point, zoom_factor,
/// device_pixel_ratio, screen_width_points, content_css}`.
#[wasm_bindgen]
pub fn editor_metrics() -> String {
    let m = METRICS.with(|m| m.get());
    format!(
        "{{\"content_points\":{},\"pixels_per_point\":{},\"zoom_factor\":{},\"device_pixel_ratio\":{},\"screen_width_points\":{},\"content_css\":{}}}",
        m.content_points,
        m.pixels_per_point,
        m.zoom_factor,
        m.device_pixel_ratio,
        m.screen_width_points,
        m.content_css()
    )
}

/// An engine report (the bytes the worklet posted).
#[wasm_bindgen]
pub fn push_report(bytes: &[u8]) {
    with_inbox(|inbox| inbox.reports.push(bytes.to_vec()));
}

/// Release the keyboard's held notes (the page lost focus or was hidden).
#[wasm_bindgen]
pub fn release_keys() {
    with_inbox(|inbox| inbox.release_keys = true);
}

/// Replace the user presets with the page's stored ones: a JSON array of
/// `{folder, file, json}`. Returns false if it doesn't parse.
#[wasm_bindgen]
pub fn set_user_presets(stored: &str) -> bool {
    match serde_json::from_str::<Vec<BrowserPreset>>(stored) {
        Ok(presets) => {
            browser::replace_all(presets);
            with_inbox(|inbox| inbox.refresh_presets = true);
            true
        }
        Err(_) => false,
    }
}

/// The presets the editor saved (or the page imported) since the last
/// call, as a JSON array of `{folder, file, json}`, for the page to store.
#[wasm_bindgen]
pub fn take_saved_presets() -> String {
    serde_json::to_string(&browser::take_saved()).unwrap_or_else(|_| "[]".into())
}

/// Open a `.corrosion-preset` file: load it (the engine follows) and keep
/// it with the user presets. Returns the preset's name, or the parse error.
#[wasm_bindgen]
pub fn open_preset_file(json: &str) -> Result<String, JsValue> {
    match browser::import(json) {
        Ok(preset) => {
            let name = preset.name.clone();
            with_inbox(|inbox| {
                inbox.message = Some((format!("Opened \"{name}\""), false));
                inbox.load = Some(preset);
            });
            Ok(name)
        }
        Err(error) => {
            let message = format!("Couldn't open the file: {error}");
            with_inbox(|inbox| inbox.message = Some((message.clone(), true)));
            Err(JsValue::from_str(&message))
        }
    }
}

/// The current sound as `.corrosion-preset` JSON named `name` (every
/// parameter and the kit): the session to keep, or a file to download.
#[wasm_bindgen]
pub fn current_preset_json(name: &str) -> Option<String> {
    PARAMS.with(|shared| {
        let params = shared.borrow();
        let params = params.as_ref()?;
        serde_json::to_string_pretty(&Preset::from_params(name, params)).ok()
    })
}

/// The preset the current sound came from, as JSON (`{folder, name}` or
/// `null`): kept with the session, so a reload shows its name again.
#[wasm_bindgen]
pub fn loaded_preset_json() -> Option<String> {
    PARAMS.with(|shared| {
        let params = shared.borrow();
        let loaded = params.as_ref()?.loaded_preset.read().ok()?;
        serde_json::to_string(&*loaded).ok()
    })
}
