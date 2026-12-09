# Design

## Context

See proposal.md for why. Current code (`dev`, 2026-11-26):

- `src/dsp/post_processing/lorenz_drive.rs:193-201`, `tube_saturate`: linear below 0.5, then `sign · (0.5 + u/(1 + u²))` with `u = |x| − 0.5`. `u/(1+u²)` peaks at `u = 1`, so the curve peaks at 1.0 for `|x| = 1.5` and falls to 0.845 at 3 and 0.712 at 5.
- `:123` `driven = input·(1 + 0.5·amount)`: ×3.5 at Drive Amount 5. `:137` the chaos multiplies the gain by up to 1.9. `:147` the product is clamped to ±5 before the curve.
- `:180-191` `mix`: the curve's output is clamped to ±1, then crossfaded with the dry input by `amount/5`. The crossfade and its tests (`mix_is_a_crossfade`, the `post-chain-drive` spec) are not touched.
- The drive has no oversampling (`docs/internals/Filter-and-Drive.md`: "All three run at the host rate"). The fold's extra harmonics alias.
- `docs/internals/Filter-and-Drive.md:147` already describes the fold and says its intent is undocumented.

The review's numbers hold on current code (checked by evaluating the formula; 0.845 at 3, 0.712 at 5).

## Goals / Non-Goals

**Goals:**
- Let the maintainer choose by ear between a documented foldback (A) and a monotonic curve (B), with clips that make the difference audible.
- Implement the choice with a test that pins the curve's shape, and close R8.

**Non-Goals:**
- Oversampling the drive. It would cut the aliasing of either curve, but costs CPU on both channels and is a separate decision.
- Changing the drive's gain, the chaos, the starvation or the dry/wet crossfade.
- The master drive on the voice mix (`src/lib.rs`), which has its own curve.

## Decisions

### 1. Render first, decide, then implement

Task group 1 renders the A/B material with a test-only switch on `LorenzDrive` (`#[cfg(test)] fold_back: bool`, the same pattern as `starvation_stage_enabled`), so both curves run from the same build:
- a 100 Hz and a 1 kHz sine at input peaks 0.5, 1, 2 and 4, through the drive at Drive Amount 5, chaos 0;
- the factory presets with the highest Drive Amount (found from the bank; the experimental grid varies Drive Amount, so several sit near 5), at velocity 100 and 127;
- the default patch with Drive Amount 5 and Chaos Depth 1.

Clips go to the change's folder as 48 kbps Opus (the guide clips' settings), with a table of each clip's peak, RMS and the energy above 10 kHz for A and B. Implementation (group 2) waits for the maintainer's choice, recorded in this file.

### 2. Recommended curve (B): `0.5 + 0.5·tanh(2·(|x| − 0.5))`

- Slope 1 at the knee, like today's curve (`d/du [u/(1+u²)] = 1` at `u = 0`), so the knee stays smooth: no new kink.
- Within 0.028 of today's curve up to 1.5 (largest gap at 1.25: 0.953 vs 0.980). Moderate drive keeps its tone; only hot peaks change.
- Monotonic, asymptotic to 1: hot peaks sit near full scale instead of folding. Fewer high harmonics than the fold, so less aliasing.
- Alternatives considered:
  - `tanh` with gain 2.2: closer to today's curve (0.017) but slope 1.1 at the knee, a small kink.
  - Hold at 1.0 above 1.5 (today's curve, clamped after its peak): monotonic, but the derivative jumps to 0 at 1.5 and the ±1 clamp then acts as a hard clip, which adds harmonics.
  - A table lookup (as the diode stage does): not needed for one `tanh` per sample per channel, but measured in task 2.3 if the CPU cost shows.

### 3. What the spec becomes under each choice

- **B (as written in `specs/post-chain-drive/spec.md`):** "The saturation curve never folds back".
- **A:** the delta is replaced by a requirement "Hot inputs fold back", pinning today's curve: linear below 0.5, output 1.0 at an input of 1.5, falling to 0.845 ± 0.001 at 3 and 0.712 ± 0.001 at 5, odd-symmetric. The docs then call the fold a feature, and say it aliases.

### 4. Proving moderate settings barely move

Under B, the change is not bit-identical anywhere above an input of 0.5. The proof is the bank: `curated_measurements_table` before and after, and the per-preset RMS change, recorded in Measurements. Presets that never drive the curve past 0.5 are bit-identical; a render-hash comparison against a clean worktree lists which ones are.

## Risks / Trade-offs

- [B makes some presets louder: a fold that pulled peaks down to 0.71 now holds them near 1] → the seeder re-levels every preset; the bank's floor and character tests must pass; Measurements lists every preset that moves more than 0.5 dB.
- [B removes a sound someone liked] → that is why group 1 renders the clips before any code changes; A remains a complete outcome.
- [`tanh` cost per sample] → measured with the `post_processing_chain` benchmark (task 2.3); if it costs more than noise, use the diode stage's tanh table.

## Migration Plan

No migration: no parameter changes meaning, and presets and projects store parameter values, not curves. Under B, existing user presets with a high Drive Amount sound different above an input of 1.5; the Wiki's Overdrive page says so.

## Measurements

### Decision (2026-12-04): A, keep the foldback

The maintainer listened to the A/B clips and chose **A**: today's curve stays, documented as a feature. The spec delta is "Hot inputs fold back", from Decision 3. B-only tasks are not needed: 2.3 (benchmark), 2.4 (reseed) and 3.3 (guide clips).

*As built:* the test-only switch, the candidate curve and the two A/B tests were removed once the choice was made, as `m14-quality-reaches-held-notes` removed its prototype. The tables below are their record. The tests are in the commit "Render the drive curve's A/B for the foldback decision (R8), in progress", if the decision is ever reopened. `tube_saturate` is unchanged. Its doc comment now calls the fold intended, and `tube_curve_folds_back_as_documented` pins the spec's values.

### A/B material (task group 1, 2026-12-04)

Rendered by `lorenz_fold_ab::render_drive_fold_ab` (ignored; `src/lib.rs`) from one build through the test-only switch (`FOLD_BACK_DEFAULT`, `LorenzDrive::fold_back`). A is today's folding curve, B the monotonic candidate. Clips are in `clips/` as `<name>-A.opus` / `<name>-B.opus`, at 48 kbps Opus, the guide clips' bitrate. The sine clips are lowered 6 dB in both versions, because they are at full scale. The table is measured before encoding, on the plugin's limited output. B−A diff is the RMS of the difference relative to A's RMS. Curve input is what the curve saw: its peak, and the share of samples above the knee (0.5) and above the fold (1.5). The sines run through the drive alone at Drive Amount 5 (gain ×3.5), with chaos and starvation off. The other clips are full plugin renders of note 60, held 1.5 s, 3 s long. The chords are notes 48–72, six of them, held 2 s, 4 s long, at velocity 127.

| clip | peak A | peak B | RMS A dBFS | RMS B dBFS | >10 kHz A dB | >10 kHz B dB | B−A diff dB | curve input (peak, % > 0.5, % > 1.5) |
|---|---|---|---|---|---|---|---|---|
| sine-100hz-peak0.5 | 1.000 | 0.993 | -1.43 | -1.53 | -89.8 | -89.7 | -35.6 | 1.75, 81.2 %, 34.6 % |
| sine-100hz-peak1 | 1.000 | 1.000 | -1.57 | -0.65 | -84.3 | -85.1 | -16.6 | 3.50, 91.2 %, 72.1 % |
| sine-100hz-peak2 | 1.000 | 1.000 | -2.37 | -0.31 | -74.9 | -76.4 | -10.2 | 5.00, 95.4 %, 86.2 % |
| sine-100hz-peak4 | 1.000 | 1.000 | -2.67 | -0.15 | -60.3 | -61.1 | -8.9 | 5.00, 97.9 %, 92.9 % |
| sine-1000hz-peak0.5 | 1.000 | 0.993 | -1.43 | -1.53 | -47.7 | -45.9 | -35.6 | 1.75, 79.2 %, 37.5 % |
| sine-1000hz-peak1 | 0.993 | 1.000 | -1.57 | -0.65 | -34.8 | -35.4 | -16.6 | 3.50, 87.5 %, 70.8 % |
| sine-1000hz-peak2 | 0.983 | 1.000 | -2.36 | -0.30 | -19.8 | -22.6 | -10.3 | 5.00, 95.8 %, 87.5 % |
| sine-1000hz-peak4 | 0.983 | 1.000 | -2.73 | -0.19 | -15.0 | -19.4 | -8.9 | 5.00, 95.8 %, 95.8 % |
| driven_pipe_lead-v100 | 0.197 | 0.197 | -18.29 | -18.29 | -50.7 | -50.7 | identical | 0.30, 0.0 %, 0.0 % |
| driven_pipe_lead-v127 | 0.200 | 0.200 | -18.18 | -18.18 | -50.3 | -50.3 | identical | 0.32, 0.0 %, 0.0 % |
| hard_mallet-plate-v100 | 0.870 | 0.870 | -19.48 | -19.48 | -65.2 | -65.2 | -124.7 | 0.53, 0.0 %, 0.0 % |
| hard_mallet-plate-v127 | 0.848 | 0.848 | -19.65 | -19.65 | -65.1 | -65.1 | identical | 0.49, 0.0 %, 0.0 % |
| drumstick-chain-v100 | 0.492 | 0.492 | -19.48 | -19.48 | -51.5 | -51.5 | identical | 0.46, 0.0 %, 0.0 % |
| drumstick-chain-v127 | 0.499 | 0.499 | -19.36 | -19.36 | -51.2 | -51.2 | identical | 0.47, 0.0 %, 0.0 % |
| electromagnetic_hum-taut_cable-v100 | 0.155 | 0.155 | -17.81 | -17.81 | -51.8 | -51.8 | identical | 0.48, 0.0 %, 0.0 % |
| electromagnetic_hum-taut_cable-v127 | 0.154 | 0.154 | -17.85 | -17.85 | -51.3 | -51.3 | identical | 0.47, 0.0 %, 0.0 % |
| pneumatic_jet-coil_spring-v100 | 0.345 | 0.345 | -18.73 | -18.73 | -89.0 | -89.0 | identical | 0.03, 0.0 %, 0.0 % |
| pneumatic_jet-coil_spring-v127 | 0.425 | 0.425 | -20.35 | -20.35 | -86.6 | -86.6 | identical | 0.04, 0.0 %, 0.0 % |
| tension_snap-pipe-v100 | 0.292 | 0.292 | -19.36 | -19.36 | -67.2 | -67.2 | identical | 0.12, 0.0 %, 0.0 % |
| tension_snap-pipe-v127 | 0.316 | 0.316 | -18.51 | -18.51 | -65.8 | -65.8 | identical | 0.13, 0.0 %, 0.0 % |
| hand_strike-industrial_cog-v100 | 0.255 | 0.255 | -19.39 | -19.39 | -85.8 | -85.8 | identical | 0.11, 0.0 %, 0.0 % |
| hand_strike-industrial_cog-v127 | 0.310 | 0.310 | -18.36 | -18.36 | -84.2 | -84.2 | identical | 0.16, 0.0 %, 0.0 % |
| default-drive5-chaos1-v100 | 0.645 | 0.645 | -9.21 | -9.21 | -45.3 | -45.3 | -124.8 | 0.56, 0.3 %, 0.0 % |
| default-drive5-chaos1-v127 | 0.688 | 0.687 | -8.75 | -8.75 | -43.0 | -43.0 | -79.9 | 0.76, 5.0 %, 0.0 % |
| chord-default-drive5-chaos1 | 0.775 | 0.773 | -8.38 | -8.38 | -40.2 | -40.2 | -46.5 | 2.69, 11.8 %, 2.5 % |
| chord-metal_chain-industrial_cog | 0.212 | 0.212 | -18.66 | -18.67 | -58.8 | -58.8 | -56.6 | 1.13, 33.5 %, 0.0 % |
| chord-metal_chain-industrial_cog-drive5 | 0.238 | 0.237 | -16.61 | -16.56 | -56.4 | -56.4 | -37.5 | 2.60, 57.9 %, 30.0 % |

"identical" means a difference below −200 dB: the curve input never passed the knee.

**What the proposal guessed wrong: the factory bank never reaches the fold.** `lorenz_fold_ab::scan_bank_tube_inputs` renders every factory preset at velocity 127 (note 60, off at 1 s, 2 s long), with A and B.
- 206 of 214 are bit-identical between A and B.
- In the 8 that differ, the curve input passes the knee, but none passes 1.5. Their RMS moves by at most −0.008 dB.
- The highest Drive Amount in the bank is 1.165 (gain ×1.58, wet share 23 %). The hottest curve input is 1.12 (`experimental/metal_chain/industrial_cog`).
- So under B the reseed and the guide clips would barely move. That risk in the proposal mostly goes away.

| preset (the 8 that differ) | curve peak | % > 0.5 | % > 1.5 | RMS B − A dB |
|---|---|---|---|---|
| experimental/metal_chain/industrial_cog | 1.12 | 34.42 | 0.000 | -0.008 |
| experimental/tension_rise/sheet_metal | 0.67 | 24.55 | 0.000 | -0.001 |
| experimental/particle_rain/taut_cable | 0.62 | 17.81 | 0.000 | -0.000 |
| experimental/metal_chain/tank | 0.55 | 4.23 | 0.000 | +0.000 |
| experimental/tension_snap/coil_spring | 0.55 | 0.09 | 0.000 | +0.000 |
| experimental/drumstick/industrial_cog | 0.52 | 1.64 | 0.000 | +0.000 |
| experimental/bow/plate | 0.51 | 0.18 | 0.000 | +0.000 |
| experimental/drumstick/sheet_metal | 0.51 | 0.01 | 0.000 | +0.000 |

**Where the fold is heard:**
- **Drive alone, hot input.** The difference is −9 to −17 dB under the signal. B is up to 2.5 dB louder (the fold pulls the peaks down to 0.71). At 1 kHz, B has 2.8–4.4 dB less energy above 10 kHz: fewer folded harmonics, so less aliasing.
- **Full plugin, chords at Drive 5.** Curve input reaches 2.6–2.7. The difference is −37.5 to −46.5 dB under the signal, and RMS within 0.05 dB: the chain after the drive (BODY, Space, diode stage, limiter) hides most of it.
- **Single notes**, even the default patch at Drive 5 and Chaos 1 at velocity 127, stay under 1.5.

Added to design.md's list: the three chord renders. Single notes never reached the fold, so with only the listed material the A/B would have had nothing to compare outside the sines.
