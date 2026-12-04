# Design: m14-quality-reaches-held-notes

## Context

Checked on `dev` (2026-11-26):
- `quality_mode_count_scale` (`src/lib.rs:155-162`) maps Eco/Normal/High/Render to 0.5/1/1.5/2. It is read only at note-on (`src/lib.rs:703`, and `:766` for kit pads) and stored in the voice's controls (`src/voice/mod.rs:274`), which pass it to `rebuild_in_place` (`src/dsp/resonators/core.rs:1170`).
- The generator asks for `round(base × scale)` modes (`core.rs:855-872`). After generation the bank is transformed (Damage adds companion modes), pruned of unsoundable modes, weighted by `brightness_weight(index, full_count)` and normalized to `STRIKE_LEVEL_REF` (`core.rs:1213-1247`).
- The clipper part of Quality switches at once (`post_chain.rs:97-101`); O9 (`smooth-quality-switch-and-stereo-factory`) makes that switch click-free.
- The `modal-bank` spec's "Retuned notes keep every mode they can reach" says a kept mode stays for the whole note.
- Documented today in README:101, `docs/internals/Modal-Resonator.md:188` and the Wiki's `quality.mdx:23`.

## Goals / Non-Goals

**Goals:** a downward Quality switch relieves CPU at once without a click; or, under B, the current behaviour pinned by a test.

**Non-Goals:** making a held note sound exactly like a fresh note at the new quality (its weights and normalization were set for the old bank); adding modes to held notes on an upward switch; kit pads' stored sound (they already follow the live quality at note-on only).

## Decisions

### Which modes go

Option A keeps the first `n_new` modes of the held bank and fades the rest, where `n_new` is the mode count a fresh note of that object, pitch and damage would get at the new quality. That is only right if a lower-quality bank is close to a prefix of a higher one (the low modes, which carry the pitch and most of the energy). Task 1.1 checks it per object from the golden-fixture cases: for each object, compare an Eco bank's frequencies with the first modes of the Render bank. Where it isn't a prefix (Damage companions interleave, Industrial Cog's fixed 12 modes, Pipe capped at 9), drop by highest frequency instead, which the fade makes safe either way. Record per object which rule holds.

### How they go

A per-resonator `active_modes` limit and a gain ramp on the modes between the new and old limit:
- the voice manager sees the live scale change (passed in per block, as the post-chain parameters are) and calls `set_quality_scale` on every sounding voice;
- the resonator ramps the doomed modes' output gain from 1 to 0 over 20 ms (converted with `rate`), then shortens its processed range to `active_modes`;
- no allocation and no reordering: the modes stay where they are, the loop's upper bound shrinks. The per-sample loop gains nothing while no fade runs (the fade is a separate, `#[cold]` path, per CLAUDE.md "Keep cold paths out of line in hot loops").

*Alternatives:* rebuilding the bank at the new quality (resets the modes: the ringing note would vanish or re-strike); crossfading two banks (the new bank isn't excited, same problem, and double CPU during the fade). Rejected.

### Option B

No engine change. Add `held_notes_keep_their_mode_count_on_a_quality_change` and keep the docs; the spec delta becomes "A held note keeps its mode count until it ends; the next notes use the new quality", with the MODIFIED requirement dropped.

## Risks / Trade-offs

- [Dropping modes changes a held note's timbre at the switch] → it's the point of the switch; the 20 ms fade avoids a click, and only downward switches do it.
- [Level drop on trim] → measure: struck notes at C2/C4/C6 per object, RMS before and after a Render→Eco switch; expect under 1 dB (the dropped modes are the high, quiet ones). Recorded, not specced, because normalization isn't redone.
- [Hot-loop cost] → bench `voice_manager_sixteen_voices` with `scripts/bench_ratios.py 5`; must stay within noise; hash a fixed-quality render to prove bit-identity.

## Migration Plan

None. No parameter, preset or project format changes.

## Measurements

### Which modes go (task 1.1)

`print_quality_prefix_table` (an ignored test, removed with the prototype after the choice; the table is what it printed): for each object at C2/C4/C6 and Damage 0/1, the Eco bank (scale 0.5) against the Render bank (scale 2), and the level of a struck Render bank over 0.2–0.7 s when the modes beyond the Eco count are silenced at 0.2 s, by three rules: keep the first `n` (prefix), keep the `n` lowest frequencies, or keep the shortest run from the first mode that holds the `n` lowest (span).

| Object | Note | Damage | Eco | Render | Prefix | Prefix rule dB | Lowest-n rule dB | Span | Span dB |
|---|---|---|---|---|---|---|---|---|---|
| Pipe | C2 | 0 | 3 | 9 | yes | -0.01 | -0.01 | 3 | -0.01 |
| Pipe | C2 | 1 | 6 | 18 | no | -0.03 | -0.03 | 6 | -0.03 |
| Pipe | C4 | 0 | 3 | 9 | yes | -0.00 | -0.00 | 3 | -0.00 |
| Pipe | C4 | 1 | 6 | 18 | no | -0.00 | -0.00 | 6 | -0.00 |
| Pipe | C6 | 0 | 3 | 9 | yes | -0.00 | -0.00 | 3 | -0.00 |
| Pipe | C6 | 1 | 6 | 18 | no | -0.11 | -0.11 | 6 | -0.11 |
| Plate | C2 | 0 | 4 | 16 | no | -0.98 | -0.16 | 6 | -0.10 |
| Plate | C2 | 1 | 8 | 32 | no | -1.05 | -0.19 | 12 | -0.12 |
| Plate | C4 | 0 | 4 | 16 | no | -0.45 | -0.02 | 6 | -0.01 |
| Plate | C4 | 1 | 8 | 32 | no | -0.51 | -0.03 | 12 | -0.02 |
| Plate | C6 | 0 | 4 | 16 | no | -18.71 | -0.09 | 6 | -0.09 |
| Plate | C6 | 1 | 8 | 32 | no | -9.96 | -0.07 | 12 | -0.07 |
| Tank | C2 | 0 | 4 | 16 | yes | -0.00 | -0.00 | 4 | -0.00 |
| Tank | C2 | 1 | 8 | 32 | no | -0.00 | -0.00 | 8 | -0.00 |
| Tank | C4 | 0 | 4 | 16 | yes | -0.00 | -0.00 | 4 | -0.00 |
| Tank | C4 | 1 | 8 | 32 | no | -0.00 | -0.00 | 8 | -0.00 |
| Tank | C6 | 0 | 4 | 16 | yes | -0.00 | -0.00 | 4 | -0.00 |
| Tank | C6 | 1 | 8 | 32 | no | -0.00 | -0.00 | 8 | -0.00 |
| Chain | C2 | 0 | 5 | 20 | yes | -3.84 | -3.84 | 6 | -3.84 |
| Chain | C2 | 1 | 10 | 40 | no | -4.15 | -4.08 | 12 | -2.94 |
| Chain | C4 | 0 | 5 | 20 | yes | -1.96 | -1.96 | 6 | -1.96 |
| Chain | C4 | 1 | 10 | 40 | no | -3.04 | -2.55 | 12 | -2.20 |
| Chain | C6 | 0 | 5 | 20 | yes | -3.11 | -3.11 | 6 | -3.11 |
| Chain | C6 | 1 | 10 | 40 | no | -4.41 | -4.70 | 12 | -4.15 |
| IBeam | C2 | 0 | 4 | 16 | yes | -0.01 | -0.01 | 4 | -0.01 |
| IBeam | C2 | 1 | 8 | 32 | no | -0.03 | -0.03 | 8 | -0.03 |
| IBeam | C4 | 0 | 4 | 16 | yes | -0.00 | -0.00 | 4 | -0.00 |
| IBeam | C4 | 1 | 8 | 32 | no | -0.00 | -0.00 | 8 | -0.00 |
| IBeam | C6 | 0 | 4 | 16 | yes | -0.00 | -0.00 | 4 | -0.00 |
| IBeam | C6 | 1 | 8 | 32 | no | -0.00 | -0.00 | 8 | -0.00 |
| TautCable | C2 | 0 | 4 | 16 | yes | 0.00 | -0.07 | 4 | 0.00 |
| TautCable | C2 | 1 | 8 | 32 | no | -0.00 | -0.31 | 8 | -0.00 |
| TautCable | C4 | 0 | 4 | 16 | yes | -0.00 | -0.03 | 4 | -0.00 |
| TautCable | C4 | 1 | 8 | 32 | no | -0.00 | -0.17 | 8 | -0.00 |
| TautCable | C6 | 0 | 4 | 16 | yes | -0.00 | -0.00 | 4 | -0.00 |
| TautCable | C6 | 1 | 8 | 32 | no | -0.01 | -0.05 | 8 | -0.01 |
| CoilSpring | C2 | 0 | 5 | 20 | yes | -1.47 | -1.47 | 5 | -1.47 |
| CoilSpring | C2 | 1 | 10 | 40 | no | -0.71 | -0.71 | 10 | -0.71 |
| CoilSpring | C4 | 0 | 5 | 20 | yes | -0.34 | -0.34 | 5 | -0.34 |
| CoilSpring | C4 | 1 | 10 | 40 | no | -0.17 | -0.17 | 10 | -0.17 |
| CoilSpring | C6 | 0 | 5 | 20 | yes | -0.56 | -0.56 | 5 | -0.56 |
| CoilSpring | C6 | 1 | 10 | 40 | no | -0.05 | -0.05 | 10 | -0.05 |
| SheetMetal | C2 | 0 | 4 | 16 | yes | 0.00 | -0.01 | 4 | 0.00 |
| SheetMetal | C2 | 1 | 8 | 32 | no | -0.00 | -0.06 | 8 | -0.00 |
| SheetMetal | C4 | 0 | 4 | 16 | yes | 0.00 | -0.00 | 4 | 0.00 |
| SheetMetal | C4 | 1 | 8 | 32 | no | -0.00 | -0.03 | 8 | -0.00 |
| SheetMetal | C6 | 0 | 4 | 8 | yes | 0.00 | -0.00 | 4 | 0.00 |
| SheetMetal | C6 | 1 | 8 | 16 | no | 0.00 | -0.00 | 8 | 0.00 |
| IndustrialCog | C2 | 0 | 12 | 12 | yes | 0.00 | 0.00 | 12 | 0.00 |
| IndustrialCog | C2 | 1 | 24 | 24 | yes | 0.00 | 0.00 | 24 | 0.00 |
| IndustrialCog | C4 | 0 | 12 | 12 | yes | 0.00 | 0.00 | 12 | 0.00 |
| IndustrialCog | C4 | 1 | 24 | 24 | yes | 0.00 | 0.00 | 24 | 0.00 |
| IndustrialCog | C6 | 0 | 12 | 12 | yes | 0.00 | 0.00 | 12 | 0.00 |
| IndustrialCog | C6 | 1 | 24 | 24 | yes | 0.00 | 0.00 | 24 | 0.00 |

- The Eco bank is a prefix of the Render bank for Pipe, Tank, I-Beam, Taut Cable, Coil Spring, Sheet Metal and Chain without Damage; Industrial Cog has a fixed count (nothing to drop). With Damage the companion modes interleave, so no object is a prefix, and Plate never is (its modes come in grid order, not frequency order).
- Prefix rule: Plate C6 loses 18.7 dB (it drops the low modes that sit late in the grid). Lowest-n rule: at most 0.31 dB everywhere except Chain (−2.0 to −4.7 dB) and Coil Spring (up to −1.5 dB), whose energy really is in their upper modes.
- Span rule: same levels as the lowest-n rule within 0.4 dB, keeping a contiguous run, so modes keep their index and with it their strike weight (the interaction bus weights modes by index) and stereo pan. It keeps more modes than an Eco note only for Plate (6 of 16 instead of 4; 12 of 32 with Damage) and Chain (6 instead of 5; 12 instead of 10).


### The audition and the choice (task 1.2)

A prototype of option A was built to hear it: a held note kept the shortest run of modes, from the first, that holds the `n` lowest of the bank (`n` = a fresh note's count at the new quality, counted by rerunning the note-on generator in the scratch buffers), faded the rest over 20 ms, then cut them, with the pan positions still spread over the note-on count. Rendered through the plugin, Render switched to Eco, with and without it:

| Clip | Modes computed after the switch (A / today) | A against today, 1 s after the switch | Largest step, 50 ms after ÷ before (A / today) |
|---|---|---|---|
| Bowed Beam Drone, C3–G3–C4 held, switch at 3 s | 12 / 48 | −54.4 dB | 0.974 / 0.974 |
| Chain Drag Drone, C3 held, switch at 3 s | 5 / 20 | −16.0 dB (level −12.28 against −12.37 dB) | 0.605 / 0.603 |
| Default patch, C3 struck, switch at 0.2 s | 3 / 9 | −50.0 dB | 0.971 / 0.979 |

Sixteen held Bowed Beam Drone notes: 256 modes at Render; after the switch A computed 64, and the plugin rendered the next 2 s in 0.188 s against 0.301 s today (median of 5 interleaved runs, whole plugin path).

**Choice (maintainer, 2026-12-04): B.** Held notes keep the bank they started with; the next notes get the new count. The prototype was removed. The maintainer also accepted, for the record, the span rule over an exact Eco count, but it isn't needed under B.

*As built (B):* no engine change. `held_notes_keep_their_mode_count_on_a_quality_change` (`src/lib.rs`, plugin level) holds a note at Render, switches to Eco, and checks the held note's bank is unchanged and the next note has a fresh Eco note's count; then the same from Eco to Render. It passes on the current code. The spec delta is B's requirement ("A held note keeps its mode count until it ends"); the MODIFIED requirement is dropped. Group 3 doesn't apply. The docs say it as a deliberate choice, and the Wiki's CPU tips say that Eco relieves only the notes played after the switch.
