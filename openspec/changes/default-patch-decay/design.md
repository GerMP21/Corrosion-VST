# Design: default-patch-decay

## Context

See proposal.md for why. Current code (`dev`, 2026-11-28):
- The default patch is Hand Strike (`exciter_param(ExciterType::HandStrike…)`, `src/params.rs:2815`) on Pipe (`object_param(0)`, `:2816`), Size 1, Rust 0 (`:2823`), Sludge 0 (`:2947`).
- The plateau was measured by `reorganize-factory-presets` (design, line 207): "Hand Strike on Pipe, held or released, stays at that level for about 3 s; at velocity 25 it decays from the start". It is not the voice's hard clamp: `default_notes_do_not_overdrive_the_voice` (`resonator-level`) keeps every default note under ±1 before the clamp. The candidates for what holds the level are:
  - the per-voice drive governor (`src/voice/mod.rs:666-681`: threshold 0.7, order 8, 200 ms release), which turns the exciter's force down while the ring bound is high and lets it back up as the ring decays, flattening the envelope while the hand is still in contact;
  - Hand Strike re-contacting the surface (since `fix-inert-controls`, soft flesh keeps pressing on landing: `(1 − stiffness/0.425)` of the incoming speed is kept);
  - Pipe's own long, high-Q low modes, whose decay at default Damping is seconds long.
- The guide's clip plan (`src/guide/clip_plan.rs`) renders most rows from the default patch, so whatever is decided changes many clips.

## Goals / Non-Goals

**Goals:**
- A default patch that decays like a struck object.
- No factory preset, user preset or project changes sound.

**Non-Goals:**
- Changing how Pipe, I-Beam or Taut Cable ring in presets (alternative 2 below would; not recommended).
- A new "Init" preset distinct from the default patch.

## Decisions

### 1. Measure first

Task 1 renders the default note's 100 ms RMS envelope at velocity 25, 64, 100 and 127, with the governor disabled (`Voice::governor_enabled`, test-only), with Flesh Stiffness raised, and with Damping 1, to find which of the three candidates holds the plateau. The answer decides which of the options in Decision 2 is even possible; if the plateau is gone on current `dev`, the change closes with a measurement and no code.

### 2. What to change (decide by ear)

- **Recommended: change defaults.** Candidates, rendered as A/B clips: Rust 0.3, Sludge 0.3, Damping (or High Frequency Damping) raised, Flesh Stiffness raised, or Plate as the default object. Pick the smallest change that meets the spec bounds and still sounds like a struck pipe. Defaults live only in `CorrosionParams::default` (and the shared constructors `*_param(value)`), so presets and saved projects, which store every value, don't move.
- **Alternative 2: engine.** If the governor holds the plateau, lower its threshold or shorten its release for struck exciters. This moves every Hit-family preset and kit pad: bank tests, a reseed and a level pass, with the numbers reported before deciding. Under this alternative the spec's second requirement is replaced by "Factory presets stay within their floor and character" (already bound by `factory-preset-bank`) and the default-patch requirement stays.
- **Alternative 3: keep.** The change becomes documentation: the Wiki's Getting started page explains the long ring and points to Rust and Sludge; the spec delta is dropped and the change sets `skip_specs: true`.

### 3. Migrations for a changed default

nih-plug restores each parameter by ID and leaves a parameter absent from the saved state at its current default, and `migrate_preset_json` fills absent preset fields with defaults. For each parameter whose default changes, both paths insert the old default when the field is absent: `migrate_preset_json` (`src/presets/mod.rs`) and `Plugin::filter_state` (`src/lib.rs`, only when the state has parameters, the pattern of `migrate_host_diode_stage`). The legacy corpus (`tests/fixtures/presets/legacy/`) is the regression check that old presets still load and sound the same.

### 4. Tests and references

Tests that use the default patch as a reference for something else (render hashes in `print_48k_exciter_render_hashes`, default-identity tests such as `exciters_play_at_a_common_level`) are checked one by one; any that should keep measuring the old patch sets the old value explicitly, so it keeps measuring what it measured. `default_notes_do_not_overdrive_the_voice` must still pass.

## Risks / Trade-offs

- [A changed default changes what every guide clip demonstrates] → clips regenerated and the walkthroughs re-read against them; the change says so in its close-out.
- [The randomizer or kit Assign start from defaults] → checked; the randomizer's ranges are explicit, so only its base values move, recorded in Measurements.
- [Users who liked the plateau] → it remains a preset away (Rust 0, Sludge 0); the Wiki says how.

## Migration Plan

Additive migrations (Decision 3). Rollback: revert the default and the migrations together.

## Measurements

### What holds the plateau (task 1.1, 2026-12-06)

`print_default_patch_envelope` (`src/voice/mod.rs`, ignored): 100 ms RMS (dB) of C4 held 4 s, columns every 0.5 s. "drop" is loudest minus the level at 1 s; "flat" the smallest max − min over any 1 s span in the first 3 s (the spec wants ≥ 6 dB and > 1 dB).

| Render | Loudest | Drop at 1 s | Flattest 1 s | 0 / 0.5 / 1 / 1.5 / 2 / 2.5 / 3 / 3.5 s |
|---|---|---|---|---|
| Voice, Pipe vel 25 / 64 / 100 / 127 | −45.2 / −27.0 / −19.9 / −16.1 | 6.4 / 6.4 / 6.4 / 6.5 | 5.7–5.8 | vel 100: −19.9 −23.1 −26.4 −29.6 −32.8 −36.1 −39.3 −42.5 |
| Voice, governor off (vel 100 / 127) | identical to the governor on | | | |
| Voice, Flesh Stiffness 0.8 | −20.0 | 6.4 | 5.8 | |
| Voice, Damping 1 | −20.4 | 16.1 | 14.4 | |
| Voice, I-Beam / Taut Cable / Plate | −20.1 / −19.7 / −20.2 | 6.1 / 4.5 / 24.4 | 5.5 / 4.0 / 21.8 | |
| Plugin, default patch C4 vel 100 | −6.4 | 0.2 | 0.2 | −6.4 −6.5 −6.7 −7.0 −7.8 −10.0 −13.2 −16.5 |
| Plugin, C2 / C3 / C5 vel 100 | −5.5 / −5.5 / −7.4 | 0.6 / 0.5 / 2.6 | 0.6 / 0.4 / 1.9 | |
| Plugin, pre-limiter | −6.4 | 0.2 | 0.2 | same as the output |
| Plugin, Body 0 | −26.0 | 6.4 | 5.7 | −26.0 −29.2 −32.4 −35.7 −38.9 −42.1 −45.3 −48.5 |
| Plugin, Body 1.0 / 0.5 | −14.9 / −20.8 | 0.2 / 0.6 | 0.2 / 0.4 | |
| Plugin, Output −12 / −24 dB | −18.4 / −30.4 | 0.2 | 0.2 | |
| Plugin, Analog Ceiling 1.0, Diode Softness 0, Quality Render | ≈ −6.4 | 0.2–0.3 | 0.2 | |
| Plugin, Rust 0.3 / Sludge 0.3 | −6.4 / −6.1 | 0.3 / 0.4 | 0.2 / 0.3 | |
| Plugin, Damping 1 | −6.4 | 4.0 | 2.5 | |
| Plugin, Plate | −7.7 | 21.7 | 19.3 | |

None of the design's three candidates holds the plateau: at the voice the note decays exponentially from the strike (6.4 dB/s), with or without the governor, at any Flesh Stiffness. It appears in the post chain and survives an Output cut, so it is before the output gain, and it is gone at Body 0. **BODY holds it:** the FEM body's output is hard-clamped to ±1 (`FemBodyResonator::process`, a safety clamp), and on the default note it sits at that clamp 86 %, 80 %, 71 %, 55 %, 21 % of each 0.5 s for the first 2.5 s (fed the Body 0 render). The clamped body is a near-square wave at constant level (−0.4 dB RMS alone), 20 dB over the dry note, mixed at BODY 2.62 ÷ 5 = 0.524. Lowering BODY only lowers the mix after the clamp (Body 0.5: still flat). Feeding the body 20 dB less (input × 0.1) removes every clamp hit and the plateau (drop 6.5 dB). 202 of the 214 factory presets have BODY > 0.

### Decision (maintainer, 2026-12-06)

Options put to the maintainer: (1) defaults: Body 0 and Output +20 dB, no preset moves; (2) engine: 20 dB less into the body, so no preset clips it, with 202 presets re-voiced and reseeded; (3) keep and document. **Chosen: (1).** *As built:* the decision was made on these numbers rather than A/B clips (task 1.2); the regenerated guide clips carry the new default for the listen. The body's clamp stays in the presets that drive it (documented in the Wiki).

The chosen defaults, plugin output, held 4 s ("peak" pre-limiter):

| Note, velocity | Peak | Loudest | Drop at 1 s | Flattest 1 s |
|---|---|---|---|---|
| C2, 100 | 0.83 | −6.4 | 6.4 | 5.6 |
| C3, 100 | 0.82 | −6.2 | 6.4 | 5.7 |
| C4, 100 | 0.86 | −6.0 | 6.4 | 5.7 |
| C5, 100 | 0.92 | −5.3 | 6.4 | 5.8 |
| C2, 127 | 1.27 | −3.1 | 6.1 | 5.5 |
| C4, 127 | 1.33 | −2.8 | 5.9 | 5.2 |

Loudness matches today's default within 0.4 dB at C4 (−6.0 against −6.4 dBFS RMS). The decaying note has a real peak, so at velocity 127 it reaches the diode and the limiter (pre-limiter peak 1.33 against the 0.966 ceiling), where the old clamped body never peaked much above its RMS.

### Implementation (tasks 2–4)

- **Tests (2.1):** `default_patch_tests` (`src/lib.rs`). `the_default_note_decays_from_its_strike` failed on the old defaults (C2 0.6, C3 0.5, C4 0.2, C5 2.6 dB down at 1 s) and passes on the new ones. The two migration tests failed before the migrations: the preset loader refused a file without `output` ("missing field"), and the host state kept no `body`.
- **Reference tests (2.2):** changing the defaults broke 8 tests besides 2.1's. *As built:* the defaults were changed first, then each failure was triaged, rather than listing them in advance:
  - the factory bank (`generated_bank_equals_the_files_on_disk`, the quality floor, the character checks): curated presets that don't set BODY inherited the default. `presets::factory::base` now pins BODY at `BANK_BASE_BODY` 2.62 and Output 1.0, and the bank is unchanged (no reseed);
  - `hosted_normalized_note_velocity_reaches_output_chain` (0.966 against its 0.226–0.902 window) and `both_limiter_modes_reach_the_same_ceiling` (Hard peak 0.53 under the 0.65–0.7 window) now set the old BODY/Output explicitly: they test the chain on the patch their references were measured on;
  - `cutoff_shapes_broadband_output` asserted the default BODY's mix; it now uses `BANK_BASE_BODY`;
  - `every_sound_shaping_control_changes_its_note`: Chassis Material and Chassis Volume went inert (BODY 0), and Analog Ceiling moved only 0.39 dB (the note peaks under the lowest ceiling). Their clips' `fixed_setup` now opens BODY to 2.5 and pushes Output to +30 dB respectively;
  - the guide data and clip fingerprint, regenerated below.
- **Migrations (3.2):** `migrate_default_patch` (preset JSON) and `migrate_host_default_patch` (`filter_state`, non-empty states only). All 50 legacy corpus files store both fields, so they load their own values.
- **Randomizer and kit Assign (3.3):** no base value moved. The randomizer sets BODY and Output to absolute ranges, and kit pads leave both out (`NON_PAD_PARAMS`). An Object or Damage draw (BODY 0, Output −3 dB) is about 23 dB under the new default note. That gap was already there under BODY 2.62, which carried the same level; the Wiki now says so.
- **Guide (4.1–4.3):** only the `body` and `output` defaults changed in `parameters.json`. All 511 clips were regenerated (16 MB). The header and editor screenshots were retaken: the faders sit at the new values, and the callouts point at the same parts. The Output fader is linear in gain from 0 to +40 dB, so +20 dB draws at 10 % of its travel (unchanged mapping).
- **Surface Grit's minimum clip** fell from −49.7 to −60.6 dBFS RMS, under the −60 silence floor. At grit 0 Heavy Grinding's tearing noise is zero and its static push doesn't ring the object; the old level was the body's. It is declared `QUIET` with that reason.
- **Close-out (5.1):** fmt clean; clippy `-D warnings` clean; CI lane 680 passed, 0 failed; GUI lane (`cargo test --lib`) 677 passed; `no_alloc` 15; `internals_wiki` 9; `cargo doc` adds no warnings (only `vendor/nih_log`'s existing four); notices current; `npm run check -- --complete` passed (149 pages).

