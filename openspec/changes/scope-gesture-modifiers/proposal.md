# Proposal: scope-gesture-modifiers

## Why

The Gesture Modifiers panel (Env Amount, Vel To Peak, Global Time, Vel To Level, Vel To Time, Curve) is drawn under every one of the 16 exciters, but its six controls only configure the friction envelope (MSEG): the Hit family's AD envelope and the Specialty family's ADSR ignore them. On a Hand Strike, the default patch, a player can move six faders and hear nothing. That breaks the `control-response` promise that every control on the panel acts, and the guide had to add "friction envelope" to every help text to explain it (`write-user-guide-content`). The guide's six Gesture Modifier clips render on Hand Strike and sound identical (found by `env-amount-flat-envelope`).

## What Changes

The maintainer chose (2026-12-06, after editor screenshots of the alternative that hides the panel) to make the six modifiers act on every family:
- **Hit (AD) and Specialty (ADSR) envelopes follow the Gesture Modifiers** with the MSEG's laws: Vel To Peak sets the level the Attack reaches (half to full on the AD; on the ADSR from Sustain to full, so a Decay remains at the default), Curve bends the falls and, above 0, the attacks, Global Time and Vel To Time scale every stage's time, Vel To Level scales the level with velocity, and Env Amount blends the envelope with a flat push held while the key is down.
- **At neutral values** (Env Amount 1, Vel To Peak 1, Global Time 1, Vel To Level 0, Vel To Time 0, Curve 0) the AD and ADSR are bit-identical to today's.
- **At the parameters' defaults** (Vel To Peak 0.5, Vel To Level 1, Vel To Time 0.15) every Hit and Specialty note changes: a softer peak and velocity-dependent level and time (about −3.5 dB at velocity 100 before re-levelling). The factory bank re-levels; curated presets keep their values.
- **Old user presets and saved projects keep their sound**: state from before this change whose exciter is a Hit or Specialty model loads with the six modifiers at the neutral values (per kit pad too). Friction state is untouched.
- Help texts drop "friction"; the guide's clips regenerate (the base patch is Hand Strike), so the six Gesture Modifier rows finally differ.
- **BREAKING** for the sound of host automation of the six parameters on Hit and Specialty patches (they used to do nothing there).

## Capabilities

### New Capabilities
- `force-envelopes`: how the Gesture Modifiers shape the Hit and Specialty force envelopes, their neutral values, and the migration of older state.

### Modified Capabilities
- (none)

## Impact

- Code: `src/voice/mod.rs` (`configure_envelope`, `process_force_envelope`, `release_force_envelope`, the voice's end-of-note check), `src/dsp/envelopes/mod.rs` (`apply_curve` shared), `src/presets/mod.rs` (`migrate_preset_json`), `src/lib.rs` (`filter_state`), `src/params.rs` (a persisted marker), `src/gui/controls.rs` (help texts).
- Factory bank: reseeded; character checks re-run. Guide: data exported, all clips regenerated.
- Tests: new envelope tests, a bit-identity test at neutral values against the old envelopes, migration tests, the control-response floor for the six modifiers on Hand Strike and Pneumatic Jet.
- Relation to other changes: `default-patch-decay` (#20) looks at the default patch's plateau, which this change moves; it follows.
