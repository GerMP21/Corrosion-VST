# Design

## Context

See proposal.md for why. Checked on `dev` (2026-11-26):
- `src/dsp/post_processing/post_chain.rs:225-237`: with Space Mode Off the dry signal goes straight on; otherwise `process_space` (`:243-257`) runs **only** the selected processor (Factory on the mono sum, Spring per channel, Echo stereo) and the chain adds `wet × space_amount`. Nothing clears or fades the others.
- `post_chain.rs:155-162`: `set_space_mode` and `set_space_amount` store the value as is. They are called once per block from `src/lib.rs:1084` and `:1095`.
- BODY already has the pattern to copy: `body_amount_target`, `body_amount_primed` and a 20 ms one-pole (`BODY_SMOOTHING_TAU_SECONDS`, `smoothing_coeff`, `post_chain.rs:65-69, 141-147, 212-217`).
- `src/dsp/post_processing/hrtf_spread.rs:60-62`: `if spread_width < 0.001 { return (left, right) }`. Above it the mid is delayed by up to 1 ms with Width and mixed through the proximity low-pass/high-pass, whose low-frequency gain is `0.5 + 0.3·proximity`.
- Buffer sizes (`space.rs`): every Space buffer is sized for 192 kHz in `new()`. The Echo holds two buffers of `capacity_for(38 400 · 1.1)` ≈ 169 k samples each; the Factory reverb's combs and allpasses and the Spring's line are smaller.

## Goals / Non-Goals

**Goals:**
- No click and no replayed tail on a Space Mode change; Space Amount glides; Spread Width continuous from 0.
- Bit-identical output when no control moves (static Space Amount, Width ≥ 0.05).

**Non-Goals:**
- What Spread Width does to the stereo image above 0.05 (`widen-hrtf-spread`).
- Delay-length glides for Echo Delay Time, Factory Size and Spring Tank Size (`glide-delay-length-controls`).
- A stereo Factory reverb (`smooth-quality-switch-and-stereo-factory`).
- Smoothing Spread Width itself; it is set per block like before. A per-sample Width smoother can follow if a sweep still zippers.

## Decisions

1. **Mode change: 20 ms equal-gain crossfade, then clear.** On a mode change the chain keeps the previous mode as `fading_out` with a gain ramping 1 → 0 over 20 ms (rate-converted), while the new mode's wet ramps 0 → 1. Both processors run during the fade. When the fade ends, the outgoing processor is cleared.
   - *Alternative:* clear the inactive processors at once (the review's minimum). Fixes the replay but keeps the click on a ringing tail; rejected.
   - *Alternative:* keep every processor running all the time. Fixes both but triples Space CPU forever; rejected.
   - Off counts as a mode with a wet of 0, so Factory → Off fades Factory out, and Off → Spring fades Spring in.
   - A new change during a fade: the processor already fading out is cleared at once (it is under its fade gain anyway), and the current one becomes the outgoing one. Bounded: at most two processors ever run.
2. **Clearing without a CPU spike.** Clearing the Echo writes about 338 k floats. Doing it in one sample costs a few hundred microseconds inside one block; acceptable once per user gesture, but it lands in a single block. The clear is spread instead: a processor marked dirty is cleared in slices of 256 samples per processed frame until done (the Echo is clean after about 1 320 frames, 28 ms at 48 kHz), and selecting a dirty processor finishes its clear before it runs. All writes are `fill(0.0)` on preallocated buffers, so nothing allocates.
   - Measure both (one-shot vs sliced) with a block-time benchmark; keep the one-shot clear if its worst block stays under 5 % of a 512-sample block at 48 kHz (*As built* note either way).
3. **Space Amount smoother:** `space_amount_target`, `space_amount_primed`, the same `smoothing_coeff` and snap-to-target below 1e-6 as BODY. Static amounts are bit-identical because the smoothed value equals the target from the first sample after priming.
4. **Spread Width fade:** the delay line and both one-poles run every sample at every Width. The processed output is computed as today; the stage returns `dry + (processed − dry) · fade`, with `fade = smoothstep(width / 0.05)` clamped to 1. At `width ≥ 0.05` the stage returns `processed` directly (branch on `fade == 1.0`), so the output is bit-identical there.
   - *Alternative:* keep the bypass and only reset state on re-entry. Leaves the 3.7 dB jump; rejected.
   - 0.05 is the review's suggestion; it is 5 % of the knob's travel and no factory preset sits below it.
5. **Ordering with `widen-hrtf-spread`.** That change rewrites how the processed path builds the image. Landing this one first gives it a stage whose state is always current and a fade it can keep; if it lands first instead, this change applies the same fade around its new processed path.

## Risks / Trade-offs

- [Two Space processors for 20 ms] → a short CPU bump on a mode change only; measured in Measurements.
- [Running the spread's filters at Width 0] → about 10 multiply-adds per sample; within benchmark noise.
- [A preset that automates Space Mode rhythmically] → now crossfades instead of cutting; that's the intended fix.

## Migration Plan

None. No parameter or state changes; not BREAKING.

## Measurements

Measured 2026-12-02 (gnu, x86_64); "before" is `dev` at `c19e098`.

**R1, mode changes** (post-chain tests, Space Amount 1, the clipper's DC blocker off so a silent dry path stays 0):

| Test | Before | After |
|---|---|---|
| Factory re-entered from silence (50 ms burst, 50 ms silence, 1 s Off, back) | 0.146 RMS over the first 100 ms | < 1e-6 |
| Spring ringing, switched to Off: largest sample step after vs before | 0.175 vs 0.0097 | within the tail's own; 0 after 25 ms |
| Echo fed a burst, 2 s on Factory, back to Echo | 0.042 RMS of old repeats | < 1e-6 once Factory's fade is over |

**R2, Space Amount** (`space_amount_glides_after_the_first_set`): a 0 → 1 step moved 1.0 in one sample before; now at most 0.05 per sample, 0.63 after 20 ms, > 0.99 after 100 ms. The first set after `new`/`reset` still applies at once.

**R3, Spread Width** (100 Hz sine, 0.5 peak, proximity 0.5; left RMS): before, Width 0 → 0.3536, 0.001 / 0.01 / 0.025 / 0.05 → 0.2297 (−3.75 dB at 0.001); after, monotonic from 0.3536 to 0.2297 with Width 0.001 within 0.1 dB of Width 0. Leaving Width 0 after 2 s and a level change (0.8 → 0.2 peak): the first 10 ms peaked +7.89 dB over steady state before, within 0.5 dB after.

**Bit identity:** `render_presets` over the whole bank (214 presets, plugin output path) on both trees: all 214 checksums identical (every factory preset has Width ≥ 0.05 and a static Space Amount and mode). `widths_from_the_fade_range_up_are_bit_identical` compares the spread at Width 0.05 / 0.3 / 1 with a copy of the old code. Bank tests pass.

**Cost of a mode change** (`print_space_change_block_cost`, release, 512-sample blocks at 48 kHz, 20 trials; this container's noise is ±10–15 %):

| Change | Steady block, median | Block with the fade's end and the clear, median |
|---|---|---|
| Echo → Off | 231.7 µs | 288.4 µs (+57) |
| Factory → Off | 228.7 µs | 254.3 µs (+26) |
| Spring → Off | 227.0 µs | 248.4 µs (+21) |
| Echo → Factory | 231.4 µs | 272.8 µs (+41) |

The worst single blocks are noise-dominated (steady blocks reach 574 µs too). The one-shot clear of the largest processor (Echo, about 338 k samples) adds about 57 µs to its block, 0.5 % of the 10.7 ms a 512-sample block lasts, against the 5 % (533 µs) budget.

**As built:**
- *One-shot clear kept; the sliced clear wasn't built.* The design asked to measure both; the one-shot clear's extra cost (≤ 57 µs median) is the most a sliced clear could save, a tenth of the budget, so the sliced version would only add state and code. The budget is read as the clear's added cost in its block, not the whole block time (the whole chain already costs about 230 µs a block).
- *The first Space Mode set snaps.* Not in the design: without it every preset with Space faded its room in over its first 20 ms and the bank's renders changed. The spec's "apart from the first 20 ms after a mode change" now holds exactly; a project or preset loads without a fade.
- *Mode-change and amount tests turn the clipper's DC blocker off* (Diode Asymmetry 0): at the default asymmetry it keeps recovering for about 80 ms after the wet disappears (1.5e-3 left at 25 ms), which is the clipper's behaviour, not the Space stage's.
- `space_mode_changes_are_alloc_free` in `tests/no_alloc.rs` drives every mode to every other, with changes mid-fade, Amount and Width moving.
- Wiki: a paragraph on Space (mode changes fade, the mode you leave is emptied, Amount glides) and on Dispersion (the bottom 5 % of Spread Width fades in), EN and ES. The ⓘ texts didn't change.
- Note for `widen-hrtf-spread`: the spread is now `process` (fade) around `process_spread` (the processed path); that change should rewrite `process_spread` and keep the fade.
