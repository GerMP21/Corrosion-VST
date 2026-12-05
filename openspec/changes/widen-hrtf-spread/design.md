# Design: widen-hrtf-spread

## Context

`HrtfSpread::process` (`src/dsp/post_processing/hrtf_spread.rs:58-112`, checked on `dev` 2026-11-26), with `w` = Spread Width and `p` = Listener Proximity:
- below `w = 0.001` it returns the input (`:59-61`);
- `mid = (L+R)/2` is delayed by `w` ms (`:67-80`, the same delay for both channels, not an interaural time difference);
- the delayed mid goes through a one-pole low-pass (`0.8/0.2`) and a high-pass built from it (`0.5/0.5`), mixed as `lpf·(0.5 + 0.3p) + hpf·(0.3 + 0.2p)` (`:88-101`);
- the side is added at `(1 − w/2)` (`:99`, `:103`), then crossfeed `c = 0.3w` mixes the channels (`:106-108`); the net side gain is `(1 − w/2)(1 − 2c)` = `(1 − w/2)(1 − 0.6w)`;
- the output is clamped to ±1.5 (`:110`).

The help (`src/gui/controls.rs:1088`) says "Higher sounds wider"; the Wiki's `dispersion.mdx:42` says the same; Internals `Body-Spread-and-Space.md:75` already states the narrowing.

Two other changes touch this function:
- `rate-invariant-spread-and-ridge-wrap` (R4) converts the proximity one-poles' raw per-sample constants with `rate`, bit-identical at 48 kHz;
- `smooth-space-and-width` (R3) removes the jump at `w = 0` (−3.7 dB at 100 Hz between 0 and 0.001).

## Goals / Non-Goals

**Goals:** Spread does what it says (A) or says what it does (B); no level jump anywhere in its range; the voices' header WIDTH control is untouched.

**Non-Goals:** a real HRTF; changing Listener Proximity's meaning beyond levelling the mid at the default proximity; the header WIDTH (per-voice) control.

## Decisions

### Order: R4, then R3, then this change

1. **R4 first.** It is a pure rate fix, bit-identical at 48 kHz. Landing it first means this change's tests run at every rate from the start, and A's rewrite keeps the rate-converted coefficients rather than re-introducing raw ones.
2. **R3 next.** It is a Required fix with its own small test (continuity at 0), and it lands whatever the maintainer decides here. Under B it is the only engine change the spread gets.
3. **This change last.** It is decided by ear and may rewrite the function. Its tests must keep R3's continuity test and R4's rate tests passing. Under A, R3's crossfade near 0 may become unnecessary, because A's processing is the identity at 0 by construction. If so, A removes it with R3's test still green.

### A: a mid/side widener with the proximity mid faded in

- `side_out = side·(1 + w)`: 1 at 0 (dry), 1.5 at the default, 2 (+6 dB) at 1. No crossfeed, since crossfeed is what narrowed it.
- The mid becomes `mid_out = (1 − w)·mid + w·prox(delayed mid)`. `prox` is the proximity filter mix, scaled so its gain is 1 at low frequencies at `p = 0.5`: today's mix gives 0.65 there, which is the R3 drop. So Listener Proximity still tilts the tone around the default, and Spread doesn't change the level. The 1 ms mid delay stays, scaled by `w`, keeping the stage's "near-field" colour.
- `w = 0` is then exactly the identity. The bypass stays as a cheap path. The ±1.5 safety clamp stays.
- The ranges are unchanged (0–1, default 0.5). Hosts and presets keep their values; the sound changes.

*Alternatives:*
- Keep the old curve below 0.5 and widen above it. That keeps the default's sound, but the control would narrow, then widen.
- Add a new parameter and freeze the old one for old projects. That is two Spread controls, and the old one still narrows.

Both were rejected as worse for users than one honest control.

### B: document

- Help text: "Focuses the mix: higher narrows the voices' own stereo and adds crossfeed and a near-field tone."
- The Wiki's Spread section and ARCHITECTURE say the same.
- The spec delta becomes "Spread focuses the image", with a scenario that the side-to-mid ratio falls as Spread rises.

### Presets under A

The seeder re-levels every preset. Character checks may move: the chords' flatness and the drones' width. Run `curated_measurements_table` before and after, and have the maintainer listen to the curated folders. If a curated preset relied on the old focus, lower its Spread rather than re-voicing it.

## Risks / Trade-offs

- [A changes almost every sound in the bank and in saved projects] → the maintainer listens first (task 1.1). It is marked BREAKING. The Wiki's Troubleshooting says how to get the old focus back: lower Spread, or use the header WIDTH.
- [A wider default patch may sound worse on mono playback] → the mid is kept, so the mono fold-down keeps its level; the side cancels in mono, as any widener's does.
- [Clamping at ±1.5 bites more with +6 dB side] → measure peak levels across the bank; the diode stage after the spread bounds the output anyway.

## Migration Plan

Under A: no preset or project migration is possible (the old narrowing isn't reachable). Presets are reseeded, the change is called BREAKING in the commit and the Wiki, and the Troubleshooting entry explains it. Under B: nothing.

## Measurements

### A/B prototype (task 1.1, 2026-12-05)

A test-only switch (`WIDEN_DEFAULT`, `HrtfSpread::widen`) selects today's remix or option A from one build; the default position is today's code path (`widen_switch_starts_on_todays_remix`). `widen_spread_ab::print_spread_stage_sweep` and `render_widen_spread_ab` (ignored, `src/lib.rs`) print the tables below; the clips are in `clips/` as 48 kbps Opus, `<name>-today` and `<name>-A`.

*As built, prototype:* A drops the design's `(1 − w)·mid` dry term. Added to its own delayed copy (up to 1 ms), the dry mid would comb-filter the mono signal: at the default, notches every 2 kHz about 14 dB deep. The prototype's mid is the proximity-filtered delayed mid only, levelled by 1/0.65; the existing fade below Spread 0.05 keeps Spread 0 the dry input.

The spread stage alone, Proximity 0.5 (stereo noise with a −6 dB side; a 100 Hz mono sine at −9.03 dB RMS):

| Spread | side/mid today dB | side/mid A dB | 100 Hz mono today dB | 100 Hz mono A dB | mono L−R max A |
|---|---|---|---|---|---|
| 0 | −6.01 | −6.01 | −9.03 | −9.03 | 0 |
| 0.25 | 0.75 | 1.51 | −12.78 | −9.04 | 0 |
| 0.5 | −2.28 | 3.10 | −12.78 | −9.04 | 0 |
| 0.75 | −5.96 | 4.44 | −12.78 | −9.04 | 0 |
| 1 | −10.66 | 5.60 | −12.78 | −9.04 | 0 |

A meets the spec on the stage: side/mid rises monotonically (+11.6 dB from 0 to 1), mono stays mono, the 100 Hz level holds within 0.01 dB. Today drops the low end by 3.75 dB as soon as Spread leaves the fade, and narrows above 0.25 (the noise's side/mid at 0.25 is high only because its broadband mid loses its top end).

Presets through the whole plugin, velocity 100 (note: C4 held 2 s; chord: C3 G3 C4 E4 G4 held 3 s). Levels are raw; the clips' A side is level-matched to today's mid RMS, as a reseed would re-level it:

| clip | Spread | side/mid today dB | side/mid A dB | mid today dBFS | mid A dBFS | peak today | peak A |
|---|---|---|---|---|---|---|---|
| default-note | 0.5 | −60.7 | −56.3 | −11.3 | −7.7 | 0.425 | 0.615 |
| default-chord | 0.5 | −55.7 | −52.1 | −10.5 | −7.0 | 0.645 | 0.797 |
| chords-beam_bow_chorale-note | 0.8 | −49.0 | −37.5 | −19.0 | −15.3 | 0.473 | 0.728 |
| chords-beam_bow_chorale-chord | 0.8 | −53.8 | −41.8 | −7.9 | −5.3 | 0.966 | 0.966 |
| chords-glass_cable_choir-note | 0.5 | −25.2 | −25.2 | −16.1 | −12.3 | 0.389 | 0.599 |
| chords-glass_cable_choir-chord | 0.5 | −15.6 | −15.0 | −5.2 | −3.6 | 0.966 | 0.966 |
| hard_mallet-plate-note | 0.87 | −32.4 | −32.6 | −20.7 | −17.8 | 0.870 | 0.966 |
| hard_mallet-plate-chord | 0.87 | −31.5 | −29.2 | −19.0 | −17.1 | 0.966 | 0.966 |
| bow-plate-note | 0.89 | −22.9 | −23.1 | −19.2 | −15.5 | 0.309 | 0.466 |
| bow-plate-chord | 0.89 | −17.5 | −17.6 | −15.6 | −12.6 | 0.547 | 0.644 |

**What this shows:** the voice mix reaching Spread is close to mono: its side sits 15–60 dB under its mid (60 dB on the default patch). Spread can only scale the side that is there, so on the bank A's audible difference is mostly the +3–4 dB level today's stage takes away, which a reseed hands back. The image barely moves except where the side was already being crushed (Beam Bow Chorale, +11.5 dB of side, still 37 dB under the mid). Most of the bank's width comes from Space, after Spread.

