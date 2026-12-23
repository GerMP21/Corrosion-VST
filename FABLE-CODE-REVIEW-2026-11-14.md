# Corrosion — Plugin Code Review (2026-11-14)

**Date:** 2026-11-14
**Scope:** the plugin only. That is the Rust crate under `src/`: entry point and host glue (`lib.rs`), parameters, the voice engine and manager, the resonators, interaction bus and envelopes, the exciters, the post chain, presets and import/export, kits, the GUI note queue and file dialog, and the randomizer. The web app, the site and the Wiki (`web/`) are **out of scope**, at the maintainer's request.
**Method:**
- A read of the audio path, line by line where it runs per sample. The GUI, offline and tool paths were read by target.
- Every correctness finding was checked against the callers, guards and tests that reach it.
- Each suspected bug was then run as a throwaway integration test (not committed). Their numbers are quoted below.
- Two suspicions were **ruled out** that way; they are listed under FYI so nobody re-opens them.

**Baseline:** `dev` at `c20393e`. Every finding is a defect that already exists in the base. None is a regression from the last changes (`add-preset-import-export`, `refine-wiki-naming-and-clips`, the `nih_log` patch).

**Previous review:** `docs/archive/FABLE-CODE-REVIEW-2026-07-07.md`. Its findings are closed except three it left open on purpose, tracked in `docs/BACKLOG.md`: M14 (decided 2026-12-04: held notes keep their mode count, by choice), M17 (decided 2026-12-05: the rattle is decorrelated per channel) and the HRTF spread's mono remix noted under C5 (decided 2026-12-05: Spread widens). This review does not repeat them.

**Severity labels** (as in `agent-skills:code-review-and-quality`):

| Label | Meaning |
|---|---|
| **Critical** | Broken functionality; fix first |
| **Required** | Should be fixed |
| **Optional** | Worth doing |
| **Nit** | Minor |
| **FYI** | Context only, no action |

Every finding that changes how the plugin sounds or behaves must update the Wiki in English and Spanish in the same change (CLAUDE.md).

---

## Summary

| ID | Severity | Area | Finding |
|---|---|---|---|
| C1 | Critical | Voice / ADSR | Specialty exciters (Pneumatic Jet, Electromagnetic Hum, Particle Rain) never stop if released before the decay ends with Sustain 0 |
| R1 | Required | Post chain / Space | Switching Space mode away and back replays a stale Factory tail, and the switch itself cuts the wet signal instantly |
| R2 | Required | Post chain / Space | Space Amount is not smoothed: it steps once per host block |
| R3 | Required | HRTF spread | Width is discontinuous at 0: a 100 Hz mono tone drops 3.7 dB between Width 0 and 0.001 |
| R4 | Required | Sample-rate rule | The HRTF proximity filters and the spring's dispersion filter use raw per-sample constants, so they change with the host rate |
| R5 | Required | Corrugated Drag | Ridge position accumulates in `f32` without wrapping, so long held notes lose ridge-rate precision |
| ~~R6~~ | Required (decide) | Envelopes / Drone | Drone mode's forced Decay→Sustain loop restarts Decay at peak, a periodic step in the force envelope. **Fixed** 2026-12-05: loop restarts glide to the peak over 2 ms |
| R7 | Required | Kits / input | A pad's `level_db` from a file is unclamped (+800 dB gives an infinite gain) |
| ~~R8~~ | Required (decide) | Lorenz drive | The tube saturator is non-monotonic (louder in gives quieter out above 1.5). **Fixed** 2026-12-04: kept as a documented foldback |
| O1–O10 | Optional | Performance and architecture | Per-block recomputation, per-sample divisions and `tan`/`sin`, delay-time zipper, giant files, mono/stereo duplication, enum mapping |
| N1–N10 | Nit | Tidiness | Dead match, misleading state, test-only public API, stale comments, empty URL/EMAIL, `expect` on data |
| F1–F7 | FYI | Context | Seqlock caveat, input-independent chaos, filter not transparent, limiter window, ruled-out suspicions |

**Verdict:** the engine is in good health. It has real-time safety tests, bit-identity discipline, migrations and wide test coverage. C1 is the one real bug: a stuck note that a user can reach with plain parameter values. R1–R3 and R5 are audible quality issues. R6 and R8 need a decision by ear before code changes. The Optional items are cleanups with measurable but small gains.

---

## Critical

### ~~C1. Specialty ADSR stalls when Sustain is 0 and the note is released before the decay ends~~ — FIXED
> **Status: FIXED** (2026-11-30) — OpenSpec change [`fix-specialty-adsr-release`](openspec/changes/fix-specialty-adsr-release/proposal.md). `release_force_envelope` stores the level at note-off in `adsr_release_from`, and Release falls from it to 0 over Env Release, whatever the stage and the Sustain level, as the MSEG does. Before the fix the table's three stuck notes measured 0.147, 0.176 and 0.143 RMS at 19–20 s (the levels have moved since this review); after it, 0 with no voice sounding. Notes released in Sustain are bit-identical. Regression tests: `voice::specialty_envelope_tests::*` (`sustain_zero_released_in_decay_reaches_silence_in_release`, `sustain_zero_notes_end_after_release`, `release_from_above_a_low_sustain_lasts_the_release_time`, `a_note_released_in_sustain_is_bit_identical`).

`src/voice/mod.rs:931-951` (the `ExciterFamily::Specialty` arm of `process_force_envelope`)

```rust
AdsrPhase::Release => {
    let release_rate = self.adsr_sustain / self.adsr_release.max(dt);
    self.adsr_level = (self.adsr_level - release_rate * dt).max(0.0);
```

The release slope comes from the **sustain level**, not from the level at note-off.
- With **Env Sustain = 0** (its range is 0–1), `release_rate` is 0. A note released during Attack or Decay then holds its level forever.
- The voice keeps driving the exciter and never deactivates. It occupies a voice slot until it is stolen or a panic arrives.
- With Sustain > 0, releasing from above the sustain level takes longer than the set Release, by a factor of level ÷ sustain. Releasing from 1.0 with Sustain 0.1 takes 10 times Env Release.

**Measured** (throwaway test): Pipe, note 60, attack 0.05 s, decay 0.3 s, release 0.5 s. The figures are the voice-manager output RMS between 19 and 20 s after note-off.

| Exciter | Sustain | Hold | RMS at 19–20 s | Voices still sounding |
|---|---|---|---|---|
| 13 Pneumatic Jet | 0 | 0.1 s (in Decay) | **0.0730** | **1** |
| 14 Electromagnetic Hum | 0 | 0.1 s | **0.0883** | **1** |
| 16 Particle Rain | 0 | 0.1 s | **0.0712** | **1** |
| 13 / 14 / 16 | 0 | 1 s (decay done) | 0 | 0 |
| 13 / 14 / 16 | 0.7 | 0.1 s | 0 | 0 |
| 13 / 14 / 16 | 0.05 | 0.02 s | 0 | 0 |

**Fix:**
- Do what the MSEG already does (`release_level`, `src/dsp/envelopes/mod.rs:237`): store the level at note-off and ramp from it, `release_rate = release_from / release`.
- That also makes Env Release mean "time to silence" from wherever the note was.

**Impact on presets:**
- Every Specialty preset whose notes are released above their sustain level will release faster than now.
- So run the bank tests and look at `curated_measurements_table`.
- Add a regression test from the table above: Sustain 0, released in Decay, the voice ends within Release plus a margin.
- Update the Wiki's ADSR section and Troubleshooting ("a note keeps sounding after I let go"), in English and Spanish.

---

## Required

### ~~R1. Switching Space mode replays a stale tail and cuts the wet signal~~ — FIXED
> **Status: FIXED** (2026-12-02) — OpenSpec change [`smooth-space-and-width`](openspec/changes/archive/2026-12-03-smooth-space-and-width/proposal.md). A mode change crossfades the outgoing and incoming wets linearly over 20 ms, then clears the outgoing processor (one-shot `fill(0.0)`; about 57 µs for the Echo, 0.5 % of a 512-sample block); the first set after `new`/`reset` snaps. Factory re-entered from silence: 0.146 RMS → silent; the Spring switched away: largest step 0.175 → within the tail's own (0.0097); Echo no longer replays. The bank's 214 renders are bit-identical. Tests: `factory_re_entered_after_silence_starts_silent`, `switching_away_from_a_ringing_spring_fades_out`, `echo_does_not_replay_old_repeats`, `space_mode_changes_are_alloc_free`.

`src/dsp/post_processing/post_chain.rs:224-237`, `243-257`

Only the selected Space processor runs (`process_space`). The others keep their buffers frozen.
- **Switching back** to a mode resumes whatever tail it held when you left it, even minutes later.
- **Switching away** cuts the wet signal in one sample, a click on a ringing tail.

**Measured:**
- Factory, Space Amount 1, a 50 ms burst, then 50 ms of silence.
- Switch to Off for 1 s, then back to Factory with silent input.
- The first 100 ms read an RMS of **0.053** (about −25 dBFS) that should be 0.
- Echo and Spring keep their buffers the same way. Echo replays its stale repeats once the read head reaches them.

**Fix:**
- On a mode change, clear the processors that just became inactive (`fill(0.0)` is allocation-free).
- Better: crossfade the old and new wet signals over 10–20 ms, then clear the old one.
- Add a test: "a mode re-entered after silence starts silent".

### ~~R2. Space Amount steps once per block~~ — FIXED
> **Status: FIXED** (2026-12-02) — OpenSpec change [`smooth-space-and-width`](openspec/changes/archive/2026-12-03-smooth-space-and-width/proposal.md). Space Amount goes through BODY's 20 ms one-pole and snaps on its first set; a step from 0 to 1 now moves at most 0.05 per sample (was 1.0) and reaches 0.63 at 20 ms. Static amounts are bit-identical. Tests: `space_amount_glides_after_the_first_set`, `the_first_space_amount_snaps`.

`src/lib.rs:1094-1095` → `src/dsp/post_processing/post_chain.rs:160`, applied at `post_chain.rs:228-233`

Parameters reach the post chain once per host block.
- BODY, master Drive, Output, the filter, Drive Amount, Diode Softness/Asymmetry and Machinery Movement each have a per-sample smoother.
- **Space Amount has none.** Automating it zippers in steps of one block (about 10 ms at 512 samples).

**Fix:** a 20 ms one-pole smoother in `PostProcessingChain`, primed on the first set, like `body_amount`. The output is identical when the amount is static.

### ~~R3. Width is discontinuous at 0~~ — FIXED
> **Status: FIXED** (2026-12-02) — OpenSpec change [`smooth-space-and-width`](openspec/changes/archive/2026-12-03-smooth-space-and-width/proposal.md). The spread's delay and filters run at every Width, and the stage fades from the dry input to the processed spread over Width 0–0.05 (smoothstep); bit-identical from 0.05 up. Width 0.001 vs 0: −3.75 dB → within 0.1 dB; coming back from 0 after a level change: +7.9 dB burst → within 0.5 dB. Tests: `width_is_continuous_from_zero`, `leaving_width_zero_starts_from_current_state`, `widths_from_the_fade_range_up_are_bit_identical`.

`src/dsp/post_processing/hrtf_spread.rs:59-61`

At `spread_width < 0.001` the stage is bypassed. Above it, the mid goes through the proximity low-pass/high-pass mix, whose low-frequency gain is `0.5 + 0.3·proximity` (0.65 at the default proximity).

**Measured:** a 100 Hz mono sine at 0.5 peak, proximity 0.5.

| Width | Output RMS |
|---|---|
| 0 | 0.3536 |
| 0.001 | 0.2297 (−3.7 dB) |
| 0.01 | 0.2297 |

So sweeping Width up from 0 drops the level and changes the tone at once. Re-entering from bypass also starts from stale filter and delay state.

**Fix:** crossfade the bypassed and processed paths over a short Width range (for example 0–0.05), or always run the filters so their state stays current. It changes the sound near 0, so update the Wiki's Width text.

### ~~R4. Per-sample constants that ignore the sample rate~~ — FIXED
> **Status: FIXED** (2026-12-02) — OpenSpec change [`rate-invariant-spread-and-ridge-wrap`](openspec/changes/archive/2026-12-03-rate-invariant-spread-and-ridge-wrap/proposal.md). The spread's proximity steps (0.2, 0.5) and the Spring's dispersion step are converted with `rate::smoother`, so their corners stay in hertz; at 48 kHz the coefficients are exactly the old ones and the output is bit-identical (`spread_is_bit_identical_at_48k`, `spring_is_bit_identical_at_48k`, against copies of the old code). At 96 kHz, per third-octave band against 48 kHz: the spread within 0.23 dB up to 10 kHz (0.52 / 0.99 dB at 12.5 / 16 kHz; was up to 3.7 dB), the Spring's filtered echo within 0.8 dB up to 12.5 kHz (1.28 dB at 16 kHz; was up to 5.4 dB); the top bands differ because the 48 kHz one-poles are warped near Nyquist (bounds set by the maintainer). Tests: `proximity_tone_does_not_depend_on_the_sample_rate`, `spring_dispersion_does_not_depend_on_the_sample_rate`.

The rule in CLAUDE.md is that per-sample constants are tuned at 48 kHz, converted with `dsp::utils::rate`, and exactly their 48 kHz value at 48 kHz. Two stages break it:
- `src/dsp/post_processing/hrtf_spread.rs:88-93`: the proximity one-poles use `0.8 / 0.2` and `0.5 / 0.5`. At 96 kHz their corners move up an octave, so Listener Proximity sounds different at 44.1, 48 and 96 kHz.
- `src/dsp/post_processing/space.rs:253-255`: the spring's dispersion one-pole, `dispersion_coeff` (0.5–0.9 per sample), is not rate-converted either.

**Fix:** derive the coefficients with `rate::smoother` (or from a cutoff in hertz, as the echo's damping does). Prove they are bit-identical at 48 kHz with a test. Add each stage to the rate-invariance tests that H10 added.

### ~~R5. Corrugated Drag's ridge position grows without bound in `f32`~~ — FIXED
> **Status: FIXED** (2026-12-02) — OpenSpec change [`rate-invariant-spread-and-ridge-wrap`](openspec/changes/archive/2026-12-03-rate-invariant-spread-and-ridge-wrap/proposal.md). The position is now a ridge phase wrapped into `[0, 1)`, advanced by `v_rel · step / spacing` with `1 / spacing` cached. Worse than drift before: after a few minutes the step fell under half an `f32` step and the position stopped (10-minute drone at the default patch: 2343 bumps in the first second, 0 in the last); now the counts match. The 9 Corrugated Drag presets moved by rounding growing through the friction loop (seeded levels −0.77…+0.10 dB; committed). Tests: `ridge_rate_holds_over_a_ten_minute_drone`, `ridge_rate_holds_at_the_fastest_drag_on_the_finest_ridges`.

`src/dsp/exciters/corrugated_drag.rs:68-71`

`self.position += v_rel · step` is never wrapped, and the bump is `sin(2π·position / ridge_spacing)`. The arithmetic, at the default drag speed (0.5, scaled by velocity) and 48 kHz:
- `position` grows about 240 per second.
- After 60 s it is about 14 400, where the `f32` spacing is 0.00098 against a per-sample step of about 0.005. That is a rounding error of up to 10–20 % of each step.
- After 2 minutes, around 28 800, the spacing (0.002) is 40 % of the step.

So the ridge rate, which sets the pitch of the corrugation, drifts and quantizes on long Drone notes. The bow exciter wraps its position (`bow.rs:122`); this one doesn't.

**Fix:** wrap `position` by `ridge_spacing` (the bump is periodic in it), or keep the phase in `[0, 1)`. It changes rounding from the first sample, so check the render hashes and the bank tests. Expect presets to move by noise only.

### ~~R6. Drone mode's forced loop steps the force envelope (decide by ear)~~ — FIXED (decided: a 2 ms restart glide)
> **Status: FIXED** (2026-12-05) — OpenSpec change [`decide-drone-loop-step`](openspec/changes/decide-drone-loop-step/proposal.md). Decided by ear: the maintainer heard A/B clips of today's jump, restart glides of 2, 5 and 10 ms (option A) and Drone without its forced loop (option C), and chose **A at 2 ms**. Every MSEG loop restart (Drone's forced Decay → Sustain loop, user Forward loops, and PingPong, which loops 3 → 4 too) now glides linearly from the current level to the restarted stage's start level over `LOOP_RESTART_GLIDE` = 2 ms (96 samples at 48 kHz, the same time at every rate), then runs the stage as before; a restart with no level change is unchanged, and a note-off during a glide releases from the glide's level. Largest step on the Drone presets 0.223 → 0.0023; the pulse keeps its rate and depth (period 0.305 → 0.307 s at the defaults). 5 and 10 ms made the friction drones lose level as the bow or drag settled (Chain Drag Drone −6.7 / −9.7 dB); C left a held bow nearly still (Bowed Beam Drone −16.5 → −29.5 dBFS). 28 presets re-levelled; Beam Bow Chorale's bow speed 0.6 → 0.7 so its chord stays harmonic; 22 Wiki clips re-encoded; `loop_output_matches_golden` re-captured. Not BREAKING. `docs/ARCHITECTURE.md` and the Internals page Envelopes and Modulation describe the glide. Tests: `envelopes::tests::loop_restart_glides_to_the_peak` (96-sample rise, no step over 0.5 / 96), `the_restart_glide_lasts_the_same_time_at_every_rate` (44.1–192 kHz), `release_during_a_glide_starts_from_the_glide_level`, `a_restart_without_a_level_change_is_unchanged`, and `drone_loop_restart_has_no_step` in `src/lib.rs` (a held Drone Bow note on a Plate rises 0.5 → 0.75 over 2–20 ms).

`src/lib.rs:716-720` forces `Forward` looping from Decay (3) to Sustain (4) for friction exciters in Drone mode. `src/dsp/envelopes/mod.rs:309` starts Decay at `l_peak`.
- When Decay finishes, the loop jumps back to Decay, so the level **steps from the sustain level to the peak**.
- That repeats every MSEG Decay. At the defaults that is 0.5 → 0.75 every 0.3 s.
- Without the loop, Sustain already holds for as long as the gate does. So the loop doesn't make friction voices "ring indefinitely", as its comment says. It turns the envelope into a hard-edged sawtooth tremolo.

**Decision:** if the pulsing is wanted, start the looped Decay from the current level (a smooth sawtooth) or ramp the step over a few milliseconds. If it isn't, drop the forced loop.

Either way it changes Drone-mode sound and presets, so it needs a listen first, the bank tests, and the Wiki's Drone mode and Troubleshooting pages.

### ~~R7. Kit pad level is unclamped from files~~ — FIXED
> **Status: FIXED** (2026-11-30) — OpenSpec change [`harden-preset-file-input`](openspec/changes/archive/2026-12-03-harden-preset-file-input/proposal.md). `level_db` is clamped to −60…+72 dB (`PAD_LEVEL_DB_RANGE`) on deserialize, in `KitPad::from_params` and in `build`. `"level_db": 800` now loads at +72 dB (gain 3981, was `inf`) and saves back as 72. The 120 factory pads keep the gains their files store. Tests: `kit::tests::an_absurd_pad_level_loads_at_the_bound`, `factory_kit_pad_gains_are_unchanged`.

`src/kit/mod.rs:197`: `gain: 10f32.powf(self.level_db / 20.0)`

`tune` is clamped to ±48, but `level_db` comes straight from a preset file or a saved project. The editor has no control for it, so only a file sets it.
- A pad with `"level_db": 800` builds with `gain = inf` (measured).
- In the throwaway test the downstream clamps kept the output finite, but nothing guarantees it.
- A hand-edited or corrupted file should not be able to ask for infinite gain.

**Fix:** clamp `level_db` on load, for example to −60…+72 dB (the factory pads use −40…+56.7 dB). Cover it in `kit/tests.rs`.

### ~~R8. The Lorenz drive's saturator is non-monotonic (decide by ear)~~ — FIXED (decided: kept as a foldback)
> **Status: FIXED** (2026-12-04) — OpenSpec change [`decide-lorenz-foldback`](openspec/changes/archive/2026-12-23-decide-lorenz-foldback/proposal.md). Decided by ear: the maintainer heard A/B clips of today's curve against a monotonic `0.5 + 0.5·tanh(2·(|x| − 0.5))` shoulder and **kept the fold** as intended. `tube_saturate`'s doc comment, `docs/ARCHITECTURE.md`, the Internals page Filter and Drive and the Wiki's Overdrive page (EN + ES) now say so, and say it aliases. The code is unchanged. Measured on the way: no factory preset drives the curve past 1.5 with a single note (bank peak 1.12); at velocity 127, 206 of 214 render bit-identically with either curve. Chords at Drive 5 reach it (curve input 2.6–2.7). Test: `lorenz_drive::tests::tube_curve_folds_back_as_documented` (1.0 at 1.5, 0.845 ± 0.001 at 3, 0.712 ± 0.001 at 5, linear below 0.5, odd).

`src/dsp/post_processing/lorenz_drive.rs:193-201`

```rust
sign * (0.5 + (abs_x - 0.5) / (1.0 + (abs_x - 0.5).powi(2)))
```

`u/(1+u²)` peaks at `u = 1`.
- The output reaches 1.0 at `|x| = 1.5`, then **falls**: 0.85 at 3 and 0.71 at the clamp of 5.
- The input reaches that region easily. `driven = input·(1 + 0.5·amount)` is ×3.5 at Drive Amount 5, and the chaos can nearly double it again.
- So hot peaks fold down: louder in, quieter out. That foldback adds upper harmonics, and the drive runs without oversampling, so they alias.

**Decision:** keep it as an intended foldback and document it (ARCHITECTURE and the Wiki's Drive page), or make the curve monotonic above the knee.

A monotonic curve changes the sound of every preset with a high Drive Amount, so it needs the bank tests and a reseed.

---

## Optional

### ~~O1. The post chain is reconfigured from scratch every block~~ — FIXED
> **Status: FIXED** (2026-12-02) — OpenSpec change [`trim-post-chain-per-sample-work`](openspec/changes/archive/2026-12-03-trim-post-chain-per-sample-work/proposal.md). `set_sample_rate` on the chain and the output limiters runs only when the host rate changes (`post_chain_rate`, `limiter_rate`, cleared in `initialize` and `reset`); the filter refreshes its coefficients when Component Tolerance changes. Steady settings render bit-identically (`steady_settings_render_identically_without_per_block_reconfiguration`), a rate change still takes effect (`a_rate_change_reconfigures_the_post_chain`). It also fixed O5 in the plugin: the per-block call re-primed the delay glides (`delay_time_automation_glides_through_the_plugin`, `size_automation_glides_through_the_plugin`). Automated Tolerance back to 0 now applies the exact cutoff one block sooner (accepted by the maintainer). Plugin path 0.982× / 1.009× Render (median of 5).

`src/lib.rs:1052` calls `post_chain.set_sample_rate` on every block. Each call:
- recomputes the `exp()` smoothing coefficients of every stage;
- recomputes the FEM body's mode tables;
- rescales the reverb's comb and allpass delays;
- calls the filter's `update_coefficients` (`tan`).

Then every `set_*_params` call runs, even with nothing changed. The cost is small, but it is pure waste.

**Fix:** call `set_sample_rate` only when the rate changes (in `prepare`, or guarded by a cached value).

### ~~O2. FEM body: per-sample divisions and work at BODY 0~~ — FIXED
> **Status: FIXED** (2026-12-02) — OpenSpec change [`trim-post-chain-per-sample-work`](openspec/changes/archive/2026-12-03-trim-post-chain-per-sample-work/proposal.md). Per-mode constants precomputed, bit-identical to the per-sample arithmetic (`precomputed_coefficients_match_the_per_sample_arithmetic`, `body_two_is_bit_identical_to_the_per_sample_body`); the body rests at BODY 0 and starts from rest when raised (`raising_body_starts_from_rest`, `body_zero_matches_no_body`; −36 dB difference in the first 50 ms, kept by ear). `post_processing_chain_body_zero` 0.893×.

`src/dsp/post_processing/fem_body.rs:94-115` computes these every sample, for each of its 8 modes:
- `omega_norm = 2π·f0 / sample_rate` and its square (a division);
- `material_gain`;
- `1 / (i + 1)`.

The body also runs while BODY is 0 (`post_chain.rs:218`).

**Fix:**
- Precompute the per-mode coefficients in `update_mode_frequencies` / `update_decay`.
- Skip the body while the smoothed amount and its target are both 0, clearing its state when it goes idle so it restarts clean.
- Prove the output is bit-identical when BODY > 0.

### ~~O3. The filter calls `tan()` every sample while Component Tolerance is above 0~~ — FIXED
> **Status: FIXED** (2026-12-02) — OpenSpec change [`trim-post-chain-per-sample-work`](openspec/changes/archive/2026-12-03-trim-post-chain-per-sample-work/proposal.md). The drifted coefficients refresh every 4 samples while the cutoff and resonance hold still; every 50 ms window stays within 0.046 dB of a per-sample refresh (`control_rate_drift_tracks_the_per_sample_drift`). 16 samples, as suggested here, moved one window in 200 by 0.119 dB, over the spec's 0.1 dB, so the maintainer chose 4. `post_processing_chain_steady` 0.925×.

`src/dsp/post_processing/wdf_filter.rs` (`process` → `update_coefficients`): with Component Tolerance on, `drifting` is true, so `tan()` runs every sample on both channels. The drift has a 0.3 s time constant.

**Fix:** update the drifted `g` every 16–32 samples, or use a polynomial approximation of `tan` for small changes.

### ~~O4. Strike-position wander recomputes every mode's `sin` per sample~~ — FIXED
> **Status: FIXED** (2026-12-02) — OpenSpec change [`trim-post-chain-per-sample-work`](openspec/changes/archive/2026-12-03-trim-post-chain-per-sample-work/proposal.md). While the position moves, an `f64` Chebyshev recurrence gives the weights (one `sin` and one `cos` per sample), within 3e-8 of exact at 96 modes, where the old `f32` formula drifts to 3.7e-5 (`moving_weights_are_accurate_at_the_largest_bank`, `wandering_weights_stay_accurate`); a still position is bit-identical (`still_position_weights_are_bit_identical`), and a wandering note moves −107 dB (`wandering_output_barely_moves`). `voice_manager_sixteen_voices_wander` 0.946×.

`src/dsp/interaction.rs:95-102` and the coefficient refresh that follows. When wander is above 0, every mode's position coefficient (`sin(nπp)`) is recomputed every sample.

**Fix:** update it at a control rate (every 32 samples, interpolated), or use a recurrence for `sin(nθ)`.

### ~~O5. Delay-length controls jump their read heads~~ — FIXED
> **Status: FIXED** (2026-12-02) — OpenSpec change [`glide-delay-length-controls`](openspec/changes/archive/2026-12-03-glide-delay-length-controls/proposal.md); in the plugin only since [`trim-post-chain-per-sample-work`](openspec/changes/archive/2026-12-03-trim-post-chain-per-sample-work/proposal.md), whose O1 fix stopped the per-block `set_sample_rate` from re-priming the glides (through `begin_block`, Delay Time still jumped 14.1× the steady step before it). Echo Delay Time (and the synced division), Factory Size and Spring Tank Size glide: a 50 ms one-pole capped at one sample per sample (tape-like; chosen over a 30 ms two-head crossfade by ear, maintainer), read between samples while moving and snapped to the exact whole-sample delay when settled, so static renders are bit-identical (44.1 / 48 / 96 kHz against a clean tree; stored libm-free hashes). Largest wet step after a jump, against the steady signal: Delay Time 11.6× → under 2.5×, 1/8 → 1/4 sync 47× → under 2.5×; Factory Size and Tank Size about 22× and 5× → 1.4–1.9× of the larger steady state. Tests: `echo_delay_time_jump_glides`, `synced_division_change_glides`, `factory_size_jump_glides`, `spring_tank_size_jump_glides`, `echo_read_speed_is_capped`, `echo_settles_to_the_exact_delay`, `the_first_delay_time_applies_at_once`, `static_settings_are_bit_identical`.

The echo already interpolates (Hermite) for modulation, so smoothing the delay is cheap.
- **Echo Delay Time** (`space.rs:402`): unsmoothed, so automating it or changing the tempo-synced division clicks.
- **Factory Size** (`space.rs:108-120`) and **Spring Tank Size** (`space.rs:231-236`): they change their delay lengths with `index %= delay`.

**Fix:** for Delay Time, smooth `base_delay` with the movement smoother's time constant (tape-like glide). For the two Size controls, at least ramp or crossfade.

### ~~O6. Very large source files~~ — FIXED
> **Status: FIXED** (2026-12-23) — OpenSpec change [`split-largest-source-files`](openspec/changes/archive/2026-12-23-split-largest-source-files/proposal.md). Every test module of the five files is in a file of its own; `editor.rs` is split by panel, `voice/mod.rs` into envelope, expression and render, `params.rs` into enums and constructors. `core.rs` keeps its hot loop in one file. Same test list in both lanes, render hashes identical, benchmark medians within noise.

| File | Lines |
|---|---|
| `src/gui/editor.rs` | 6 931 |
| `src/voice/mod.rs` | 4 555 |
| `src/lib.rs` | 4 492 (about 2 950 of them tests) |
| `src/params.rs` | 3 159 |
| `src/dsp/resonators/core.rs` | 2 678 |

`kit/` already uses a sibling `tests.rs`.

**Fix:**
- Move the test modules of `lib.rs`, `voice/mod.rs` and `core.rs` to sibling files.
- Split `editor.rs` by panel: browser, kit bar, keyboard, randomizer, import/export.
- Split `voice/mod.rs` into envelope, dispatch and expression.

Mechanical moves; do them in a change of their own, separate from behaviour changes.

### ~~O7. Mono and stereo render paths are duplicated~~ — FIXED
> **Status: FIXED** (2026-12-23) — OpenSpec change [`merge-mono-stereo-render-paths`](openspec/changes/archive/2026-12-23-merge-mono-stereo-render-paths/proposal.md). `Voice::render_frame` is generic over `Frame` (`f32` or a stereo pair) and `ModalResonator::run_modes` over `ModeSum`; the public entry points only pick the type. 224 render hashes (both paths, widths 0, 0.5 and 1, 48 and 96 kHz) equal the base commit's; benchmark medians 0.93–1.03×. Proof: `print_render_path_hashes`.

- `src/voice/mod.rs:1832` (`process_sample`) and `:1908` (`process_sample_stereo`) repeat the same pipeline.
- `src/dsp/resonators/core.rs` duplicates its mono and stereo mode loops.

A fix applied to one path and not the other is the classic drift risk. Some of these duplicates exist only for tests or the offline tools.

**Fix:** one inner function generic over the output (a const generic or a small trait). Keep it `#[inline(always)]` in the hot loop, and prove the output is bit-identical with render hashes.

### ~~O8. Integer-to-enum mapping inline in `apply_post_chain_params`~~ — FIXED
> **Status: FIXED** (2026-12-02) — OpenSpec change [`tidy-review-nits`](openspec/changes/archive/2026-12-03-tidy-review-nits/proposal.md). `SpaceMode::from_int` and `PostQualityMode::from_int` sit beside the enums (out-of-range values give Off and Normal, as the old `match` arms did); `apply_post_chain_params` calls them. Tests: `space_mode_from_int_maps_every_value_and_falls_back_to_off`, `post_quality_mode_from_int_maps_every_value_and_falls_back_to_normal`; every Space mode × five quality values renders bit-identically to the base commit.

`src/lib.rs:1077-1092` maps `space_mode` and `quality_mode` with literal `match` arms (0..3). The same mapping exists for other enums elsewhere.

**Fix:** `From<i32>` (or `from_int`) on `SpaceMode` and `PostQualityMode`, beside the enums, as `Object::from_int` already does.

### ~~O9. Changing Quality clears the clipper's filters~~ — FIXED
> **Status: FIXED** (2026-12-03) — OpenSpec change [`smooth-quality-switch-and-stereo-factory`](openspec/changes/smooth-quality-switch-and-stereo-factory/proposal.md). A factor change while audio plays crossfades the old oversampling (its filter states copied into a preallocated second set) into the new one over 3 ms, mixed before the DC blocker; before the first sample a change still just clears the filters. Every switch between the four quality modes under a 200 Hz sine at 0.9 of the ceiling now steps at most 1.04× the step before it (was 1.86–6.84×). Tests: `changing_quality_does_not_click`, `a_factor_change_fades_and_ends_on_the_mono_path`, `quality_changes_are_alloc_free` (`no_alloc`); fixed-quality renders bit-identical to the base commit.

`src/dsp/post_processing/oversampled_clipper.rs` (`set_oversample_factor`) zeroes the half-band states when the factor changes. Switching quality while audio plays gives a short discontinuity.

**Fix:** crossfade 2–5 ms, or accept it and say so in the Quality tooltip.

### ~~O10. The Factory reverb is mono~~ — FIXED
> **Status: FIXED** (2026-12-03) — OpenSpec change [`smooth-quality-switch-and-stereo-factory`](openspec/changes/smooth-quality-switch-and-stereo-factory/proposal.md). The maintainer chose by ear a Freeverb-style stereo room: the right channel has its own combs and all-passes, each 48 samples (at 48 kHz) longer than the left's; the left is the old room bit for bit. Tail correlation 0.009 (room alone; was 1), mean RMS within 0.02 dB, T30 +3.1 %, steady across 44.1–192 kHz. Tests: `the_factory_room_tail_is_stereo`, `the_stereo_factory_room_keeps_level_and_decay`, `the_stereo_factory_decay_holds_at_every_rate`, `factory_combs_stay_distinct_at_every_size`. 51 Factory presets re-levelled, 27 Wiki clips re-encoded.

`src/dsp/post_processing/post_chain.rs:247-249` sums the input to mono and returns `(wet, wet)`. The Spring runs one tank per channel and the Echo is stereo.

**Fix:** if a wider room is wanted, offset the right channel's comb delays (a few samples, mutually prime). It changes the sound, so do it only by choice.

---

## Nit

- ~~**N1.**~~ `src/dsp/resonators/core.rs:1753`: every arm of `match self.profile` returns `mode_sum`, so the `match` is dead. Replace it with `mode_sum`. **FIXED** (2026-12-02, [`tidy-review-nits`](openspec/changes/archive/2026-12-03-tidy-review-nits/proposal.md)): replaced by `mode_sum`; render hashes unchanged.
- ~~**N2.**~~ `src/dsp/resonators/core.rs:1170` (`rebuild_in_place`) writes defaults into `size_scale`, `rust_amount` and their siblings rather than the values the bank was built with. The state then reads wrong in a debugger or a test. Store the real values, or drop the fields if nothing reads them. **FIXED** (2026-12-02, [`tidy-review-nits`](openspec/changes/archive/2026-12-03-tidy-review-nits/proposal.md)): only three tests read them, so the six fields are gone; the tests compare the bank with one built at the default size and no material controls.
- ~~**N3.**~~ `src/dsp/interaction.rs:109`: `calculate_mode_coefficients` is public, allocates a `Vec` and is used only by tests. Make it `#[cfg(test)]` or move it to the tests. Also drop the "Removed 2026-05-28 (P3.1)" comments (`:20`, `:125`, `:216`); git has the history. **FIXED** (2026-12-02, [`tidy-review-nits`](openspec/changes/archive/2026-12-03-tidy-review-nits/proposal.md)): `#[cfg(test)]`, and the P3.1 comments removed.
- ~~**N4.**~~ `src/voice/mod.rs:1891`: `process_exciter_stereo(_width)` is a pass-through wrapper; inline it. At `:1944`, the "never fires today" comment is stale. **FIXED** (2026-12-02, [`tidy-review-nits`](openspec/changes/archive/2026-12-03-tidy-review-nits/proposal.md)): inlined, and the comment now says what the boost is; render hashes unchanged.
- ~~**N5.**~~ `src/voice/mod.rs:1203`, `:1213`, `:1224`: `set_sample_rate(self.sample_rate)` on the wire brush, metal pipe and metal chain at every note-on duplicates what `set_rate` already did. **FIXED** (2026-12-02, [`tidy-review-nits`](openspec/changes/archive/2026-12-03-tidy-review-nits/proposal.md)): the three calls removed; render hashes unchanged and `no_alloc` passes.
- ~~**N6.** `src/voice/mod.rs:940-944`: the ADSR's `Sustain` arm checks `!self.active` to enter Release, but `release_force_envelope` already moves the phase to Release on note-off. The branch is unreachable. Remove it with the C1 fix.~~ **FIXED** (2026-11-30, [`fix-specialty-adsr-release`](openspec/changes/fix-specialty-adsr-release/proposal.md)): removed; `a_note_released_in_sustain_is_in_release_on_the_next_sample` guards it.
- ~~**N7.**~~ `src/dsp/envelopes/mod.rs:10-11`: `#[derive]` sits between the doc comments, so the struct's doc is split. Also, `process_sample` divides `1.0 / sample_rate` every sample, and the voice calls `mseg.set_sample_rate` every sample (`voice/mod.rs:957`). Cache `dt` when the rate changes. **FIXED** (2026-12-02, [`tidy-review-nits`](openspec/changes/archive/2026-12-03-tidy-review-nits/proposal.md)): the doc comment is whole; the MSEG caches `dt` in `set_sample_rate`, which the voice calls when it builds a friction note's MSEG and in `Voice::set_rate` when the rate changes, not per sample. Test: `mseg_times_its_stages_in_seconds_at_96_khz`; render hashes unchanged.
- ~~**N8.**~~ `src/lib.rs:1385-1386`: `URL` and `EMAIL` are empty, so hosts show blank vendor links. Set `URL` to `https://corrosion-vst.org/`. **FIXED** (2026-12-02, [`tidy-review-nits`](openspec/changes/archive/2026-12-03-tidy-review-nits/proposal.md)): `URL` is `https://corrosion-vst.org/` and `EMAIL` the maintainer's address (their choice; only VST3 shows it). Test: `vendor_url_and_email_are_set`.
- ~~**N9.**~~ `src/kit/mod.rs` (`KitPad::params`): `.expect("pad values parse as a preset")` turns a bad value in data into a panic. It runs in `initialize` and on the GUI thread. Return a `Result` and skip the pad with a log line. **FIXED** (2026-11-30, [`harden-preset-file-input`](openspec/changes/archive/2026-12-03-harden-preset-file-input/proposal.md)): `params()` returns a `Result` and skips non-finite stored values (a `1e40` loads that parameter at its default); a pad the loader still rejects leaves its key empty with a `nih_log!` line, in `KitTable::load` and in the editor. Both cases panicked before. Tests: `a_non_finite_pad_value_loads_at_its_default`, `a_pad_the_parser_rejects_leaves_only_its_key_empty`, `selecting_a_pad_that_cannot_be_built_loads_nothing`.
- ~~**N10.**~~ Several stages have silent safety clamps that shape loud signals:
  - the HRTF spread at ±1.5 (`hrtf_spread.rs:109`);
  - the body at ±10 per mode and ±1 overall;
  - the drive at ±1, the filter's saturators.

  These are fine as guards, but document them in ARCHITECTURE so nobody mistakes them for the diode stage. **FIXED** (2026-12-02, [`tidy-review-nits`](openspec/changes/archive/2026-12-03-tidy-review-nits/proposal.md)): listed as guards, with their values checked against the code, in `docs/ARCHITECTURE.md` (post-chain stage table) and the Internals pages Post-Chain, Body, Spread and Space, and Filter and Drive.
- ~~**N11.**~~ `src/presets/mod.rs:1122`: Import reads any picked file whole (`read_to_string`) before it checks it. Choosing a multi-gigabyte file by mistake would stall the editor. Check `metadata().len()` against a limit (for example 1 MB) first. **FIXED** (2026-11-30, [`harden-preset-file-input`](openspec/changes/archive/2026-12-03-harden-preset-file-input/proposal.md)): `MAX_PRESET_FILE_BYTES` = 4 MB (a full 128-pad kit is 498 KB), checked from the metadata and bounded while reading, in `Preset::load` (so the user-folder scan too) and Import; such files count as skipped. Tests: `an_oversized_file_is_skipped_on_import`, `the_user_folder_scan_skips_an_oversized_file`, `a_file_at_the_limit_still_loads`, `a_full_128_pad_kit_imports`.

---

## FYI

- **F1.** `src/kit/mod.rs` (`KitTable::get`): the seqlock reads the slot with `read_volatile` while a writer may be writing. Under the Rust/C++ memory model that is formally a data race, even though the result is discarded. It is the standard seqlock caveat, and `MaybeUninit` prevents any invalid-value assumption. In practice it is fine on every target CI builds. A strictly sound alternative is a double buffer per slot with an atomic index.
- **F2.** `src/dsp/post_processing/lorenz_drive.rs`: the attractor doesn't depend on the input, and both channels start at `x = 0.1`. So Chaos Depth is a deterministic chaotic LFO, identical in left and right. It is not signal-dependent and not decorrelated. That is fine if intended; the Wiki should not say otherwise.
- **F3.** `src/dsp/post_processing/wdf_filter.rs`: at its defaults (20 kHz, resonance 0) the filter is not transparent above about 0.7 peak, where the stage saturators start. Resonance also lowers the passband by `1/(1 + 3.5·res)`, −13 dB at 1, even with the cutoff fully open. That is ladder behaviour, worth one line in the Wiki's Filter page if it isn't there.
- **F4.** `src/dsp/post_processing/lookahead_limiter.rs`: the window is 48 samples at every rate: 1 ms at 48 kHz, 0.5 ms at 96 kHz, as documented. The linear scan is fine at that size.
- **F5.** **Ruled out: a click when stealing a voice.** 16 sustained voices, then a 17th note. The largest sample step in the 4 samples after the steal was **0.015**, against **0.045** in the 100 ms before. Stealing the quietest voice keeps it inaudible, so no fade is needed.
- **F6.** **Ruled out: path traversal on Import and Save.** `sanitize_file_name` and `user_subfolder` refuse to leave the user folder, with tests (`../../etc/passwd` → `_.._etc_passwd`). Typed parsing plus `into_params` clamps every parameter of an imported or restored preset. Kit pad values go through the same loader; only `level_db` (R7) skips it.
- **F7.** `src/gui/file_dialog.rs`: the dialog thread is detached and answers through a one-slot channel. A dialog left open when the editor closes just finishes into a dropped receiver. macOS runs modal on the main thread, as AppKit requires. Nothing reaches the audio thread.

---

## Security (plugin)

- **Network:** none. Nothing listens or connects.
- **File I/O:** only on the GUI thread or in `initialize`: presets, import/export, Open folder. Paths come from the system dialog or from sanitized names.
- **Untrusted input** (preset files, project state): parsed by `serde_json`, migrated, then rebuilt through the parameter constructors, which clamp. The exceptions were R7 (`level_db`), N9 (`expect`) and N11 (unbounded read); all three are fixed (2026-11-30, [`harden-preset-file-input`](openspec/changes/archive/2026-12-03-harden-preset-file-input/proposal.md)), so there are none left.
- **`unsafe`:** the kit seqlock (F1), and parameter pointers taken from the plugin's own `param_map` (editor and kit), which outlive their users. No other `unsafe` was found in the audio path.
- **Dependencies:** `rfd` 0.18 (GUI only) and the vendored `nih_log` patch, which replaces `atty` (Dependabot alerts #1 and #2). No new findings.

---

## Suggested order

1. **C1.** A small, contained fix with a regression test; then reseed if Specialty presets move.
2. **R1, R2, R3.** All in the post chain; one change, `smooth-space-and-width`, with tests per scenario.
3. **R4 and R5.** Bit-identical at 48 kHz for R4; noise-level preset movement for R5.
4. **R7, N9, N11.** Input hardening, together.
5. **R6 and R8.** Only after the maintainer listens and decides.
6. **O1–O5.** Performance and zipper fixes, measured with `scripts/bench_ratios.py`, medians of 5.
7. **O6–O8 and the Nits.** Mechanical tidy-up, in their own change, render hashes unchanged.
