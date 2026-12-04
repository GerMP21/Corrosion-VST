# Design

## Context

See proposal.md for why. Checked on `dev` (2026-11-26):
- `src/dsp/post_processing/hrtf_spread.rs:89-95`: `lpf = lpf·0.8 + x·0.2`; `hpf = hpf·0.5 + (x − lpf)·0.5`, per channel. `set_sample_rate` (`:54-56`) only stores the rate.
- `src/dsp/post_processing/space.rs:250-255`: `dispersion_coeff = 0.5 + 0.4·s + (s − 0.5)·reach` (reach 0.7 below the default, 0.2 above), so 0.15 at Wire Stiffness 0, 0.7 at 0.5 and 1.0 at 1 (the review's "0.5–0.9" predates `fix-inert-controls`). Not rate-converted. The Spring's delay is already converted (`spring_delay_does_not_depend_on_the_sample_rate`).
- `src/dsp/utils/rate.rs:30-37`: `smoother(k, ratio) = 1 − (1 − k)^ratio`, the identity at 48 kHz.
- `src/dsp/exciters/corrugated_drag.rs:62-71`: `position += v_rel · rate::step(0.01, ratio)`, never wrapped; `bump = sin(2π · position / ridge_spacing)`. Ridge Spacing is set only at note-on (`src/voice/mod.rs:1246`, in `note_on_with_controls`). Bow wraps its position (`src/dsp/exciters/bow.rs:120-124`).
- Numbers at the default patch, velocity 100: speed ≈ 0.82 · 0.85 = 0.70, step ≈ 0.007 per sample, position ≈ 336 per second. After 60 s (≈ 20 000) the `f32` spacing is 0.002, 28 % of a step.

## Goals / Non-Goals

**Goals:**
- Proximity and Spring dispersion corners in hertz independent of the sample rate; bit-identical at 48 kHz.
- Corrugated Drag's ridge rate stable for any note length.

**Non-Goals:**
- The aliasing of Corrugated Drag's bumps at extreme settings (documented as a trap; not this change).
- What the spread does to the image (`widen-hrtf-spread`); Bow's Roughness ripple (`fix-internals-wiki-findings`).

## Decisions

1. **Proximity filters:** keep today's expression form, `lpf = lpf·a + x·k` and `hpf = hpf·b + (x − lpf)·m`, with `k = rate::smoother(0.2, ratio)`, `a = 1 − k`, `m = rate::smoother(0.5, ratio)`, `b = 1 − m`, all cached in `set_sample_rate`. At 48 kHz they are exactly 0.2, 0.8, 0.5 and 0.5 (`1.0f32 − 0.2f32 == 0.8f32`), so the per-sample arithmetic is the same as today and the output is bit-identical; a test compares against the literal old expressions.
   - *Alternative:* the textbook `lpf += (x − lpf)·k`. Same filter, but it rounds differently in `f32`, so 48 kHz would no longer be bit-identical. Rejected.
2. **Spring dispersion:** compute `k = dispersion_coeff` as today from stiffness, then `k_rate = rate::smoother(k, ratio)` once per parameter change (in `set_parameters`/`set_sample_rate`, not per sample), and run `state = state·(1 − k_rate) + x·k_rate`. At 48 kHz `k_rate == k` (bit-identical). `k = 1.0` stays 1.0 at every rate.
3. **Ridge phase:** replace `position` with `phase ∈ [0, 1)`. Per sample: `phase += v_rel · step · inv_spacing`, then wrap with `phase -= phase.floor()` (handles negative `v_rel` too); `bump = sin(2π · phase)`. `inv_spacing = 1 / ridge_spacing` is computed in `set_parameters`, which also removes a per-sample division.
   - *Alternative:* wrap `position` by `ridge_spacing` (`rem_euclid`). Same precision; keeps a division per sample. Rejected for cost, not correctness.
   - *Alternative:* `f64` position. Precise for years but slower in a hot loop and still unbounded. Rejected.
4. **New capability `friction-exciters`** for the ridge-rate requirement; the existing `exciter-controls` is about the global Pressure, Speed and Roughness controls, not one model's behaviour.

## Risks / Trade-offs

- [R5 changes rounding from the first sample, so renders of Corrugated Drag presets change by noise] → compare `curated_measurements_table` before/after; expect level changes well under 0.1 dB. Golden fixtures that include Corrugated Drag (if any) are regenerated only after checking the difference is noise, with the reason noted.
- [`rate::smoother` uses `powf` at non-48 kHz rates] → computed only on rate or parameter changes, never per sample.

## Migration Plan

None; not BREAKING.

## Measurements

Measured 2026-12-02 (gnu, x86_64); "before" is a clean worktree of `dev` at `8ef6a8c`.

**R4, spread** (`proximity_tone_does_not_depend_on_the_sample_rate`: noise level per third-octave band, 100 Hz–16 kHz, as the mean power gain of 8 tones spread evenly in Hz across each band, each measured as the output/input DFT ratio over a whole number of periods; Width 0.5, Proximity 0 / 0.5 / 1). Before: at 96 kHz up to +3.49 dB at 10 kHz (the test fails from the 1.6 kHz band up); at 44.1 kHz under 0.5 dB already. After, as predicted analytically beforehand:

| Band | 96 kHz after | 44.1 kHz after |
|---|---|---|
| ≤ 10 kHz | ≤ 0.23 dB | ≤ 0.08 dB |
| 12.5 kHz | 0.52 dB | 0.15 dB |
| 16 kHz | 0.99 dB | 0.27 dB |

**R4, Spring** (`spring_dispersion_does_not_depend_on_the_sample_rate`: the filtered echo's level per band, 48 vs 96 kHz). Before: +5.42 dB worst (Wire Stiffness 0), +2.44 dB (0.5). After: Wire Stiffness 0: −0.05 dB at 3.2 kHz … −0.49 at 10 kHz, −0.79 at 12.5 kHz, −1.28 at 16 kHz; 0.5: −0.45 / −0.72 / −1.16 dB; 1.0: 0 (the filter passes everything at every rate).

**R4, 48 kHz bit identity:** `spread_is_bit_identical_at_48k` (three Width/Proximity pairs, 20 000 samples of noise) and `spring_is_bit_identical_at_48k` (five stiffnesses, impulse train) compare bit for bit with copies of the old code, and pass before and after. The 16 exciter render hashes (`print_48k_exciter_render_hashes`, voice only) are unchanged except exciter 11.

**R5, Corrugated Drag** (`ridge_rate_holds_*`, 10 minutes against a still resonator at 48 kHz, velocity 100):

| Case | Before: first / last second | After |
|---|---|---|
| Default patch (speed 0.82, spacing 0.143) | 2343 / 0 bumps | equal within 0.1 % |
| Drag Speed 2.5, Ridge Spacing 0.01 | 6187 / 0 bumps (aliased count) | equal within 0.1 % |

Worse than the proposal's "drift": once the position passed about 2^17 its `f32` step (0.0156) exceeded twice the per-sample advance (≈ 0.007), every increment rounded to zero and the position stopped, so the bumps stopped.

**R5, presets:** exciter 11's render hash changes; in `curated_measurements_table` only `drones/Chain Drag Drone` moves: RMS 0.1207 → 0.1229 (+0.16 dB), 2 s sustain −2.7 → −3.3 dB, drone drift −0.4 → −0.7 dB, 1.5 s decay −8.1 → −7.5 dB, still passing. Larger than the "well under 0.1 dB" the risks expected: the rounding difference grows through the chaotic friction loop. The bank tests pass. `seed_presets` on the same platform, with and without the change, differs only in the 9 Corrugated Drag presets' levels (gnu values): `pipe` 1.363 → 1.247 (−0.77 dB), `coil_spring` −0.28 dB, `taut_cable` −0.19, `sheet_metal` −0.17, `chain_drag_drone` −0.15, `chain` +0.04, `i_beam` +0.03, `plate` +0.10, `tank` 0. Committed: those 9 levels and the 8 files whose `output` changed, nothing else (the seeder's other differences on this platform are the known third-decimal platform noise).

**As built:**
- *Spec bounds relaxed in the top bands (maintainer, 2026-12-02).* `rate::smoother` keeps each pole, but the 48 kHz one-poles are warped near Nyquist, so no pole-keeping conversion copies them exactly there. The spread's scenario now asks for 0.5 dB up to 10 kHz and 1 dB in the 12.5 and 16 kHz bands (designed conversion: 0.52 / 0.99 dB at 96 kHz); the Spring's for 1 dB up to 12.5 kHz and 1.5 dB at 16 kHz (−1.28 dB). A per-rate fitted coefficient would reach about 0.2 dB, but departs from the project's rule; not done.
- *The Spring's scenario measured the wrong echo.* The first arrival leaves the delay line before the dispersion filter, so it is identical at every rate and the test would pass without the fix. The test measures the second arrival (one pass through the filter); the scenario's wording says so.
- *Dispersion coefficient computed in `update_delay`,* which both `set_parameters` and `set_sample_rate` already call, rather than a new method.
- *Ordering:* the proposal said to apply this after `smooth-space-and-width`; CLAUDE.md's execution order (maintainer) puts it before (#5 before #6). The two only share `hrtf_spread.rs` (proximity coefficients here, Width and the processed path there), so the order matters for merging, not behaviour. Applied as #5.
- No Wiki text change: no page described the rate dependence or the long-note failure.
- *Wiki clips: 17 re-encoded.* The re-levelled presets change the clip plan's fingerprint (it includes each clip's preset), so `guide_clip_manifest_is_complete_and_audible` failed. Rendering all 511 clips with and without the change (gnu; the committed manifest matches the "before" render exactly) differs in the 17 Corrugated Drag clips only: the model, its representative preset, `object-presets/chain`, the twelve `drag_*`/`ridge_*` parameter clips and the "gentle release" recipe's two. Only those were re-encoded and their manifest rows updated (RMS within 0.3 dB; the representative preset's set gain −2.6 → −0.7 dB), with the new fingerprint and `generator_commit` set to the base commit.
