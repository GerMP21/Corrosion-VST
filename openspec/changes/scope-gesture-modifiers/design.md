# Design: scope-gesture-modifiers

## Context

See proposal.md for why. Current code (`dev`, 2026-12-06):
- `configure_envelope` (`src/voice/mod.rs`) gives each family its envelope at note-on. Hit: a linear one-shot AD (`one_shot_*`): Attack ramps 0 → 1 over Attack, then falls 1 → 0 over Release without waiting for the key; a note-off during Attack starts the fall early. Specialty: a linear ADSR (`adsr_*`); Release falls from the level at note-off over Release (`fix-specialty-adsr-release`). Friction: the MSEG, the only one that reads the six modifiers.
- The MSEG's laws (`src/dsp/envelopes/mod.rs`): peak level `0.5 + 0.5·vtp`; time step × `global · (1 − vtt·(1 − vs))` with `vs = 0.5 + 0.5·velocity`; segments bent by `apply_curve(progress, curve)`; output `clamp(shaped · ((1 − vtl) + vtl·vs), 0, 1)` with `shaped = a·level + (1 − a)·g`, `g` a flat gate rising with Onset then 1 while held; Release ramps from the shaped level (`env-amount-flat-envelope`).
- Exciter models already take velocity at their trigger (`trigger(v_norm)`), for every family; Vel To Level adds the envelope's velocity gain on top, as it does for friction today.

## Goals / Non-Goals

**Goals:**
- Every Gesture Modifier changes Hit and Specialty notes the way it changes friction notes.
- Bit-identical AD and ADSR at the neutral values; old user state keeps its sound.

**Non-Goals:**
- Changing the MSEG or any friction note.
- Hiding the panel (Decision 1's alternative, declined).
- Fixing the "Vel To Peak" name (it sets a level, not a velocity response; renaming is a host-ID question for another change).

## Decisions

### 1. Hide, or make them act: act (maintainer, 2026-12-06)

The maintainer saw the editor with the panel hidden for Hand Strike and Pneumatic Jet next to today's and chose to make the modifiers act on AD and ADSR. *As built:* the hide prototype was reverted; its screenshots and page heights are under Measurements.

### 2. The laws, per family

`vs`, `ts = global · (1 − vtt·(1 − vs))`, `p = 0.5 + 0.5·vtp`, `gain = (1 − vtl) + vtl·vs` and `bend = apply_curve` are the MSEG's, shared, not copied.

**Hit (AD):**
- Attack: the tracker rises 0 → p at `p·ts/Attack` per second; Fall: p → 0 at `p·ts/Release` per second (stage times are peak-to-zero, as today).
- Curve bends Fall and Release on their progress, and Attack only above 0 (see *As built* below); at |curve| < 0.001 the output is the tracker itself (no recomputation, so linear stays bit-identical).
- Env Amount: `shaped = a·level + (1 − a)·g`, `g` rising over Attack (its progress), then 1 while the key is held. Below 1 a hit becomes a strike over a held push: after the Fall the note rests at `1 − a` until note-off. A new Rest phase keeps the voice alive then.
- Note-off: Release falls from the shaped level at the same `p·ts/Release` slope (so at a = 1, a note-off during Attack or Fall is exactly today's), bent by Curve.
- Output `clamp(shaped·gain, 0, 1)`.

**Specialty (ADSR):**
- Attack 0 → p (on the ADSR `p = 1 − (1 − S)·(1 − vtp)`, see *As built* below), Decay p → Sustain, Sustain, Release from the shaped level at note-off to 0 over Release (`fix-specialty-adsr-release`'s law); each stage's step × ts; Curve bends Decay and Release, and Attack only above 0; Env Amount blends with `g` (rising over Attack, then 1 while held); output `clamp(shaped·gain, 0, 1)`.

*As built (maintainer, 2026-12-06, at task 5.2):* the ADSR's peak is relative to Sustain, `p = 1 − (1 − S)·(1 − vtp)` (Sustain at 0, 1.0 at 1, exactly 1.0 at the neutral value), not the AD's `0.5 + 0.5·vtp`. With the AD's law the default peak (0.75) sat on the default Sustain (0.7) and Decay stopped acting (below).

*As built (maintainer, 2026-12-06, after the A/B gate):* Curve is asymmetric on the AD and ADSR attacks. The attack scales the contact force of strikes that land in its first milliseconds, so bending it to a slow start all but silenced them (Hand Strike −60 dB, Drumstick and Tension Snap −16 dB at Curve −1). Bending only the falls left Curve inert on most hits (the contact is over before the fall). So Curve above 0 (a fast start) bends the attack too, and Curve below 0 bends the falls only; the MSEG is unchanged.

**Neutral values:** Env Amount 1, Vel To Peak 1, Global Time 1, Vel To Level 0, Vel To Time 0, Curve 0. Every operation is then an exact identity (`x·1`, `x + 0`, the tracker returned unbent), proven by a test against in-test copies of today's AD and ADSR.

### 3. Old state keeps its sound

A preset or project from before this change carries no marker. On load:
- **Presets** (`migrate_preset_json`): when the preset's exciter is a Hit or Specialty model, the six modifiers are set to the neutral values; each kit pad likewise by its own exciter. The preset is marked (`gesture_modifiers_all_families`), the schema stays at 4.
- **Projects** (`filter_state`): a persisted marker like `position-wander-full-range`; state without it and with a non-friction exciter gets the neutral values.
- Friction state is untouched (the modifiers already acted). Trade-off: a migrated Hit preset later switched to Bow plays Bow with the neutral values, not the defaults it never used.

Host automation can't be migrated: **BREAKING** for the sound of the six parameters' automation on Hit and Specialty patches.

### 4. Factory bank and clips

Curated presets keep their values (mostly the defaults); experimental presets keep their seeded (varied) values, which now act. The seeder re-levels at the committed tries; character checks must pass, or the change stops and asks. Kits: pads re-levelled like earlier changes (the pad leveller doesn't converge; report the shift). Every guide clip regenerates (the base patch is Hand Strike): the six Gesture Modifier rows now differ, which answers the maintainer's request to have their clips use the modifiers.

### 5. A/B gate

Before reseeding, render Hand Strike and Pneumatic Jet on Plate with each modifier at its minimum, default and maximum, plus a velocity ladder at the defaults, old vs new. The maintainer listens and confirms (or adjusts a law). Only then reseed and regenerate clips.

## Risks / Trade-offs

- [Default patch about 3.5 dB quieter and velocity-sensitive] → the bank re-levels; new instances are quieter at the default patch (measured and reported).
- [Env Amount below 1 turns a drum hit into a held push] → that's the friction behaviour applied to hits; the Wiki says so; kits ship at 1.
- [Experimental presets with random Curve or Global Time change character] → character checks; stop and ask if they fail.
- [Voice lifetime] → the Rest phase must count as active in the voice's end check, and Release must still reach Idle.

## Migration Plan

See Decision 3.

## Measurements

### Decision 1: the hide prototype (2026-12-06, reverted)

Web app at 1280 px canvas width (CSS px), the exciter column's panel hidden for non-friction exciters:

| Exciter | Page height today | Hidden |
|---|---|---|
| Hand Strike | 1423 | 1343 |
| Pneumatic Jet | 1343 | 1343 (another column is taller) |
| Bow | 1745 | 1745 |

The page height already changes between families today (1343–1745). The maintainer chose to make the modifiers act instead.

### A/B gate (2026-12-06)

The guide's base patch (Plate, Space off, Render), C4 held 1 s at velocity 100, 3 s; "before" is the neutral values, which the envelope tests prove equal the envelopes before this change. RMS over the render, change from before (dB). Clips in `clips/` (Hand Strike and Pneumatic Jet, each case, and a velocity ladder 40/70/100/127).

| Exciter | Before | Defaults | Curve −1 | Curve −0.5 | Curve +1 | Global Time 0.3 | Global Time 3 | Env Amount 0 |
|---|---|---|---|---|---|---|---|---|
| Hand Strike | −16.0 | −2.0 | −60.0 | −30.9 | +1.0 | −11.9 | +2.1 | −0.6 |
| Felt Mallet | −23.5 | −2.5 | −1.5 | −2.0 | −2.0 | −9.0 | −0.3 | −1.1 |
| Hard Mallet | −21.2 | −1.6 | −5.2 | −3.3 | +0.1 | −5.0 | +0.7 | −0.5 |
| Drumstick | −17.0 | −1.2 | −16.1 | −7.4 | +0.7 | −7.8 | +1.8 | −0.3 |
| Wire Brush | −14.1 | −1.3 | −1.5 | −1.4 | −1.1 | −6.6 | −1.7 | −0.2 |
| Metal Pipe | −25.4 | −1.5 | −10.1 | −4.9 | +0.7 | −6.8 | +1.3 | −0.3 |
| Metal Chain | −19.2 | −2.8 | −1.3 | −1.8 | −4.6 | −1.3 | −8.0 | +1.4 |
| Pneumatic Jet | −11.4 | −0.6 | −0.1 | −0.3 | −1.1 | +0.4 | −1.5 | +0.6 |
| Electromagnetic Hum | −11.2 | −0.3 | −0.0 | −0.1 | −0.6 | +1.3 | −0.9 | +0.4 |
| Tension Snap | −22.4 | −3.4 | −16.3 | −10.8 | +1.4 | −14.5 | +5.5 | −1.1 |
| Particle Rain | −13.7 | −0.9 | −0.6 | −0.7 | −1.0 | +0.7 | −1.2 | +1.1 |

Hand Strike, other cases (from before): Vel To Peak 0 −4.9, 1 −0.5; Vel To Level 0 −1.4; Vel To Time 0 −1.9, 1 −2.6; Env Amount 0.5 −1.2. Ladder at the defaults −2.0 dB (velocity now also scales the envelope). Pneumatic Jet ladder −0.8 dB.

Found:
- The AD's Attack scales a hit's contact force, which lands in its first milliseconds, so a slow-starting attack (Curve below 0, or Global Time below 1) weakens the strike: Hand Strike −60 dB at Curve −1, −31 dB at −0.5; Drumstick and Tension Snap −16 dB.
- `excess_drive_is_reduced_not_clipped` fails at the defaults: Hand Strike on Chain +3.2 dB and Wire Brush on Coil Spring +4.9 dB with 12 dB of extra drive (bound 3 dB), because the default note is now quieter than the governor's threshold. The maintainer relaxed the bound to 5 dB.

Decisions at the gate (maintainer, 2026-12-06): go ahead with the laws; Curve asymmetric (above); drive bound 5 dB.

Curve after the change (same render, dB from before):

| Exciter | Curve −1 | Curve −0.5 | Curve +1 |
|---|---|---|---|
| Hand Strike | −2.0 | −2.0 | +1.0 |
| Felt Mallet | −2.8 | −2.7 | −2.0 |
| Hard Mallet | −1.6 | −1.6 | +0.1 |
| Drumstick | −1.2 | −1.2 | +0.7 |
| Wire Brush | −1.2 | −1.2 | −1.1 |
| Metal Pipe | −1.5 | −1.5 | +0.7 |
| Metal Chain | −1.3 | −1.8 | −4.6 |
| Pneumatic Jet | −0.1 | −0.3 | −1.1 |
| Electromagnetic Hum | −0.0 | −0.1 | −0.6 |
| Tension Snap | −3.4 | −3.4 | +1.4 |
| Particle Rain | −0.6 | −0.7 | −1.0 |

The `curve_-1` and `curve_1` clips were re-rendered with it.

### Bank, control response and the ADSR peak (2026-12-06)

**Control response (task 5.2).** `gesture_modifiers_act_on_struck_and_specialty_notes` measures the six modifiers on Hand Strike and Pneumatic Jet (Plate, the clip patch). All pass except, at first, Vel To Peak on the jet: level 0.25 dB, envelope 0.81 dB (floor 1 dB). At the default Sustain 0.7 the note settles after Attack + Decay (350 ms) and the peak only shapes the start; with Sustain 0.3 it acts (level 1.2, envelope 1.7 dB; 6.0 dB at Sustain 0). Maintainer: measure the jet's Vel To Peak with Sustain 0.3 (spec scenario updated).

`every_sound_shaping_control_changes_its_note` then failed on Env Decay (measured on the jet): level 0.05, envelope 0.16, width 0.45 dB. Decay falls from the peak to Sustain, and the default peak 0.75 sat on Sustain 0.7. Before this change (peak 1.0) it passed only by width (2.1 dB; level 0.33, envelope 0.77 dB). Options measured:

| Law | Env Decay | Vel To Peak on the jet (Sustain 0.7 / 0.3) |
|---|---|---|
| AD's `0.5 + 0.5·v` | inert (width 0.45 dB) | 0.25 / 1.21 dB level |
| `S + (1 − S)·v` (chosen) | acts (width 1.24 dB; level 0.14, envelope 0.43 dB) | 0.17 / 1.49 dB level |
| `S + (1 − S)·(0.5 + 0.5·v)` | acts (width ~1.3 dB) | 0.09 / 0.91 dB level |

Maintainer: the peak relative to Sustain (written `1 − (1 − S)·(1 − v)` so the neutral value is exactly 1.0; `vel_to_peak_sets_the_adsr_overshoot`, the neutral ADSR test unchanged).

**Reseed (task 5.1).** The seeder run on musl on the base and on the change (at the final laws); the presets whose stored level or try differ between the two runs take the change's level at their committed try, the rest keep the committed entry. Both runs re-draw the same four presets (`felt_mallet/tank`, `metal_chain/plate`, `stiff_point_scrape/sheet_metal`, `tension_snap/chain`), already at their committed tries; the base alone also re-draws `felt_mallet/pipe` and `metal_chain/sheet_metal` (chaotic on musl; kept at try 0 as committed).
- 132 presets re-levelled, 86 of them louder (Output up, the notes being softer at the default modifiers): 34 curated (bass 10, lead 7, drones 5, percussion 12; −0.43 to +4.42 dB of Output, median +0.51; most Chain Snap, Tension Snap on Chain) and 98 experimental (every Hit and Specialty exciter; −4.35 dB `tension_snap/plate` to +6.48 dB `hand_strike/plate`, median +0.09). No friction preset moved.
- Beam Anvil failed its percussion character check (−29.3 dB at 1.5 s, bound ≤ −30 dB): its softer default strike leaves the I-Beam's tail higher against the peak. Measured: Damping 0.75 −29.8, Damping 0.8 −31.3, Rust 0.3 −29.6, Vel To Peak 1 −32.8 dB. Maintainer: Damping 0.7 → 0.8 (Output 1.239 → 1.222).
- Drum kits: the pad leveller doesn't converge (the base's own run moves pads −10.6 to +5.9 dB from the committed levels), so each pad's level moved by how much this change moves it: the leveller's first correction step from its committed level, change minus base on musl. Shifts −2.6 to +6.6 dB, median +1.2 (per kit, median: Foundry +1.7, Scrapyard +1.2, Pipe +1.2, Rust Belt +0.9, Boiler Room +2.0, Rail Yard +1.2, Wire +1.3, Sheet Storm +1.4, Clockwork +0.9, Junk Percussion +2.7).
- Every preset file gains the `gesture_modifiers_all_families` marker (else the loader would neutralise its modifiers).
- `level_stability_rejects_a_knife_edge_preset`: `felt_mallet/tank` try 0 no longer sits on a knife edge (1.47 dB, threshold 2 dB). The fixture moved to `metal_chain/plate` try 0 (4.72 dB), which the bank re-draws to try 2.

### Close-out (2026-12-06)

- `cargo fmt --check` clean; clippy `-D warnings` (CI lane) clean.
- `cargo test --workspace --no-default-features`: 677 passed, 0 failed, 39 ignored. `cargo test --lib` (GUI lane): 674 passed, 0 failed, 37 ignored. `no_alloc`: 15 passed. `internals_wiki`: 9 passed. `npm run check -- --complete`: 149 pages, 149 parameters.
- musl (release): the envelope, migration, bank and control-response tests (43) and `tests/bow_exciter.rs` pass.
- `cargo doc`: no new warnings (only the vendored `nih_log` deprecations).
- `tests/bow_exciter.rs::bow_and_hand_strike_produce_different_output` compared the two energies (> 1.5×); the softer default Hand Strike brought it to 1.19× while the waveforms stay unrelated. It now compares the waveforms: difference energy over their summed energy 1.00 (bound > 0.5; 0 would be the same output).
- Guide: 511 clips regenerated (16 MB); the six Gesture Modifier rows now differ (they render on Hand Strike).
