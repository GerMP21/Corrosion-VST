//! # Parameter Definitions Module
//!
//! This module defines all user-facing parameters for the Corrosion synthesizer.
//! It provides the bridge between the host DAW (via nih_plug) and the internal
//! DSP algorithms, handling parameter serialization, automation, and UI integration.
//!
//! ## Parameter Categories
//!
//! The 130+ parameters are organized into logical groups:
//!
//! ### Sound Generation
//! - **Exciter** (exciter) - Type of excitation model
//! - **Object** (object) - Resonator object type (Pipe, Plate, Tank, etc.)
//!
//! ### Object Transformations
//! - **Size** (size) - Overall scale of the resonator (0.05x to 10x)
//! - **Rust** (rust) - Corrosion amount affecting high frequencies and decay
//! - **Damage** (damage) - Structural damage introducing rattle and chaos
//!
//! ### Exciter Controls
//! Global controls that act on every exciter model; each is neutral at its
//! default.
//! - **Pressure** (exciter_pressure) - Force trim, −12 to +12 dB (neutral 0.5), live on held notes
//! - **Speed** (exciter_speed) - Motion-speed multiplier, ×0.5 to ×2 (neutral 0.5), at note-on
//! - **Roughness** (exciter_roughness) - Grit and randomness multiplier, ×0 to ×3.33 (neutral 0.3), at note-on
//!
//! ### Envelope Generators
//! Standard ADSR for impact/specialty exciters:
//! - **Attack** (env_attack) - Time to reach peak (0.001s - 2s)
//! - **Decay** (env_decay) - Time to reach sustain (0.01s - 5s)
//! - **Sustain** (env_sustain) - Hold level (0.0 - 1.0)
//! - **Release** (env_release) - Time to silence (0.01s - 5s)
//!
//! MSEG (Multistage Envelope) for friction exciters:
//! - **Onset, Attack, Hold, Decay, Sustain, Release** - 6-stage envelope
//! - **Loop Mode** - Off, Forward, PingPong
//!
//! ### Post-Processing Chain
//! - **Filter** (filter_cutoff, filter_resonance) - Lowpass resonant filter
//! - **Drive** (drive, drive_amount) - Saturation and waveshaping
//! - **Body** (body) - Physical body resonance simulation
//! - **Spread** (width, spread_width) - Stereo widening of the whole mix
//! - **Space** (space_mode, space_amount) - Reverb/echo effects
//!
//! ### Interaction Parameters
//! - **Strike Position** (strike_position) - Where exciter contacts object
//! - **Coupling** (coupling_stiffness) - Bidirectional interaction strength
//! - **Wander** (position_wander) - Simulated hand unsteadiness
//! - **Wander Rate** (position_wander_rate) - How fast Wander moves (0.1 to 5 Hz)
//! - **Position Envelope** (position_envelope) - How far the force envelope moves the strike position
//!
//! ## Relationships
//!
//! This module connects to:
//! - `lib.rs` - Parameter values read during audio processing
//! - `voice/mod.rs` - VoiceControls struct bundles parameters for voices
//! - `gui/editor.rs` - Parameters displayed and edited in UI
//! - `presets/mod.rs` - Parameters serialized/deserialized as presets
//!
//! ## Usage
//!
//! Parameters are accessed via the `CorrosionParams` struct which implements
//! nih_plug's `Params` trait for host integration:
//!
//! ```ignore
//! let params = plugin.params();
//! let cutoff = params.filter_cutoff.value();
//! let exciter_type = params.exciter.value();
//! ```

use nih_plug::prelude::*;

mod constructors;
mod enums;

pub use constructors::*;
pub use enums::*;
#[cfg(feature = "gui")]
use nih_plug_egui::EguiState;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// Main parameter struct containing all user-facing controls.
///
/// This struct implements nih_plug's `Params` trait, allowing the host DAW
/// to automate and save parameter values. Each field corresponds to a
/// controllable parameter in the synthesizer.
///
/// The `#[derive(Params)]` macro generates the necessary trait implementations
/// for host integration, including parameter enumeration and value conversion.
#[derive(Params)]
pub struct CorrosionParams {
    /// GUI editor state persistence (window size, position)
    /// Only available when the "gui" feature is enabled
    #[cfg(feature = "gui")]
    #[persist = "editor-state"]
    pub editor_state: Arc<EguiState>,

    /// The kit (`per-key-kits`): Kit mode's pads, saved with the host's
    /// project state. Touched only off the audio thread; `kit_table` is the
    /// audio thread's copy, rebuilt from it after a restore
    /// (`Plugin::initialize`) and written with it by the editor.
    #[persist = "kit"]
    pub kit: Arc<std::sync::RwLock<crate::kit::KitState>>,

    /// Marks this state's Position Wander values as stored on the full-range
    /// scale (the depth is half the value). Always `true` when saved; host
    /// state without it is from before and is doubled on restore
    /// (`migrate_host_position_wander`, `fix-internals-wiki-findings`).
    #[persist = "position-wander-full-range"]
    pub position_wander_full_range: Arc<std::sync::atomic::AtomicBool>,

    /// Marks this state's Gesture Modifiers as acting on every family's
    /// envelope. Always `true` when saved; host state without it is from
    /// before, and a Hit or Specialty patch gets the modifiers' neutral
    /// values on restore (`migrate_host_gesture_modifiers`,
    /// `scope-gesture-modifiers`).
    #[persist = "gesture-modifiers-all-families"]
    pub gesture_modifiers_all_families: Arc<std::sync::atomic::AtomicBool>,

    /// The preset the sound came from, for the preset browser's name; `None`
    /// when none was loaded. Host state without it clears it on restore
    /// (`forget_host_loaded_preset`, `show-loaded-preset-name`). Never read on
    /// the audio thread.
    #[persist = "loaded-preset"]
    pub loaded_preset: Arc<std::sync::RwLock<Option<crate::presets::LoadedPreset>>>,

    /// The pads as the audio thread reads them at note-on (not a parameter).
    pub kit_table: Arc<crate::kit::KitTable>,

    /// Exciter type selection, 1–16 (`ExciterType::to_int`); see
    /// `ExciterType::from_int` for out-of-range values.
    /// Controls the type of physical excitation (mallets, scrapes, specialty)
    #[id = "exciter"]
    pub exciter: IntParam,

    /// Resonator object type (0-8 mapping to Object enum)
    /// Determines the modal characteristics (pipe vs plate vs tank, etc.)
    #[id = "object"]
    pub object: IntParam,

    /// Quality mode (0=Eco, 1=Normal, 2=High, 3=Render): the clipper's
    /// oversampling (1×/4×/8×/16×) and each voice's mode count
    /// (0.5×/1×/1.5×/2×). The oversampling changes at once; the mode count is
    /// taken at note-on, so sounding notes keep theirs (M14).
    #[id = "quality_mode"]
    pub quality_mode: IntParam,

    /// Play mode (0=Tonal, 1=Kit, 2=Drone). Routes the note → object/pitch
    /// mapping at note-on. See `params::PlayMode` for the semantics.
    #[id = "play_mode"]
    pub play_mode: IntParam,

    /// Limiter mode (0=Hard clip, 1=Lookahead). When set to Lookahead the
    /// master output passes through `LookaheadLimiter` which trades ~1 ms
    /// latency for transparent peak limiting. Default keeps the
    /// pre-existing behavior so loading old presets is a no-op.
    #[id = "limiter_mode"]
    pub limiter_mode: IntParam,

    /// Object size scale (0.05 to 10.0)
    /// Affects pitch (inverse) and decay time (direct)
    /// Higher values = larger object = lower pitch, longer decay
    #[id = "size"]
    pub size: FloatParam,

    /// Rust amount (0.0 to 5.0)
    /// Simulates corrosion that damps high frequencies
    /// Higher values = duller, more muted sound
    #[id = "rust"]
    pub rust: FloatParam,

    /// Damage amount (0.0 to 10.0)
    /// Structural damage introducing non-linear rattle and buzzing
    /// Higher values = more industrial chaos
    #[id = "damage"]
    pub damage: FloatParam,

    /// Output drive/saturation (0.0 to 5.0)
    /// Asymmetric waveshaping for industrial character
    #[id = "drive"]
    pub drive: FloatParam,

    /// Master output gain in dB (mapped to linear 0.0 to +40dB)
    /// Final stage before the limiter
    #[id = "output"]
    pub output: FloatParam,

    /// Stereo width/spread (-2.0 to 3.0)
    /// Controls stereo field expansion in post-processing
    #[id = "width"]
    pub width: FloatParam,

    /// Body resonance amount (0.0 to 5.0).
    ///
    /// Mix level of the chassis body resonance, added in parallel to the
    /// filtered/driven signal: 0 is no body, 5 is the full body level
    /// (`body / 5` in the post chain).
    #[id = "body"]
    pub body: FloatParam,

    /// UI scale factor (0-4 mapping to 50%, 75%, 100%, 125%, 150%).
    /// The 100% editor baseline is the 1080x840 logical window (768 of
    /// panels plus the keyboard strip).
    /// Only affects the editor GUI size.
    #[id = "ui_scale"]
    pub ui_scale: IntParam,

    // ADSR Envelope Parameters (for impact and specialty exciters)
    /// Envelope attack time in seconds (0.001 to 2.0)
    /// Time from zero to peak level
    #[id = "env_attack"]
    pub env_attack: FloatParam,

    /// Envelope decay time in seconds (0.01 to 5.0)
    /// Time from peak to sustain level
    #[id = "env_decay"]
    pub env_decay: FloatParam,

    /// Envelope sustain level (0.0 to 1.0)
    /// Hold level while note is active
    #[id = "env_sustain"]
    pub env_sustain: FloatParam,

    /// Envelope release time in seconds (0.01 to 5.0)
    /// Time from sustain to silence after note-off
    #[id = "env_release"]
    pub env_release: FloatParam,

    // MSEG (Multistage Envelope) Parameters (for friction exciters)
    /// MSEG onset time - initial transient stage's length (0.001 to 1.0s)
    #[id = "mseg_onset"]
    pub mseg_onset: FloatParam,

    /// MSEG onset level - the level the onset stage rises to (0.0 to 1.0)
    #[id = "mseg_onset_level"]
    pub mseg_onset_level: FloatParam,

    /// MSEG attack time - main rise stage (0.001 to 2.0s)
    #[id = "mseg_attack"]
    pub mseg_attack: FloatParam,

    /// MSEG hold time - peak hold stage (0.0 to 2.0s)
    #[id = "mseg_hold"]
    pub mseg_hold: FloatParam,

    /// MSEG decay time - fall to sustain (0.01 to 5.0s)
    #[id = "mseg_decay"]
    pub mseg_decay: FloatParam,

    /// MSEG sustain level (0.0 to 1.0)
    #[id = "mseg_sustain"]
    pub mseg_sustain: FloatParam,

    /// MSEG release time (0.01 to 5.0s)
    #[id = "mseg_release"]
    pub mseg_release: FloatParam,

    /// How suddenly a friction exciter lets go of the object at note-off
    /// (0.0 eases it back over 1.5 s, 1.0 lets it spring)
    #[id = "release_snap"]
    pub release_snap: FloatParam,

    // Envelope Modulation
    /// Envelope amount - scales envelope influence on excitation (0.0 to 1.0)
    #[id = "env_amount"]
    pub env_amount: FloatParam,

    /// Friction envelope peak level (0.0 to 1.0): peak = 0.5 + 0.5·value.
    /// Despite the id it does not read velocity; velocity scales the whole
    /// envelope via velocity-to-level.
    #[id = "velocity_to_peak"]
    pub velocity_to_peak: FloatParam,

    /// Loop mode for MSEG (0=Off, 1=Forward, 2=PingPong).
    ///
    /// Forward restarts the start stage each time the end stage is reached
    /// (gliding back to its level over 2 ms); PingPong plays the stages from
    /// start up to the one before end, then the same stages backward, then
    /// forward again, turning where the levels meet, so it never jumps.
    #[id = "loop_mode"]
    pub loop_mode: IntParam,

    /// Loop start stage (0-5, default 3=Decay).
    ///
    /// Stages: 0 Onset, 1 Attack, 2 Hold, 3 Decay, 4 Sustain, 5 Release.
    /// Onset and Release are never looped, so 0 acts as 1 and 5 as 4. With
    /// Forward looping and the note held, reaching the end stage restarts the
    /// start stage; PingPong turns back there instead (see `loop_mode`). If
    /// start ≥ end the loop is empty and the envelope holds sustain as if
    /// looping were off.
    #[id = "loop_start_stage"]
    pub loop_start_stage: IntParam,

    /// Loop end stage (0-5, default 4=Sustain); 0 acts as 1 and 5 as 4.
    /// See `loop_start_stage` for how the loop region is applied.
    #[id = "loop_end_stage"]
    pub loop_end_stage: IntParam,

    /// Sync rate for the tempo-synced echo (0.0 to 1.0).
    ///
    /// Below `0.05` the echo runs free with the `delay_time` knob. Above
    /// that threshold the value selects a discrete musical division
    /// (1/16 → 2/1 in six bands) and the echo's effective delay is computed
    /// from the host tempo. If the host does not report a BPM, the knob
    /// silently falls back to free-running mode. See
    /// `lib.rs::sync_rate_to_delay_time` for the routing table and
    /// `docs/BACKLOG.md` → P1.6 for the spec.
    #[id = "sync_rate"]
    pub sync_rate: FloatParam,

    /// Global time scale (0.1 to 10.0): multiplies the friction MSEG's speed,
    /// so 10 plays every stage ten times faster (its times ÷ 10) and 0.1 ten
    /// times slower.
    #[id = "global_time_scale"]
    pub global_time_scale: FloatParam,

    /// Velocity to envelope level amount (0.0 to 1.0)
    #[id = "velocity_to_level"]
    pub velocity_to_level: FloatParam,

    /// Velocity to envelope time amount (0.0 to 1.0)
    /// Higher velocities = shorter times
    #[id = "velocity_to_time"]
    pub velocity_to_time: FloatParam,

    /// Curve tension for envelope stages (-1.0 to 1.0)
    /// Negative = exponential, 0 = linear, positive = logarithmic
    #[id = "curve_tension"]
    pub curve_tension: FloatParam,

    // Exciter Controls (global: they act on every exciter model;
    // `h06-wire-global-exciter-controls`)
    /// Pressure (0.0 to 1.0, neutral at 0.5): trims every exciter's force by
    /// `2^((p − 0.5)·4)`, −12 dB at 0 to +12 dB at 1. Live on held notes
    /// (smoothed over ~10 ms); the drive governor still keeps each voice
    /// under full scale.
    #[id = "exciter_pressure"]
    pub exciter_pressure: FloatParam,

    /// Speed (0.0 to 1.0, neutral at 0.5): multiplies each motion speed by
    /// `2^((s − 0.5)·2)`, ×0.5 to ×2, at note-on: Bow Speed, Scrape, Grind,
    /// Drag and Pull Speed, and ParticleRain Flow Rate. WireBrush Spread
    /// Duration and MetalChain Drop Envelope Spread are divided by it.
    /// Inert on HandStrike, FeltMallet, HardMallet, Drumstick, MetalPipe,
    /// PneumaticJet, ElectromagneticHum and TensionSnap.
    #[id = "exciter_speed"]
    pub exciter_speed: FloatParam,

    /// Roughness (0.0 to 1.0, neutral at 0.3): multiplies each grit or
    /// randomness amount by `r / 0.3`, ×0 to ×3.33, at note-on: Bow Rosin
    /// Grip, WireBrush Amplitude Randomization, MetalChain Internal Rattle,
    /// HeavyGrinding Surface Grit, TensionRise Slip Stochasticity,
    /// PneumaticJet Turbulence Chaos and ParticleRain Mass Variance. Inert on
    /// the other exciters.
    #[id = "exciter_roughness"]
    pub exciter_roughness: FloatParam,

    // Dedicated Exciter Algorithm Parameters
    /// Hand strike force multiplier.
    #[id = "hand_mass"]
    pub hand_mass: FloatParam,

    /// Hand strike spring stiffness for the initial contact transient.
    #[id = "flesh_stiffness"]
    pub flesh_stiffness: FloatParam,

    /// Hand strike damping that absorbs high-frequency motion.
    #[id = "flesh_damping"]
    pub flesh_damping: FloatParam,

    /// Hand strike decay back to rest after the impact.
    #[id = "mute_decay"]
    pub mute_decay: FloatParam,

    /// Shared mass control used by the felt and hard mallet models.
    #[id = "mallet_mass"]
    pub mallet_mass: FloatParam,

    /// Felt mallet low-velocity softness term.
    #[id = "felt_softness"]
    pub felt_softness: FloatParam,

    /// Felt mallet hard-core stiffness multiplier.
    #[id = "core_hardness"]
    pub core_hardness: FloatParam,

    /// Felt mallet polynomial compression exponent.
    #[id = "compression_curve"]
    pub compression_curve: FloatParam,

    /// Hard mallet stiffness term controlling strike brightness.
    #[id = "material_stiffness"]
    pub material_stiffness: FloatParam,

    /// Hard mallet damping that suppresses secondary bounces.
    #[id = "impact_damping"]
    pub impact_damping: FloatParam,

    /// Drumstick effective mass.
    #[id = "stick_mass"]
    pub stick_mass: FloatParam,

    /// Drumstick tip stiffness controlling bite.
    #[id = "tip_stiffness"]
    pub tip_stiffness: FloatParam,

    /// Drumstick rebound energy retained after contact.
    #[id = "restitution_bounciness"]
    pub restitution_bounciness: FloatParam,

    /// Drumstick maximum number of micro-bounces.
    #[id = "micro_bounce_limit"]
    pub micro_bounce_limit: FloatParam,

    /// Wire brush impulse density.
    #[id = "wire_density"]
    pub wire_density: FloatParam,

    /// Wire brush spread window in milliseconds.
    #[id = "spread_duration"]
    pub spread_duration: FloatParam,

    /// Wire brush stiffness filter control.
    #[id = "brush_wire_stiffness"]
    pub brush_wire_stiffness: FloatParam,

    /// Wire brush amplitude variance between individual wires.
    #[id = "amplitude_randomization"]
    pub amplitude_randomization: FloatParam,

    /// Metal pipe exciter mass.
    #[id = "pipe_mass"]
    pub pipe_mass: FloatParam,

    /// Metal pipe contact stiffness.
    #[id = "metal_stiffness"]
    pub metal_stiffness: FloatParam,

    /// Metal pipe internal ringing pitch shift.
    #[id = "pipe_pitch"]
    pub pipe_pitch: FloatParam,

    /// Metal pipe internal ring decay.
    #[id = "pipe_ring_decay"]
    pub pipe_ring_decay: FloatParam,

    /// Metal chain link count.
    #[id = "link_count"]
    pub link_count: FloatParam,

    /// Metal chain per-link mass.
    #[id = "chain_mass"]
    pub chain_mass: FloatParam,

    /// Metal chain impact spread in milliseconds.
    #[id = "drop_envelope_spread"]
    pub drop_envelope_spread: FloatParam,

    /// Metal chain internal rattle gain.
    #[id = "internal_rattle"]
    pub internal_rattle: FloatParam,

    /// Metal chain rattle color / high-pass emphasis.
    #[id = "rattle_color"]
    pub rattle_color: FloatParam,

    /// Bow friction force.
    #[id = "bow_pressure"]
    pub bow_pressure: FloatParam,

    /// Bow motion speed.
    #[id = "bow_speed"]
    pub bow_speed: FloatParam,

    /// Bow rosin grip / static friction amount.
    #[id = "rosin_grip"]
    pub rosin_grip: FloatParam,

    /// Bow slip curve shaping.
    #[id = "slip_curve"]
    pub slip_curve: FloatParam,

    /// Stiff point drag speed.
    #[id = "scrape_speed"]
    pub scrape_speed: FloatParam,

    /// Stiff point contact pressure.
    #[id = "point_pressure"]
    pub point_pressure: FloatParam,

    /// Stiff point chatter pitch / stiffness.
    #[id = "chatter_pitch"]
    pub chatter_pitch: FloatParam,

    /// Stiff point chatter damping.
    #[id = "chatter_damping"]
    pub chatter_damping: FloatParam,

    /// Grinding drag speed.
    #[id = "grind_speed"]
    pub grind_speed: FloatParam,

    /// Grinding baseline pressure.
    #[id = "grind_pressure"]
    pub grind_pressure: FloatParam,

    /// Grinding surface grit / tearing-noise ratio.
    #[id = "surface_grit"]
    pub surface_grit: FloatParam,

    /// Grinding noise color.
    #[id = "grit_color"]
    pub grit_color: FloatParam,

    /// Corrugated drag speed.
    #[id = "drag_speed"]
    pub drag_speed: FloatParam,

    /// Corrugated ridge spacing.
    #[id = "ridge_spacing"]
    pub ridge_spacing: FloatParam,

    /// Corrugated ridge depth.
    #[id = "ridge_depth"]
    pub ridge_depth: FloatParam,

    /// Corrugated drag effective exciter mass.
    #[id = "drag_exciter_mass"]
    pub drag_exciter_mass: FloatParam,

    /// Tension-rise pull speed.
    #[id = "pull_speed"]
    pub pull_speed: FloatParam,

    /// Tension-rise slip threshold.
    #[id = "break_threshold"]
    pub break_threshold: FloatParam,

    /// Tension-rise random threshold jitter.
    #[id = "slip_stochasticity"]
    pub slip_stochasticity: FloatParam,

    /// Tension-rise slip sharpness / filtering.
    #[id = "creak_sharpness"]
    pub creak_sharpness: FloatParam,

    /// Pneumatic jet pressure / drive.
    #[id = "air_pressure"]
    pub air_pressure: FloatParam,

    /// Pneumatic jet nozzle width / resonance focus.
    #[id = "nozzle_width"]
    pub nozzle_width: FloatParam,

    /// Pneumatic jet turbulence non-linearity.
    #[id = "turbulence_chaos"]
    pub turbulence_chaos: FloatParam,

    /// Electromagnetic hum mains frequency.
    #[id = "mains_frequency"]
    pub mains_frequency: FloatParam,

    /// Electromagnetic hum coupling / proximity.
    #[id = "coil_proximity"]
    pub coil_proximity: FloatParam,

    /// Electromagnetic hum harmonic sag / distortion.
    #[id = "voltage_sag"]
    pub voltage_sag: FloatParam,

    /// Tension snap pull distance.
    #[id = "pull_distance"]
    pub pull_distance: FloatParam,

    /// Tension snap hook stiffness.
    #[id = "hook_stiffness"]
    pub hook_stiffness: FloatParam,

    /// Tension snap release force threshold.
    #[id = "snap_force"]
    pub snap_force: FloatParam,

    /// Particle rain spawn density.
    #[id = "flow_rate"]
    pub flow_rate: FloatParam,

    /// Particle rain particle mass.
    #[id = "particle_mass"]
    pub particle_mass: FloatParam,

    /// Particle rain mass randomization.
    #[id = "mass_variance"]
    pub mass_variance: FloatParam,

    // Interaction Parameters
    /// Strike position on resonator (0.0 to 1.0)
    /// 0.0 = edge, 0.5 = center, 1.0 = other edge
    #[id = "strike_position"]
    pub strike_position: FloatParam,

    /// Coupling stiffness (0.0 to 1.0)
    /// Bidirectional interaction strength between exciter and resonator
    #[id = "coupling_stiffness"]
    pub coupling_stiffness: FloatParam,

    /// Position wander amount (0.0 to 1.0)
    /// Simulates hand unsteadiness during excitation: a slow sine around the
    /// strike position, at Wander Rate.
    #[id = "position_wander"]
    pub position_wander: FloatParam,

    /// Position wander rate (0.1 to 5 Hz, default 0.1): how fast Wander
    /// moves the strike position (`h09-route-envelope-to-strike-position`).
    #[id = "position_wander_rate"]
    pub position_wander_rate: FloatParam,

    /// Position envelope amount (0.0 to 1.0, default 0)
    /// How much the note's force envelope moves the strike position: the
    /// effective position is `strike_position + position_envelope ·
    /// envelope · 0.5`, clamped to 0..1, every sample. A strike or a bow
    /// swell moves the contact point, and so the timbre, as the envelope
    /// rises and falls. At 0 the position doesn't move.
    #[id = "position_envelope"]
    pub position_envelope: FloatParam,

    /// Fundamental frequency anchor (0.0 to 1.0)
    /// Minimum coefficient for fundamental mode to prevent nulls
    #[id = "fundamental_anchor"]
    pub fundamental_anchor: FloatParam,

    // Resonator Controls
    /// Resonator damping (0.0 to 1.0)
    /// Overall decay time modifier
    #[id = "res_damping"]
    pub res_damping: FloatParam,

    /// Resonator brightness (0.0 to 1.0)
    /// High frequency emphasis
    #[id = "res_brightness"]
    pub res_brightness: FloatParam,

    // Advanced Transformations
    /// Material thickness (0.0 to 1.0)
    /// Affects stiffness and frequency distribution
    #[id = "thickness"]
    pub thickness: FloatParam,

    /// Heat amount (0.0 to 1.0)
    /// Thermal effects - detuning and damping
    #[id = "heat"]
    pub heat: FloatParam,

    /// Sludge amount (0.0 to 1.0)
    /// Viscous damping effect
    #[id = "sludge"]
    pub sludge: FloatParam,

    // Per-object resonator "character" parameters.
    //
    // Each drives one algorithmic-resonator generator field for the matching
    // object; the others are ignored. Size/decay/brightness-like behavior stays
    // covered by the global Size/Damping/Brightness controls.
    /// Pipe: stiffness/inharmonicity (wider = more bell-like).
    #[id = "pipe_diameter"]
    pub pipe_diameter: FloatParam,

    /// Plate: aspect ratio Lx/Ly tuning the inharmonic cluster.
    #[id = "plate_aspect"]
    pub plate_aspect: FloatParam,

    /// Plate: material stiffness spreading the modal cluster.
    /// Ships under `plate_stiffness` since `metal_stiffness` is the Metal Pipe exciter id.
    #[id = "plate_stiffness"]
    pub plate_stiffness: FloatParam,

    /// Tank: cavity volume setting the sub-bass boom depth.
    #[id = "tank_volume"]
    pub tank_volume: FloatParam,

    /// Tank: balance between deep cavity mode and metallic shell modes.
    #[id = "tank_cavity_mix"]
    pub tank_cavity_mix: FloatParam,

    /// Chain: base frequency range of the chaotic cluster (heavier = lower).
    #[id = "chain_link_mass"]
    pub chain_link_mass: FloatParam,

    /// Chain: chaotic coupling coefficient destabilizing the pitch.
    #[id = "chain_instability"]
    pub chain_instability: FloatParam,

    /// I-Beam: shear coefficient compressing the high-frequency modes.
    #[id = "beam_shear"]
    pub beam_shear: FloatParam,

    /// Taut Cable: inharmonicity pushing upper partials sharp.
    #[id = "cable_braid"]
    pub cable_braid: FloatParam,

    /// Taut Cable: how violently the pitch envelopes down after a hard strike.
    #[id = "cable_tension_drop"]
    pub cable_tension_drop: FloatParam,

    /// Coil Spring: dispersion chirp severity (the laser-like "pew").
    #[id = "spring_dispersion"]
    pub spring_dispersion: FloatParam,

    /// Coil Spring: detunes the modal array for chaotic, beating slosh.
    #[id = "spring_slosh"]
    pub spring_slosh: FloatParam,

    /// Sheet Metal: buckling coefficient (higher = roars and wobbles when hit hard).
    #[id = "sheet_thinness"]
    pub sheet_thinness: FloatParam,

    /// Industrial Cog: mode-splitting imperfection causing metallic beating.
    #[id = "cog_dissonance"]
    pub cog_dissonance: FloatParam,

    // Post-Processing Filter
    /// Filter cutoff frequency in Hz (20 to 20000, skewed)
    /// Lowpass filter before drive stage
    #[id = "filter_cutoff"]
    pub filter_cutoff: FloatParam,

    /// Filter resonance (0.0 to 1.0)
    /// Peaking response at cutoff frequency
    #[id = "filter_resonance"]
    pub filter_resonance: FloatParam,

    /// Component tolerance (0.0 to 1.0)
    /// Analog component variation for vintage character
    #[id = "component_tolerance"]
    pub component_tolerance: FloatParam,

    // Drive/Post-Processing
    /// Drive amount in post-processing (0.0 to 5.0)
    /// Separate from exciter drive - affects final output. The drive
    /// crossfades from dry to fully saturated across the range (wet share
    /// `amount / 5`), and also raises its input gain (`1 + amount / 2`).
    /// The Violence macro adds −0.2..+0.2 before the 0–5 clamp.
    #[id = "drive_amount"]
    pub drive_amount: FloatParam,

    /// Bias starvation (0.0 to 1.0)
    /// Circuit bias reduction for asymmetric distortion
    #[id = "bias_starvation"]
    pub bias_starvation: FloatParam,

    /// Chaos depth (0.0 to 1.0)
    /// Lorenz attractor modulation for chaotic drive
    #[id = "chaos_depth"]
    pub chaos_depth: FloatParam,

    // Stereo/Spatial
    /// Spread width (0.0 to 1.0): scales the mix's side signal by
    /// `1 + width` (twice the dry side at 1) and fades in the near-field mid
    /// (`widen-hrtf-spread`)
    #[id = "spread_width"]
    pub spread_width: FloatParam,

    /// Listener proximity (0.0 to 1.0)
    /// Near-field effect strength
    #[id = "listener_proximity"]
    pub listener_proximity: FloatParam,

    // Body Resonance
    /// Chassis material (0.0 to 1.0)
    /// Body resonance material selection
    #[id = "chassis_material"]
    pub chassis_material: FloatParam,

    /// Chassis volume (0.0 to 1.0).
    ///
    /// Size of the chassis body: larger volumes move its resonances lower.
    /// It applies no gain of its own (BODY sets the body's mix level), but
    /// lower modes ring with more resonant gain, so at the same BODY a larger
    /// chassis sounds somewhat louder.
    #[id = "chassis_volume"]
    pub chassis_volume: FloatParam,

    // Space/Reverb
    /// Space mode (0=Off, 1=Factory, 2=Spring, 3=Echo)
    #[id = "space_mode"]
    pub space_mode: IntParam,

    /// Space/reverb amount (0.0 to 1.0)
    /// Wet/dry mix for spatial effects
    #[id = "space_amount"]
    pub space_amount: FloatParam,

    /// Factory reverb size (0.0 to 1.0)
    /// Room size for factory reverb algorithm
    #[id = "factory_size"]
    pub factory_size: FloatParam,

    /// Machinery clutter (0.0 to 1.0)
    /// Industrial equipment density in reverb
    #[id = "machinery_clutter"]
    pub machinery_clutter: FloatParam,

    /// Wall impedance (0.0 to 1.0)
    /// Surface reflectivity for reverb
    #[id = "wall_impedance"]
    pub wall_impedance: FloatParam,

    /// Spring reverb tension (0.0 to 1.0)
    /// Spring stiffness in spring reverb
    #[id = "spring_tension"]
    pub spring_tension: FloatParam,

    /// Wire stiffness (0.0 to 1.0)
    /// Spring wire thickness in spring reverb
    #[id = "wire_stiffness"]
    pub wire_stiffness: FloatParam,

    /// Spring tank size (0.0 to 1.0)
    /// Physical spring tank dimensions
    #[id = "spring_tank_size"]
    pub spring_tank_size: FloatParam,

    /// Echo delay time (0.0 to 1.0)
    /// Normalized delay time for echo mode
    #[id = "delay_time"]
    pub delay_time: FloatParam,

    /// Machinery movement (0.0 to 1.0)
    /// Doppler/modulation for echo delays
    #[id = "machinery_movement"]
    pub machinery_movement: FloatParam,

    /// High frequency damping (0.0 to 1.0)
    /// Air absorption in spatial effects
    #[id = "high_frequency_damping"]
    pub high_frequency_damping: FloatParam,

    /// Analog ceiling (0.5 to 1.0, default 0.9661 ≈ −0.3 dBFS): the output
    /// ceiling. The post-chain clipper clips at it, and after output gain both
    /// limiter modes (Hard and Lookahead) stop at it, so no output sample
    /// exceeds it (`h07-hard-limiter-honors-analog-ceiling`).
    #[id = "analog_ceiling"]
    pub analog_ceiling: FloatParam,

    /// Diode softness (0.0 to 1.0): the output clipper's knee width, from a
    /// hard knee at 0 to a knee starting 14 dB under the curve's limit at 1
    /// (`add-asymmetric-diode-stage`).
    #[id = "diode_softness"]
    pub diode_softness: FloatParam,

    /// Diode asymmetry (0.0 to 1.0): lowers the clipper's negative limit, to
    /// 6 dB under the positive one at 1, adding even harmonics
    /// (`add-asymmetric-diode-stage`).
    #[id = "diode_asymmetry"]
    pub diode_asymmetry: FloatParam,

    // Macro Controls (PRD §12)
    //
    // Each macro is a normalized `0.0..=1.0` knob with `0.5` as the neutral
    // point (no DSP change). They layer multiplicative or additive biases on
    // top of the existing per-parameter controls so a single twist can hit a
    // related cluster of destinations — see `lib.rs::resolve_macro_voice_bias`
    // for the routing table.
    /// Mass macro — biases exciter/resonator weight without losing per-exciter granularity.
    #[id = "macro_mass"]
    pub macro_mass: FloatParam,

    /// Corrosion macro — biases rust + damping + brightness loss as a group.
    #[id = "macro_corrosion"]
    pub macro_corrosion: FloatParam,

    /// Violence macro — biases drive + chaos + damage together.
    #[id = "macro_violence"]
    pub macro_violence: FloatParam,

    /// Brightness macro — biases resonator brightness and filter cutoff together.
    #[id = "macro_brightness"]
    pub macro_brightness: FloatParam,
}

impl Default for CorrosionParams {
    /// Creates default parameter values for plugin initialization.
    ///
    /// Sets sensible defaults for all 130+ parameters to ensure
    /// the plugin produces audible output immediately upon loading.
    fn default() -> Self {
        Self {
            #[cfg(feature = "gui")]
            // 75 % of the 1080 x 840 base: fits a host window on a 1080p screen.
            editor_state: EguiState::from_size(810, 630),
            kit: Arc::default(),
            position_wander_full_range: Arc::new(std::sync::atomic::AtomicBool::new(true)),
            gesture_modifiers_all_families: Arc::new(std::sync::atomic::AtomicBool::new(true)),
            loaded_preset: Arc::default(),
            kit_table: Arc::default(),

            // Sound generation defaults
            exciter: exciter_param(ExciterType::HandStrike.to_int()),
            object: object_param(0), // Pipe
            quality_mode: quality_mode_param(QualityMode::Normal.to_int()),
            play_mode: play_mode_param(PlayMode::Tonal.to_int()),
            limiter_mode: limiter_mode_param(0),

            // Object transformation defaults
            size: size_param(1.0),
            rust: rust_param(0.0),
            damage: damage_param(0.0),

            // Master controls
            drive: drive_param(0.0),
            // +20 dB makes up the level BODY 0 gives back: the default note
            // peaks 0.82–0.92 at velocity 100 (`default-patch-decay`).
            output: output_param(util::db_to_gain(20.0)),
            width: width_param(0.5),
            // 0: at 2.62 the body's ±1 clamp held every default note at one
            // level for seconds (`default-patch-decay`; older state keeps 2.62
            // through `migrate_default_patch` / `migrate_host_default_patch`).
            body: body_param(0.0),

            // UI scale (percentage display)
            ui_scale: ui_scale_param(1),

            // ADSR envelope defaults
            env_attack: env_attack_param(0.05),
            env_decay: env_decay_param(0.3),
            env_sustain: env_sustain_param(0.7),
            env_release: env_release_param(0.5),

            // MSEG envelope defaults
            mseg_onset: mseg_onset_param(0.01),
            mseg_onset_level: mseg_onset_level_param(DEFAULT_MSEG_ONSET_LEVEL),
            mseg_attack: mseg_attack_param(0.05),
            mseg_hold: mseg_hold_param(0.02),
            mseg_decay: mseg_decay_param(0.3),
            mseg_sustain: mseg_sustain_param(0.5),
            mseg_release: mseg_release_param(0.1),
            release_snap: release_snap_param(1.0),

            // Envelope modulation defaults
            env_amount: env_amount_param(1.0),
            velocity_to_peak: velocity_to_peak_param(0.5),

            // MSEG loop defaults
            loop_mode: loop_mode_param(0),
            loop_start_stage: loop_start_stage_param(3),
            loop_end_stage: loop_end_stage_param(4),

            // Timing and sync
            sync_rate: sync_rate_param(0.0),
            global_time_scale: global_time_scale_param(1.0),
            velocity_to_level: velocity_to_level_param(1.0),
            velocity_to_time: velocity_to_time_param(0.15),
            curve_tension: curve_tension_param(0.0),

            // Exciter control defaults
            exciter_pressure: exciter_pressure_param(0.5),
            exciter_speed: exciter_speed_param(0.5),
            exciter_roughness: exciter_roughness_param(0.3),

            // Dedicated exciter defaults derived from the previous generic mappings
            hand_mass: hand_mass_param(1.7),
            flesh_stiffness: flesh_stiffness_param(0.425),
            flesh_damping: flesh_damping_param(0.75),
            mute_decay: mute_decay_param(0.9245),
            mallet_mass: mallet_mass_param(1.5),
            felt_softness: felt_softness_param(0.94),
            core_hardness: core_hardness_param(2.5),
            compression_curve: compression_curve_param(2.9),
            material_stiffness: material_stiffness_param(2.75),
            impact_damping: impact_damping_param(0.46),
            stick_mass: stick_mass_param(0.65),
            tip_stiffness: tip_stiffness_param(3.8),
            restitution_bounciness: restitution_bounciness_param(0.41),
            micro_bounce_limit: micro_bounce_limit_param(4.0),
            wire_density: wire_density_param(46.0),
            spread_duration: spread_duration_param(130.0),
            brush_wire_stiffness: brush_wire_stiffness_param(0.3),
            amplitude_randomization: amplitude_randomization_param(0.3),
            pipe_mass: pipe_mass_param(1.5),
            metal_stiffness: metal_stiffness_param(3.0),
            pipe_pitch: pipe_pitch_param(1.1),
            pipe_ring_decay: pipe_ring_decay_param(0.9795),
            link_count: link_count_param(9.0),
            chain_mass: chain_mass_param(0.8),
            drop_envelope_spread: drop_envelope_spread_param(220.0),
            internal_rattle: internal_rattle_param(0.3),
            rattle_color: rattle_color_param(0.3),
            bow_pressure: bow_pressure_param(1.1),
            bow_speed: bow_speed_param(1.05),
            rosin_grip: rosin_grip_param(0.485),
            slip_curve: slip_curve_param(0.485),
            scrape_speed: scrape_speed_param(0.82),
            point_pressure: point_pressure_param(0.8),
            chatter_pitch: chatter_pitch_param(0.52),
            chatter_damping: chatter_damping_param(0.66),
            grind_speed: grind_speed_param(0.82),
            grind_pressure: grind_pressure_param(1.0),
            surface_grit: surface_grit_param(0.3),
            grit_color: grit_color_param(0.3),
            drag_speed: drag_speed_param(0.82),
            ridge_spacing: ridge_spacing_param(0.143),
            ridge_depth: ridge_depth_param(0.6),
            drag_exciter_mass: drag_exciter_mass_param(1.1),
            pull_speed: pull_speed_param(0.8),
            break_threshold: break_threshold_param(0.85),
            slip_stochasticity: slip_stochasticity_param(0.3),
            creak_sharpness: creak_sharpness_param(0.56),
            air_pressure: air_pressure_param(1.1),
            nozzle_width: nozzle_width_param(0.85),
            turbulence_chaos: turbulence_chaos_param(0.6),
            mains_frequency: mains_frequency_param(80.0),
            coil_proximity: coil_proximity_param(1.0),
            voltage_sag: voltage_sag_param(0.6),
            pull_distance: pull_distance_param(0.8),
            hook_stiffness: hook_stiffness_param(1.2),
            snap_force: snap_force_param(0.67),
            flow_rate: flow_rate_param(1.6),
            particle_mass: particle_mass_param(0.525),
            mass_variance: mass_variance_param(0.6),

            // Interaction defaults
            strike_position: strike_position_param(0.5),
            coupling_stiffness: coupling_stiffness_param(1.0),
            position_wander: position_wander_param(0.0),
            position_wander_rate: position_wander_rate_param(0.1),
            position_envelope: position_envelope_param(0.0),
            fundamental_anchor: fundamental_anchor_param(0.3),

            // Resonator control defaults
            res_damping: res_damping_param(0.5),
            res_brightness: res_brightness_param(0.5),
            thickness: thickness_param(0.5),
            heat: heat_param(0.0),
            sludge: sludge_param(0.0),

            // Per-object character defaults
            pipe_diameter: pipe_diameter_param(0.5),
            plate_aspect: plate_aspect_param(1.0),
            plate_stiffness: plate_stiffness_param(1.0),
            tank_volume: tank_volume_param(0.5),
            tank_cavity_mix: tank_cavity_mix_param(0.6),
            chain_link_mass: chain_link_mass_param(0.5),
            chain_instability: chain_instability_param(0.3),
            beam_shear: beam_shear_param(0.5),
            cable_braid: cable_braid_param(0.3),
            cable_tension_drop: cable_tension_drop_param(0.4),
            spring_dispersion: spring_dispersion_param(0.5),
            spring_slosh: spring_slosh_param(0.3),
            sheet_thinness: sheet_thinness_param(0.4),
            cog_dissonance: cog_dissonance_param(0.1),

            // Post-processing filter defaults
            filter_cutoff: filter_cutoff_param(20000.0),
            filter_resonance: filter_resonance_param(0.0),
            component_tolerance: component_tolerance_param(0.0),

            // Drive defaults
            drive_amount: drive_amount_param(0.0),
            bias_starvation: bias_starvation_param(0.0),
            chaos_depth: chaos_depth_param(0.0),

            // Stereo/spatial defaults
            spread_width: spread_width_param(0.5),
            listener_proximity: listener_proximity_param(0.5),

            // Body resonance defaults
            chassis_material: chassis_material_param(0.5),
            chassis_volume: chassis_volume_param(0.5),

            // Space/reverb defaults
            space_mode: space_mode_param(0),
            space_amount: space_amount_param(0.0),
            factory_size: factory_size_param(0.5),
            machinery_clutter: machinery_clutter_param(0.3),
            wall_impedance: wall_impedance_param(0.5),
            spring_tension: spring_tension_param(0.5),
            wire_stiffness: wire_stiffness_param(0.5),
            spring_tank_size: spring_tank_size_param(0.5),
            delay_time: delay_time_param(0.25),
            machinery_movement: machinery_movement_param(0.0),
            high_frequency_damping: high_frequency_damping_param(0.5),

            // Output stage defaults
            analog_ceiling: analog_ceiling_param(0.9661),
            diode_softness: diode_softness_param(0.5),
            diode_asymmetry: diode_asymmetry_param(DEFAULT_DIODE_ASYMMETRY),

            // Macro defaults — 0.5 is the neutral midpoint so existing presets
            // sound unchanged until the user actively dials a macro.
            macro_mass: macro_mass_param(0.5),
            macro_corrosion: macro_corrosion_param(0.5),
            macro_violence: macro_violence_param(0.5),
            macro_brightness: macro_brightness_param(0.5),
        }
    }
}

#[cfg(test)]
mod tests;
