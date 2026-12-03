//! Utility DSP modules.
//!
//! `noise`, `dc_blocker`, `rate` and `contact` run in the real-time path
//! (per sample, allocation-free); `body`, `budget` and
//! `deterministic_excitation` serve tests, offline rendering and budget
//! estimates.

pub mod body;

/// Golden-ratio step used to scatter the Chain generator's modes
/// (`ChainResonator`), its only user; the Coil Spring generator keeps its
/// own literal `1.618`. The exact literal is kept (not
/// `f32::consts::GOLDEN_RATIO`, which may round differently and is newer than
/// some toolchains) so every RNG sequence, and the sound, stays bit-identical.
#[allow(clippy::approx_constant)]
pub const GOLDEN_STEP: f32 = 1.618_034;
pub mod budget;
pub mod contact;
pub mod dc_blocker;
pub mod deterministic_excitation;
pub mod noise;
pub mod rate;

pub use body::BodyResonator;
pub use budget::{
    offline_peak_shared_mode_limit, realtime_mode_count_estimate, realtime_mode_count_estimates,
    safe_realtime_shared_mode_limit, RealtimeModeCountEstimate,
};
pub use dc_blocker::StereoDcBlocker;
pub use deterministic_excitation::ExcitationInput;
