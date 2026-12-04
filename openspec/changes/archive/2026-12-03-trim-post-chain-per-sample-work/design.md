# Design

## Context

See proposal.md for why. What the code does today (`dev`, 2026-11-26); the review's line numbers still hold:

- **O1.** `src/lib.rs:1052`, first line of `apply_post_chain_params`, which `process` calls once per block (`:1179`): `self.post_chain.set_sample_rate(sample_rate)`. `PostProcessingChain::set_sample_rate` (`post_chain.rs:104-118`) forwards to every stage: the filter recomputes its smoothing `exp()`s and calls `update_coefficients` (`tan`), the drive recomputes two `exp()`s, the body rebuilds its frequencies and decays, the reverb recomputes its delays, the clipper two `exp()`s. Every `set_*_params` call then runs too, also per block. `configure_output_limiters` (`lib.rs:1032-1040`) does the same for the limiters (`recompute_release`).
- **The hidden dependency.** `WdfLadderFilter::process` (`wdf_filter.rs:169-190`) refreshes its coefficient only when cutoff or resonance move, or while `component_tolerance > 0`. If Component Tolerance goes from above 0 to 0, nothing in `process` recomputes `g` without the drift; today the next block's `set_sample_rate` does it. Dropping O1's per-block call without handling this would freeze the last drifted cutoff forever.
- **O2.** `fem_body.rs:91-115`: per sample and per mode (8), `omega_norm = 2π·f0 / sample_rate` (a division), its square, `material_gain = 0.8 + 0.4·material`, `1/(i+1)` (a division). `post_chain.rs:212-218` runs the body and multiplies by `body_amount` even at 0.
- **O3.** `wdf_filter.rs:183-190`: `drifting` is true whenever tolerance is above 0, so `update_coefficients` (`tan`, `:162`) runs every sample on both channels. The drift is a one-pole on noise with `DRIFT_TAU_SECONDS = 0.3` (`:76`).
- **O4.** `interaction.rs:186-210`: `update_coefficients` caches on the effective position. With wander (`update_position`, `:96-104`) or the Position Envelope's offset, the position changes every sample, so every mode's `sin(nπp)` (`mode_coefficient_1d`, `:11-15`) is recomputed every sample, per voice. It runs from `ModalResonator::prepare_sample` (`core.rs:1390`).
- The `post_processing_chain` benchmark (`benches/performance.rs:196-219`) builds the chain inside the timed closure, so it times `PostProcessingChain::new()` (which allocates the 192 kHz-sized Space buffers) along with 4 096 samples. It can't show O1–O3 cleanly.

## Goals / Non-Goals

**Goals:**
- Remove the per-block and per-sample work above, with the output bit-identical for O1 and for O2 at BODY above 0, and within the spec bounds for O3 and O4.
- Measure the gain honestly (CLAUDE.md benchmark rules).

**Non-Goals:**
- Skipping `set_*_params` calls whose values didn't change. They are cheap once `set_sample_rate` is gone, and caching every parameter adds state for little gain. Task 1.4 measures what is left; revisit only if it shows.
- Changing any sound on purpose. The body's restart from rest is a side effect of not running it at BODY 0, kept because it's simpler and arguably more natural.

## Decisions

### O1: cache the rate in the plugin, and let the filter handle tolerance 0

- `Corrosion` keeps the rate the post chain and limiters were last configured for (`Option<u32>`, `None` after `initialize` and `reset`) and calls `set_sample_rate` only when it differs. Alternative: guard inside `PostProcessingChain::set_sample_rate`. Rejected: `new()` already holds 48 kHz, so a guard there would skip the first configuration in tests that rely on it; the caller's `Option` makes the first call explicit.
- `WdfLadderFilter::set_parameters` calls `update_coefficients` when the tolerance changes to 0 (and when it changes at all, which is cheap and keeps the code obvious). That replaces the dependency on the per-block call. A test pins it (spec "Tolerance back to 0 restores the cutoff"), written first and shown red against a build with only the O1 guard.
- Any coefficient a later change derives from the rate (for example R4 in `rate-invariant-spread-and-ridge-wrap`, which converts the spread's and spring's constants) lands in `set_sample_rate` and is covered by the same guard. That's why this change runs after it (see Ordering).

### O2: precompute in the same arithmetic order, and idle at BODY 0

- `update_mode_frequencies` and `update_decay` store per mode `a = 2 − ω² − decay` and `b = 1 − decay` (with `ω = 2π·f0 / sample_rate` computed exactly as today), plus `material_gain` and `inv_index = 1/(i+1)` as separate arrays. `process` computes `force + a·y − b·y1` and `y·material_gain·inv_index` in the same order as today, so the result is bit-identical. Precomputing `material_gain·inv_index` as one product would change rounding; it's left as two multiplies.
- In `PostProcessingChain::process`, when `body_amount == 0.0 && body_amount_target == 0.0`, skip `body.process` and add nothing. On the sample the smoothed amount first reaches 0 with a 0 target, reset the body (`fill` on 16 floats, no allocation). So raising BODY again starts from rest.
- Output at BODY 0 differs from today only where `x + 0.0` flips a negative zero to positive; the existing `post-chain-routing` scenario ("within 1e-6") and the new one ("sample for sample", compared as values, not bits) both hold.

### O3: refresh the drift every 16 samples (*As built: every 4*, see Measurements)

- While tolerance is above 0 and cutoff and resonance are settled, advance the drift noise every sample as today (so its statistics and the noise sequence are unchanged), but call `update_coefficients` only every 16th sample. When the cutoff or resonance move, refresh every sample as today.
- 16 samples is 0.33 ms at 48 kHz, 1/900 of the drift's time constant. The drifted cutoff can move by at most about `DRIFT_DEPTH × 16/τ` of its spread in that time, far under 0.1 %.
- Alternative: a polynomial `tan` for small changes. Rejected: it changes the coefficient on every sample, so no part of the path stays bit-identical, and the accuracy depends on the cutoff.

### O4: a sine recurrence in double precision

- For `p` the effective position, `θ = π·p`, compute `s₁ = sin θ`, `c = cos θ` once, then `s_{n+1} = 2c·s_n − s_{n−1}` for every mode, in `f64`, storing each as `f32`. One `sin` and one `cos` per sample instead of one `sin` per mode.
- In `f64` the recurrence's error grows roughly linearly with `n`; at the largest bank (`MAX_MODES`) it stays near 1e-13, so the stored `f32` matches `sin(nπp)` to within an ulp in nearly every case, well inside the 1e-5 bound.
- The cache on the effective position stays: a still position recomputes nothing, as today. With the position still the weights are computed the old way (`mode_coefficient_1d`) on the first sample after a change; only moving positions use the recurrence. That keeps still-position notes bit-identical.
- Alternative: refresh every 32 samples and interpolate per mode. Rejected: it needs a second per-mode array of increments and is less accurate than the recurrence for the same cost.
- The fundamental-lock minimum (`fundamental_minimum`) is applied after the recurrence, as today.

### Measuring

- Bit-identity (O1, O2 at BODY above 0): a render-hash comparison against a clean worktree (`git worktree add --detach /tmp/base HEAD`), over the legacy corpus preset `sheet_lightning` and the 16 exciters' default renders, at 48 kHz on gnu (hashes are not portable across libm).
- Speed: new benchmark twins built outside the timed loop (`iter_batched`): `post_processing_chain_steady` (BODY 2, tolerance 0.05, as today's settings), `post_processing_chain_body_zero`, and `voice_manager_sixteen_voices_wander` (Wander 0.5). The base and the change are built in separate target dirs and run alternately, five times each; the median of the per-run ratios (change ÷ base) is recorded, per CLAUDE.md. Code layout can move the plain benchmarks by 30 % with identical output, so a ratio is trusted only with the output hash matching.

### Ordering

Run after `smooth-space-and-width` (R1–R3 rewrite `post_chain.rs`'s Space path and add a smoother), `rate-invariant-spread-and-ridge-wrap` (R4 adds rate-derived coefficients that O1's guard must cover), `glide-delay-length-controls` (O5 changes how the Space delays follow `set_factory_params`/`set_spring_params`) and `tidy-review-nits` (O8 edits `apply_post_chain_params`). Run before `split-largest-source-files` and `merge-mono-stereo-render-paths`, which move the same code mechanically and should move the final version.

## Risks / Trade-offs

- [Another stage silently depends on the per-block `set_sample_rate`, like the filter does] → task 1.1 audits every stage's `process` for state only `set_sample_rate` refreshes; the render-hash comparison with automation (tolerance on and off, quality switches, Space mode switches) catches what the audit misses.
- [The body's restart from rest is audible when BODY is automated up from 0] → judged by ear in task 2.4 with a clip; if it's worse, keep running the body at BODY 0 but with the precomputed constants (still bit-identical).
- [Recurrence error on a pathological position (p near 0 or 1, where `sin θ` is tiny)] → the test sweeps p over 0..1 including both ends; the bound is absolute (1e-5), and at those ends every weight is near 0 anyway.
- [Benchmark noise hides a few-percent gain] → the specs only require "no slower"; the Measurements record the medians whatever they are.

## Migration Plan

None: no parameter or preset changes.

## Measurements

### Stage audit (task 1.1)

What each `set_sample_rate` the plugin used to call every block refreshes, and whether anything depends on it being called again at an unchanged rate:

| Stage | `set_sample_rate` refreshes | Depends on the per-block call? |
|---|---|---|
| `WdfLadderFilter` (×2) | smoothing and drift coefficients (pure functions of the rate); `update_coefficients` | **Yes:** the coefficient after Component Tolerance returns to 0 (known). Test: `tolerance_back_to_zero_restores_the_exact_cutoff` |
| `LorenzDrive` (×2) | smoothing coefficient | No: a pure function of the rate |
| `FemBodyResonator` | mode frequencies, decays, force gain | No: `set_body_params` recomputes the same every block from the same values |
| `HrtfSpread` | proximity steps | No: pure functions of the rate |
| `FactoryReverb`, `SpringReverb`, `FactoryEcho` | glide coefficient, delays, damping, movement smoother, **and `size_primed` / `tank_primed` / `delay_primed = false`** | **Yes, the other way round:** re-priming every block made each glide snap to its target on the block's first sample, so Delay Time, Factory Size and Tank Size automation jumped in the plugin (found here; see below). Tests: `delay_time_automation_glides_through_the_plugin`, `size_automation_glides_through_the_plugin` |
| Post chain itself | BODY smoothing coefficient; Space fade length (and `remaining.min(length)`) | No: pure; the `min` is a no-op at an unchanged rate |
| `OversampledClipper` | control and DC-blocker coefficients | No: pure |
| `LookaheadLimiter` (×2) | release coefficient | No: pure; `set_threshold` doesn't use it |

**Found: the delay-length glides didn't reach the plugin.** `glide-delay-length-controls` tested its glides on the Space processors directly. In the plugin, `apply_post_chain_params` called `set_sample_rate` every block, which re-primed them, so a Delay Time change between blocks still jumped at the next block: through `begin_block`, the largest step after Delay Time 0.25 → 0.75 was 14.1× the steady step (0.1267 vs 0.0090), and after Factory Size 0.2 → 0.8, 4.5× the larger steady state. With the rate cached they glide: both plugin-level tests pass under the 2.5× bound. Maintainer (2026-12-02): fix it here and note it in that change.

### O1: configure on change (task 1.4)

*As built:* two caches, `post_chain_rate` and `limiter_rate` (`Option<u32>`, `None` after `prepare`/`initialize` and `reset`), one per call site, because `configure_output_limiters` and `apply_post_chain_params` are called separately (tests call each alone). The All Sound Off fade clears the chain's state but not its coefficients, so it leaves the caches alone. `Corrosion::reconfigure_every_block` (test-only) restores the old per-block calls. `WdfLadderFilter::set_parameters` refreshes the coefficients when the tolerance changes (not on its first, snapping call, which already does).

Render hashes against the base commit (`a8ed890`), gnu, release, 48 kHz, through `PresetRenderer` in 512-sample blocks; automation swaps the parameters between renders:

| Scenario | Result |
|---|---|
| `sheet_lightning`, 16 notes, 2 s, Normal and Render quality | identical |
| The 16 exciters' default patch, a held note released at 1.5 s | all 16 identical |
| Space Mode automation (0, 1, 2, 3, 0, 3, 1, 2), Quality automation (1, 3, 0, 2, 1), BODY automation (2, 4, 1, 2.5) | identical |
| Component Tolerance automation (0.5, 0, 1, 0, 0.2) | **differs**, from the block where Tolerance reaches 0 |
| Delay Time automation (0.3, 0.7, 0.1, 0.5) | differs, as intended: the glide now reaches the plugin |

The tolerance difference: the old per-block `set_sample_rate` ran *before* `set_filter_params`, so in the block where Tolerance reached 0 it recomputed `g` with the old tolerance and the drifted cutoff stayed for that block; the next block's call cleared it. Now the cutoff is exact from that block. The first differing frame is 9 731, three samples into the block (9 728) where Tolerance first reaches 0. Difference over that block: −34.7 dB and −26.8 dB under the signal (the two transitions to 0), then −49 to −52 dB while the filter and reverb tails carry it. The maintainer accepted the difference (2026-12-02); the spec's "steady settings" scenario (Tolerance 0, no automation) stays bit-identical (`steady_settings_render_identically_without_per_block_reconfiguration`).

### O2: the body (tasks 2.1–2.4)

- `raising_body_starts_from_rest` failed on the old code (the contribution was 1.13e-2 away from a body at rest) and passes now (within 1e-6). `body_two_is_bit_identical_to_the_per_sample_body` (three material/volume pairs, through the chain) and `precomputed_coefficients_match_the_per_sample_arithmetic` (44.1 / 48 / 96 kHz, four pairs) compare against `FemBodyResonator::legacy_arithmetic`, the old per-sample code kept under a test-only switch. `body_zero_matches_no_body` compares against a chain with the body stage bypassed.
- *As built:* `PostProcessingChain::process` is split after the body (`process_after_body`, `#[inline(always)]`), so the resting path skips straight to the spread. The resting flag `body_resting` is set by `new`, `reset` and the first sample at BODY 0.
- **By ear (task 2.4):** a held, bowed Pipe C3 (default patch), BODY 0 → 2 at 1.5 s, → 0 at 4 s, → 2 at 5 s, rendered on the base commit and on this change. The first differing sample is 31 samples after the first raise. Difference: −35.7 dB under the signal in the first 50 ms after the first raise, −47.5 dB over 0.5 s; −36.1 / −47.7 dB after the second; identical through the drop to 0. No larger sample-to-sample step in either. Maintainer (2026-12-02): keep the rest at BODY 0. No Wiki line: nobody hears it.

### O3: filter drift at a control rate (tasks 3.1–3.2)

The design's premise didn't hold: the drift's slow part moves over 0.3 s, but the one-pole driven by normalized noise (`drift_norm` ≈ 295 at 48 kHz) carries a small per-sample jitter, and holding it for 16 samples moved one window past the bound. Ten seconds of noise at 0.25 RMS, 2 kHz, resonance 0.5, Tolerance 1, 50 ms windows against a per-sample refresh (the windows themselves swing 9.2 dB from the drift):

| Refresh every | Worst window | 99th percentile | Median | Windows over 0.1 dB |
|---|---|---|---|---|
| 2 samples | 0.024 dB | 0.017 dB | 0.0012 dB | 0 / 200 |
| **4 samples** | **0.046 dB** | **0.028 dB** | **0.0027 dB** | **0 / 200** |
| 8 samples | 0.141 dB | 0.028 dB | 0.0066 dB | 1 / 200 |
| 12 samples | 0.144 dB | 0.040 dB | 0.0094 dB | 1 / 200 |
| 16 samples (proposed) | 0.119 dB | 0.070 dB | 0.0098 dB | 1 / 200 |
| 32 samples | 0.110 dB | 0.098 dB | 0.0170 dB | 1 / 200 |

Maintainer (2026-12-02): every 4 samples, which meets the spec's bound as written; the spec and proposal now say 4. The noise still advances every sample, so its sequence (and the input jitter that shares it) is unchanged. `control_rate_drift_tracks_the_per_sample_drift` and `no_tolerance_is_unchanged_by_the_refresh_interval` passed as references before the change (the interval was ignored) and pass after it.

### O4: strike-position weights (tasks 4.1–4.2)

- Render-quality banks are small: Pipe holds 9 modes, the largest object (Chain, Coil Spring) 20, and `MAX_MODES` (with Damage's companion modes) is 96. So the spec's Pipe scenario only reaches `n = 9`; `moving_weights_are_accurate_at_the_largest_bank` adds a sweep of the position over 0..1 (20 001 steps, both ends) at 96 modes.
- Worst weight error against `sin(n·π·p)` in `f64`:

| Path | First 20 modes | All 96 modes | Pipe scenario (9 modes, lock applied) |
|---|---|---|---|
| Old: `mode_coefficient_1d` in `f32` | 4.58e-6 | **3.71e-5** (over the 1e-5 bound) | passes |
| `f64` recurrence | 2.98e-8 | 2.98e-8 | 9.69e-7 |

  The old path's error is the `f32` argument `n·π·p` (about `n` ulps of rounding), so it fails the bound at the largest bank; the recurrence is limited by the final `f32` rounding. `moving_weights_are_accurate_at_the_largest_bank` failed on the old code and passes now; the Pipe scenario passed before and after (reference).
- Wandering Pipe note (Render, Wander 0.5 at 5 Hz, 2 s), recurrence against the old path: difference −107.4 dB under the note (bound −80 dB). Still position: bit-identical (`still_position_weights_are_bit_identical`).
- *As built:* "moving" means the weights were recomputed for a new position on this sample and the previous one (`position_moving`). A single change (Strike Position automation, once per block) and the first sample of a move keep `mode_coefficient_1d`, so a still or block-stepped position is bit-identical. `BidirectionalInteractionBus::recurrence_enabled` (test-only) selects the old path.

### Benchmarks (tasks 1.2, 3.3, 4.3, 5.1)

Base commit `a8ed890` (with this change's benchmark file copied in) and this change, built in separate target dirs, run alternately five times (`--warm-up-time 1 --measurement-time 4`); the ratio is new ÷ base within each run, and the table gives the medians (times are medians of each side). The single-pass baseline recorded first (task 1.2): steady 3.30 ms, body zero 3.19 ms, wander 18.1 ms.

| Benchmark | Base | New | Median ratio | The five ratios | Output |
|---|---|---|---|---|---|
| `post_processing_chain_steady` (BODY 0.4, Tolerance 0.05) | 3.221 ms | 2.963 ms | **0.925** | 0.921, 0.925, 0.959, 0.952, 0.912 | differs by O3's rounding (Tolerance on) |
| `post_processing_chain_body_zero` | 3.364 ms | 3.037 ms | **0.893** | 0.893, 0.998, 0.865, 0.978, 0.875 | differs by O3's rounding |
| `post_processing_chain` (builds the chain inside the timed part) | 3.425 ms | 3.075 ms | **0.898** | 0.873, 0.937, 0.898, 0.904, 0.888 | differs by O3's rounding |
| `voice_manager_sixteen_voices_wander` | 15.293 ms | 14.694 ms | **0.946** | 0.856, 0.928, 0.968, 0.978, 0.946 | differs by O4's rounding (−107 dB) |
| `voice_manager_sixteen_voices` (still position) | 9.930 ms | 10.094 ms | 1.002 | 1.002, 0.960, 0.992, 1.030, 1.021 | identical (no wander) |
| `plugin_output_path_sixteen_voices` (`sheet_lightning`) | 45.256 ms | 42.847 ms | **0.982** | 1.061, 0.998, 0.982, 0.828, 0.935 | identical (hash) |
| `plugin_output_path_sixteen_voices_render` | 93.600 ms | 94.837 ms | 1.009 | 1.000, 0.984, 1.062, 1.091, 1.009 | identical (hash) |

The spec's bounds hold: post chain below 1.0 (0.893–0.925), plugin path at most 1.05 (0.982, 1.009). The plugin path is dominated by the 16 voices, so O1's per-block saving is small there; the Render twin is within this container's noise. The body-zero twin is not much cheaper than the steady one because the steady one's Tolerance makes the filter the larger cost; resting the body saves its 8 modes per sample.

### Final render hashes (task 5.1)

On the finished tree, against the base commit: identical for `sheet_lightning` (Normal and Render), the 16 exciters, and the Space Mode, Quality and BODY automation; different for Component Tolerance automation (O1's exact cutoff at 0, then O3's control-rate refresh) and Delay Time automation (the glide reaches the plugin), both intended. Bank tests (`presets::factory`, 24) pass with no preset moved.
