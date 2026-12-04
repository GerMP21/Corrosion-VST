//! Custom GUI for Corrosion
//!
//! Physical-metaphor layout: a header (preset bank and randomizer, scale,
//! quality, note mode, limiter, Output / Width / BODY), the macro strip
//! (Mass, Corrosion, Violence, Brightness), three columns (Exciter,
//! Resonator, Processing), a footer, and the keyboard strip with the kit
//! bar pinned under them.
//!
//! No oscillator/filter/amp framing is used - all controls follow
//! the industrial physical-modeling metaphor.

pub mod controls;
#[cfg(any(feature = "gui", feature = "web-gui"))]
mod editor;
#[cfg(feature = "gui")]
mod file_dialog;
#[cfg(any(feature = "gui", feature = "web-gui"))]
mod fonts;
pub mod palette;

#[cfg(feature = "gui")]
pub use editor::create_editor;
#[cfg(feature = "web-gui")]
pub use editor::WebEditor;
/// Give an egui context the editor's fonts; the web app calls it once when
/// its context is made (the plugin does it in `create_editor`).
#[cfg(feature = "web-gui")]
pub use fonts::install as install_fonts;
