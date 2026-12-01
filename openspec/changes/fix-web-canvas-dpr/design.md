# Design

## Context

- `CorrosionApp::update` (`web/editor/src/lib.rs:101-109`) sets the canvas's CSS height to `ceil(editor.content_height() · ctx.zoom_factor())` and leaves the width to CSS (`#editor { width: 80% }`, `web/www/index.html:36`). eframe 0.31 (`glow`, `web/editor/Cargo.toml:16-17`) sizes the drawing buffer from the canvas's CSS size and `devicePixelRatio`, and sets egui's `pixels_per_point`.
- `WebEditor::frame` (`src/gui/editor.rs:684-708`) scales the layout to the page with `page_scale(screen_rect().width())` (`:959`) and records `content_height` in points.
- The measured symptom (backlog, and `web/scripts/screenshots.cjs:37-42`): the CSS height comes out as the correct height divided by the device pixel ratio (1408 → 939 at 1.5, 704 at 2). So one of the factors in that product is in physical pixels, or `zoom_factor()` already divides by the ratio in this eframe version. Not yet pinned to a line: "found while capturing screenshots", not reproduced in a test.
- CI's `web` job already builds the app, serves it and runs `web/scripts/smoke.cjs` in Chromium (`.github/workflows/ci.yml:194-208`).

## Goals / Non-Goals

**Goals:** the whole editor at ratios 1, 1.5 and 2, a sharp drawing buffer, and a CI check that would have caught it.

**Non-Goals:** changing the editor's layout or its 80 %-width rule; the plugin's own (baseview) editor, which has no such sizing code; a mobile-specific layout.

## Decisions

1. **Reproduce first, then fix at the cause.** A Playwright script opens `/play/` at `deviceScaleFactor` 1, 1.5 and 2 in the same CSS viewport, waits for `window.corrosionEditorReady`, and reads the canvas's CSS height and its `width`/`height` attributes plus `devicePixelRatio`. Expected values come from the editor itself: expose the editor's content height in CSS px to the page (a `#[wasm_bindgen]` getter next to `wants_wheel`) so the check compares against the editor's own number, not a constant.
2. **Compute the CSS height in CSS pixels explicitly.** Whatever the root cause turns out to be, the fix converts through egui's `pixels_per_point` and the page's `devicePixelRatio` read once per frame (`web_sys::window().device_pixel_ratio()`): `css = points · pixels_per_point / devicePixelRatio`. This holds whether eframe's zoom factor includes the ratio or not, and stays right if the browser zoom changes the ratio at run time.
3. **Check in CI by extending the existing job,** as a new `web/scripts/dpr.cjs` run after `smoke.cjs` (same server, same Chromium), rather than a separate job: it adds seconds, not a new install.
4. **Leave `screenshots.cjs` at ratio 1** (its 3200 px window already gives sharp 2560 px shots); only correct its comment. Switching it to ratio 2 would change every committed screenshot for no gain.

## Risks / Trade-offs

- [SwiftShader in CI renders differently from a GPU] → the check reads sizes, not pixels.
- [eframe re-reads the canvas size every frame and could fight the explicit height] → the check runs for several frames and after a resize; a failing case shows as a height that oscillates, which the script reports.
- [Browser zoom changes `devicePixelRatio` while the page is open] → covered by decision 2 (read per frame); one manual check with Ctrl + / Ctrl − in Chromium.

## Measurements

Measured 2026-12-01 in this container's headless Chromium (Playwright, SwiftShader), 1600 × 1000 CSS px window, with `dpr.cjs` and two probes (not committed).

**Before, emulated ratio (Playwright `deviceScaleFactor`), `dpr.cjs`:**

| Ratio | Canvas CSS | Drawing buffer | egui `pixels_per_point` | `screen_rect` width (pt) | Content (pt) |
|---|---|---|---|---|---|
| 1 | 1280 × 1408 | 1280 × 1408 | 1 | 1280 | 1408 |
| 1.5 | 1280 × 938 | 1280 × 938 | 1.5 | 853.3 | 938 |
| 2 | 1280 × 704 | 1280 × 704 | 2 | 640 | 704 |

`dpr.cjs` fails at 1.5 and 2 (buffer = CSS size instead of CSS × ratio; canvas 938 / 704 CSS px against 1408 at ratio 1). The editor's own content height in CSS px (`content_height_css`, points × `pixels_per_point` ÷ `devicePixelRatio`) reads 938 / 704 too: it is computed from the same inconsistent factors, so only the comparison with ratio 1 and the buffer check catch the bug, as decision 1 feared.

**Root cause (probe):** at an emulated ratio of 1.5 the browser's own `ResizeObserver` reports `devicePixelContentBoxSize` = 1280 × 938, the CSS size, while `devicePixelRatio` is 1.5. eframe 0.31 (`events.rs`, `get_display_size`) takes the drawing buffer from `devicePixelContentBoxSize` when the browser offers it (and correctly doesn't multiply it by the ratio), and egui's `pixels_per_point` from `devicePixelRatio`; the two disagree, so egui sees a canvas 1280 / 1.5 = 853 pt wide, the editor lays out for it, and the height divides by the ratio.

**The other way of faking a ratio disagrees the other way:** Chromium launched with `--force-device-scale-factor=1.5` (no emulation) reports `devicePixelRatio` 1 but `devicePixelContentBoxSize` 1920 wide: buffer 1920 × 3155, egui 1920 pt wide, canvas 2103 CSS px tall (too tall). At 2: 2560 × 5600, 2800 CSS px.

So headless Chromium reports a ratio that its `devicePixelContentBoxSize` doesn't follow, in both modes. A real browser on a HiDPI screen should report the two consistently, in which case eframe sizes the buffer at CSS × ratio and the editor at 1280 pt, and the current code shows the whole editor. Not checked on a real HiDPI screen (none in the container): the proposal's premise that users see a cut-off editor is unconfirmed.

**After** (`match_buffer_to_ratio` every frame, height = points × `pixels_per_point` ÷ `devicePixelRatio`), `dpr.cjs` passes:

| Ratio | Canvas CSS | Drawing buffer | `screen_rect` width (pt) | Content (pt) |
|---|---|---|---|---|
| 1 | 1280 × 1408 | 1280 × 1408 | 1280 | 1408 |
| 1.5 | 1280 × 1407 | 1920 × 2111 | 1280 | 1407 |
| 2 | 1280 × 1407 | 2560 × 2814 | 1280 | 1407 |

(1407 against 1408 is rounding, inside the 2 px the spec allows.) A screenshot of the canvas at 1.5 shows the keyboard strip at the bottom, drawn at 1920 px. `smoke.cjs`, `features.cjs` and `site.cjs` still pass. The forced-scale mode now comes out consistent too: 1280 × 1408, buffer 1280 × 1408 at both 1.5 and 2 (it reports `devicePixelRatio` 1, so the buffer follows that).

**Ratio changed while the page is open (task 2.2).** Ctrl + / − in a real browser can't be pressed in headless Chromium; the same events come from `Emulation.setDeviceMetricsOverride` through CDP. Starting at 1.5 and switching to 2, 1, 1.25 and 1.5, each read 3 s after the switch: 1407 / 1407 / 1408 / 1408 / 1407 CSS px, buffers 1920 × 2111, 2560 × 2814, 1280 × 1408, 1600 × 1760, 1920 × 2111, egui at 1280 pt every time. Sampled every 300 ms after a switch to 2, the canvas first shows 704 CSS px for about 0.6 s while eframe's resize observer and the correction trade the buffer (1280 ↔ 2560), then settles at 1407 and stays. **Not checked by hand in a real browser**, with real Ctrl + / −, or on a real HiDPI screen: there is none in the container.

**CI:** the `web` job of the first run with `dpr.cjs` (on `dev`, commit `2c715bd`) passed, its log ending "PASS: the whole editor shows, sharp, at ratios 1, 1.5, 2".

**As built:**
- *Decision 2 kept; one step added.* Computing the height in CSS px alone isn't enough, because the inputs are wrong where the browser is inconsistent: the cause is the buffer eframe takes from `devicePixelContentBoxSize`. The fix also sets the buffer to CSS size × `devicePixelRatio` every frame (maintainer's choice, 2026-12-01, over closing the change as a test-environment artifact; the real-browser check is the maintainer's). For a browser whose two numbers agree it does nothing.
- *A second resize observer was tried and dropped.* One created after eframe's, correcting the buffer in the same delivery, was meant to stop the post-switch back and forth; measured against the per-frame correction alone, it settled in the same time with the same values, so it isn't there.
- `content_height_css()` alone can't detect the bug (it reads 938 at 1.5 before the fix, from the same inconsistent factors); `dpr.cjs` also compares each ratio with ratio 1 and checks the buffer, as decision 1 planned.
- New page helpers: `window.corrosionContentHeight()` and `window.corrosionEditorMetrics()` in `app.js`, wrapping the two exports.

