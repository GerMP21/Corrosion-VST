# Design

## Context

Each claim was re-checked against `dev` on 2026-11-26 by reading the code (none re-measured yet; the gating and test-first tasks measure them):

| # | Item | Where | Confirmed |
|---|---|---|---|
| 1 | Bow ripple | `src/dsp/exciters/bow.rs:120-126`: `bow_position += rate::step(bow_velocity, ratio)`, wrapped at 1, then `sin(2π·bow_position)`. The phase moves ~`v` cycles per 48 kHz sample, so the ripple is `v · 48 kHz` in true frequency and folds. The backlog's three numbers fit `v ≈ 0.938` exactly (48 000 − 45 041 = 2959; 45 041 − 44 100 = 941). | yes (arithmetic) |
| 2 | Wire Stiffness | `src/dsp/exciters/wire_brush.rs:165-179`: `alpha = dt/(RC + dt)` used in the high-pass form `alpha·(y + x − x₋₁)`. With `alpha ≪ 1` that is a scaled differentiator whose gain grows with the cutoff, so stiffness mostly scales level. | yes (reading) |
| 3 | Pos Wander | `src/params.rs:2306-2312` (range 0–1) vs `src/dsp/interaction.rs:81-84` (`amount.clamp(0.0, 0.5)`). Factory bank: max 0.3998 (`experimental.rs:186` draws 0–0.4). | yes |
| 4 | Web diode dot | `Plugin::process` publishes after `process_block` (`src/lib.rs:1511-1512`); `WebEngine::process` (`src/web/mod.rs:146-162`) calls `process_block` and never publishes; `report()` takes the meter (`:216`). | yes (reading) |
| 5 | Lookahead stale samples | `limit_frame` (`src/lib.rs:1279-1291`) picks the path per block; the lookahead limiters are reset only in `panic_frame` (`:1267-1268`) and `reset()`. | yes (reading) |
| 6 | Empty kit → Tonal | `Preset::from_params` writes `kit` only when non-empty (`src/presets/mod.rs:704-707`); `migrate_old_kit_mode` (`:83-90`) turns Kit without `kit` into Tonal. Host state is unaffected: `kit` is a `#[persist]` field (`src/params.rs:97`) that is always written, so `migrate_host_old_kit_mode` (`src/lib.rs:410-420`) sees it. | yes (reading; host claim to test) |
| 7 | Drop Envelope Spread | host 40–400 ms (`src/params.rs:2071-2078`) vs `spread_ms.clamp(50.0, 1000.0)` (`src/dsp/exciters/metal_chain.rs:111`). | yes |
| 8 | Stale docs | Examples confirmed: Brightness "±2 octaves" (`src/lib.rs:194`, `:244`) while `2^(2b)` with `b` in ±0.5 is ±1 octave; `PlayMode` doc (`src/params.rs:1250-1262`) still describes 10-note kit slots; `src/gui/mod.rs:1-10` (4 sections, Pipe/Plate/Tank/Chain); `src/dsp/utils/mod.rs:1-5` ("not used in the real-time plugin path"); `WdfLadderFilter` in `wdf_filter.rs` is a TPT ladder. | partly: the backlog says the full ~30-item list is in the archived `add-internals-wiki/design.md`; it is not (that file only says "stale comments and docs"). The Internals pages describe each discrepancy, so the list is rebuilt from them. |

## Goals / Non-Goals

**Goals:** each item fixed so the code, its help text, the Wiki and the Internals pages agree; each sound change gated by the maintainer's ear; every fix covered by a test that fails on today's code.

**Non-Goals:** Spread Width's help (`widen-hrtf-spread`); the stale comments `tidy-review-nits` owns (N3 P3.1 comments, N4 "never fires", N7 MSEG doc order); real Bow stick-slip (`bow-stick-slip`); splitting files (`split-largest-source-files`).

## Decisions

### 1. Bow ripple: `K · v` hertz (recommended)

- The ripple phase advances by `K · v / sample_rate` cycles per sample, `K` set so the default patch's ripple at 48 kHz stays at today's ~2959 Hz (`K ≈ 3150 Hz` per unit speed, measured in task 1.1). Lower speeds give a slower ripple, which is what a rougher, slower bow does.
- Alternative A: keep today's 48 kHz sound exactly by defining the ripple as the folded 48 kHz frequency (`fold(v · 48 kHz)` in hertz) at every rate. Bit-near at 48 kHz for every speed, but the pitch-versus-speed curve stays a zig-zag nobody designed.
- Alternative B: drop the ripple from the force (Roughness keeps its friction term). Spec delta becomes "Roughness never adds a component above Nyquist".
- Bowed presets: render before/after, bank tests, reseed. Land this before `bow-stick-slip`.

### 2. Wire Stiffness: a real high-pass, level-compensated (recommended; *not built*: inert behind the rectifier, so the maintainer chose the alternative, see Measurements)

- `alpha = RC/(RC + dt)`; the output scaled by a gain that keeps a single impulse's peak or energy roughly constant across 0–1 (fit in task 2.1), so the control moves brightness, as the help text says.
- Alternative: keep the sound and rename/re-describe it as a level control ("Wire Force"?): a parameter-name change is a host-visible rename; the spec delta becomes "its help says it sets the brush's level". Not recommended: Pressure already sets level.
- Wire Brush presets move: bank tests, reseed.

### 3. Position Wander: shrink the range to 0–0.5 (recommended; *not chosen*: the maintainer chose Alternative A, rescale, see Measurements)

- `position_wander_param` becomes 0–0.5 (default unchanged at 0). Values above 0.5 in presets and projects clamp on load to 0.5, which is exactly what the bus did with them, so saved sounds are bit-identical: no migration code. **BREAKING for automation:** normalised automation now spans half the old plain range.
- Alternative A, rescale (`depth = 0.5 · value`, range kept 0–1): automation keeps its normalised meaning but every stored value would need halving, and old and new presets can't be told apart without a new marker field; **BREAKING** too, with migration risk.
- Alternative B, let the bus use 0–1: the strike position then sits at 0 or 1 for part of each cycle, where `sin(nπp) = 0` and the exciter stops driving the modes, so wander above 0.5 would add dropouts. Not recommended.

### 4. Publish the diode meter inside the shared block path

`process_block` ends by publishing `post_chain.take_clipper_reduction_db()` to the meter; `Plugin::process` drops its own publish. One path, so the plugin and the web app can't diverge again. Plugin output is bit-identical (the meter is read-only for audio).

### 5. Limiter switch: clear, then crossfade from the Hard path (*As built: feed the line in Hard instead of clearing it*, see Measurements)

On a mode change into Lookahead, clear both delay lines (`LookaheadLimiter::reset`) and, for the delay's length (48 samples), crossfade linearly from the Hard-limited sample to the lookahead output, so there is neither stale audio nor a 1 ms gap. On a change into Hard, nothing is replayed (the Hard path has no state); clear the lookahead lines then too, so the next switch starts clean. Mode changes are already detected per block (`latency_change`).

### 6. An empty kit in Kit mode writes `kit` (recommended)

`Preset::from_params` writes the `kit` field whenever Note Mode is Kit, even with no pads; other modes keep omitting an empty kit. A preset saved before `per-key-kits` still has no `kit` and still loads as Tonal. Alternative: keep today's behaviour and document it in the Wiki's kit page (spec unchanged).

### 7. Drop Envelope Spread: clamp 40–1000 ms

Match the clamp to the host range's bottom. No factory preset stores under 50 ms; user presets stored at 40–50 ms change (they were inert there).

### 8. Stale docs: list first, then fix

Task 8.1 rebuilds the list from the Internals pages (every "the comment says", "despite its name", "still says" note) and the backlog's examples, into `## Measurements` with file and line, then each line is fixed. The filter file is renamed to `ladder_filter.rs` with `LadderFilter` (a mechanical rename, Internals source links and ARCHITECTURE updated), after `trim-post-chain-per-sample-work` lands because O3 edits that file.

## Risks / Trade-offs

- [Items 1 and 2 move presets the maintainer has already approved] → gated A/B, bank character checks, a reseed listing what moved.
- [Item 3's automation break] → called out in the proposal and the Wiki; the factory bank and saved state are unaffected.
- [Item 5's crossfade mixes two signals 48 samples apart for 1 ms] → a comb for 1 ms; measured by the no-dropout scenario and a click check (`scripts/check_clicks.py`) on the switch.
- [A large rename collides with other in-flight changes] → item 8's rename is its own commit, applied last.

## Migration Plan

- Item 3: none needed (clamping on load reproduces today's depth); release note for automation.
- Item 6: presets saved after this change carry `"kit"` in Kit mode; older readers ignore nothing (the field already exists).

## Open Questions

(none: items 1, 2, 3 and 6 are decided at their gating tasks between the options above)

## Measurements

### Decisions (tasks 3.1 and 6.1, maintainer, 2026-12-02)

- **Position Wander: rescale** (Alternative A), not the recommended shrink. The parameter keeps 0–1; the bus applies `depth = 0.5 · value` (`InteractionState::set_position_wander`). Old values `v` acted as `min(v, 0.5)` and migrate to `min(2·v, 1)`: ×2 then ×0.5 is exact in binary floating point, so saved sounds are bit-identical. A marker tells new state from old: `extra.position_wander_full_range: true` in presets, and a persisted `position-wander-full-range` field in host state. Migration doubles the parameter and every kit pad's `position_wander`, in presets and in host state (the `kit` field). The factory bank's values double (its generator's range 0–0.4 becomes 0–0.8), so it sounds the same. **BREAKING for automation:** normalised automation now gives half the depth it gave below 0.5.
- **Empty kit: round-trip as Kit** (recommended).


### Group 7: Drop Envelope Spread

`the_bottom_of_the_drop_spread_range_acts` failed on the old code (40 ms dropped the links exactly like 50 ms) and passes with the 40–1000 ms clamp; at 40 ms the last of 12 links lands within 44 ms. The factory bank's smallest stored Drop Envelope Spread is 83.41 ms (presets and pads), so no preset moves. The Wiki doesn't state the clamp; the Internals Hit Exciters table did and is updated.

### Group 6: empty kit

`an_empty_kit_preset_round_trips_as_kit` failed on the old code (the preset came back in Tonal) and passes now; `an_empty_kit_project_round_trips_as_kit` passed before and after (the host path was never affected: the persisted `kit` field is always written). The old-Kit migration tests, `tests/preset_roundtrip.rs` and `generated_bank_equals_the_files_on_disk` pass (no factory preset is in Kit mode without pads). Wiki: one line on the Kit page (EN + ES).

### Group 4: the web app's diode dot

- The tests live in `web/engine/tests/engine.rs`, not beside `WebEngine` in `src/web/mod.rs`: that module builds only with the `web-host` feature, which only the `web/` workspace (with its patched NIH-plug) can enable. Run with `cd web && cargo test --target x86_64-unknown-linux-gnu -p corrosion-web-engine` (CI's `web` job runs `cargo test -p corrosion-web-engine`).
- `a_loud_block_reports_the_diode_reduction` reported 0.00 dB on the old code and passes now. *As built:* the spec's 6 dB needs a block that really drives the diode that far: a Hard Mallet chord at velocity 127 with Drive 5 reached only 2.32 dB at the default Analog Ceiling, so the test lowers the ceiling to 0.2 (the diode's limit is the ceiling ÷ 1.3). `a_quiet_block_reports_no_reduction` passes before and after.
- The publish moved from `Plugin::process` into the end of `Corrosion::process_block`; the meter is read-only for audio, so the plugin's output can't change (checked with the final render hashes).

### Group 5: limiter switch

- *As built (maintainer, 2026-12-02):* the design's "clear the lines, then crossfade from Hard" would fade to silence: a cleared line outputs zeros for its first 48 samples, so the crossfade ends on silence and the signal jumps back at sample 48. Instead the Lookahead lines are fed while Hard is in use (`LookaheadLimiter::feed`, no limiting), so they always hold the last 48 samples; a mode change in either direction crossfades the two paths linearly over 48 samples (`follow_limiter_mode`, `limiter_fade_remaining`), and a switch into Lookahead starts its gain at unity (`release_gain`).
- `switching_back_to_lookahead_replays_no_old_audio` failed on the old code (the first 48 samples replayed the old tone at 0.4999) and passes now (exactly 0 after a silent Hard second). `switching_to_lookahead_leaves_no_gap` failed on the old code (−3.61 dB over the first 2 ms, the line's silence) and passes now: −2.10 dB, largest step 0.0313 against the tone's 0.0288 (1.09×, bound 1.5×).
- `tests/limiter.rs`, the plugin's limiter tests and `no_alloc` pass. `scripts/check_clicks.py` was not run on a rendered switch: its fixed 0.5 sample-delta threshold is far looser than the in-test step bound, so it adds nothing here.
- Steady in either mode the output is bit-identical (Hard returns the clamp, Lookahead the limiter, as before; the extra writes in Hard don't touch the output).

### Group 3: Position Wander rescale

- Tests (`position_wander_rescale_tests` in `src/lib.rs`): `the_top_of_the_wander_range_acts` (0.9 vs 1.0 on a bowed Plate rendered identically before, differ now), `an_old_preset_is_doubled_and_a_new_one_round_trips` (0.3 → 0.6, 0.8 → 1.0, 0 → 0; a new preset keeps 0.3 and carries the marker), `an_old_presets_pads_are_doubled` (a pad's 0.8 → 1.0, its other values untouched), `an_old_project_is_doubled_and_a_new_one_is_left_alone` (host value 0.3 → 0.6 and a pad in the `kit` field 0.8 → 1.0, marker added; with the marker nothing changes). All four failed on the old code. `old_host_state_keeps_its_wander` now also expects the doubled value (0.3 → 0.6).
- The factory generator still draws Position Wander in 0–0.4 and stores the draw doubled: drawing in 0–0.8 instead would round to four significant digits after scaling, so the value would not be exactly twice the old one. All 144 doubled values are exactly 2× in `f32`. The bank files were rewritten from `bank()` with the stored levels (no re-levelling, so the seeder's platform dependence doesn't touch them): 144 experimental values doubled and the marker added to all 214 files, nothing else.
- **Bit-identity:** `render_presets` over the whole factory bank (214 WAVs) on the base commit (old files, old code) and on this change (new files, new code): every WAV identical. The legacy corpus (50 presets, none with Pos Wander above 0) also renders identically.
- Tests and benchmark that used Wander 0.5 for a depth of 0.5 now use 1.0 (`wandering()` in the voice tests, `voice_manager_sixteen_voices_wander`, `control_response`'s Wander Rate setup). The "singing-bowed-lead" recipe's Pos Wander goes 0.3 → 0.6 (Wiki text too), so it sounds the same.
- Guide data unchanged (the range and the ⓘ text still hold). Wiki (EN + ES): Pos Wander's text on the Mechanical Linkage page, older presets, DAW projects (migration and the **BREAKING** automation note), Troubleshooting, the recipe.

### Group 1: Bow Roughness ripple

- **Today, measured** (the default Bow, velocity 100, bow speed 0.9384 after 1 s): true ripple 45 041 Hz, heard at 941 Hz (44.1 kHz), 2959 Hz (48 kHz) and 45 041 Hz (96 kHz). At 48 kHz it also runs backwards with velocity: 6927 Hz at velocity 80, 2959 at 100, 2397 at 127.
- **A/B at 48 kHz** (the default patch and the 22 curated Bow presets, C4 held 1.6 s), against today:

| Option | Pads and drones | The four bowed leads | Other |
|---|---|---|---|
| `K·v` (recommended) | −30 to −42 dB difference, level within 0.1 dB | Bowed Beam Lead −11.45 dB, Bowed Cable Lead −10.16, Bowed Spring Lead −7.35, Pipe Bow Lead −4.61 dB of level | Bowed Cable Sub +1.26 dB; Low Sheet Bow, Sheet Bow Organ, Sheet Spring Organ −11 to −19 dB difference; Sheet Bow Shimmer, Sheet Bow Drone and Glass Sheet Lead chaotic (any change diverges) |
| A: fold at 48 kHz (signed) | ≤ −25 dB in 20 of 23 | about unchanged | the chaotic two diverge |
| B: no ripple | like `K·v` | like `K·v` | Roughness keeps only its friction effect |

- **Maintainer (2026-12-03): `K·v`**, `RIPPLE_HZ_PER_SPEED = 3150` (2956 Hz on the default patch, the old 48 kHz pitch within 0.1 %; the audition used 3155). The phase step is `speed · 3150 / fs`, cached in `set_sample_rate`.
- Tests (`tests/bow_exciter.rs`): `the_bow_ripple_has_one_pitch_at_every_rate` (942 vs 2959 Hz on the old code) and `the_bow_ripple_never_folds` (19 294 vs 47 999 Hz at speed 5 on the old code) fail before and pass now. `every_sound_shaping_control_changes_its_note` passes.
- **Bank:** the seeder was run on gnu on the base commit and on this change; only the 28 files (and 29 level entries) that differ between those two runs are taken, so the seeder's platform dependence moves nothing else. Re-levelled Output: Bowed Cable Lead 0.5085 → 1.529, Pipe Bow Lead 1.011 → 3.157, Bowed Spring Lead 1.179 → 5.61, Bowed Beam Lead 1.064 → 3.078 (+9.6, +9.9, +13.5, +9.2 dB), Bowed Cable Sub 7.686 → 6.055, `experimental/bow/pipe` 21.67 → 8.781, `bow/plate` 5.364 → 0.7491, `bow/taut_cable` 70.69 → 47.89, `bow/coil_spring` 11.45 → 9.952; the rest within 0.03 dB-scale rounding. The leads pass their character checks after re-levelling.
- **Beam Bow Chorale** failed `chord_patches_are_pitched_harmonic_sustaining_and_clean` (the I-Beam's mode near 2564 Hz came through, 37.8 cents off the series). Roughness 0.1 or Speed 0.6 fix it; the maintainer chose **Speed 0.5 → 0.6** by ear (same level; −19.7 dB from today). Its Output 15.37 → 15.38.

### Group 2: Brush Wire Stiffness

Wire Brush note on Plate, C3 at velocity 100 (2 s, released at 1 s), measured whole:

| Filter | Stiffness 0 | 0.3 | 0.6 | 1 | Energy above 2 kHz (0 → 1) |
|---|---|---|---|---|---|
| Today (`dt/(RC + dt)`) | −32.2 dBFS | −15.6 | −14.2 | −13.5 | 0.00 → 0.24 % (centroid 259 → 320 Hz) |
| True high-pass (`RC/(RC + dt)`) | −11.6 | −11.7 | | −12.1 | 0.59 → 0.57 % (inert) |
| Area-preserving low-pass, 100–4100 Hz | −14.2 | −11.6 | | −11.5 | 0.16 → 0.62 % (almost all between 0 and 0.3) |
| The same, 200 Hz–8 kHz, log | −13.0 | −11.7 | −11.5 | −11.6 | 0.38 → 0.60 % |

- The design's high-pass is inert because the brush's output is rectified (`max(0)`): the rectifier drops the negative tail with which a high-pass removes each impulse's lows.
- The low-pass alternative moved the Wire Brush bank (A/B clips of Brush Plate Swish, the nine experimental Wire Brush presets and the Rust Belt, Scrapyard and Wire kits): +2 to +4 dB on most, +12.5 dB on Wire Brush · Plate, +18.3 dB on Wire Brush · Sheet Metal.
- **Maintainer (2026-12-03): keep the sound and re-describe it as a level control.** The ⓘ text is shared with the Spring's Wire Stiffness (the help table is keyed by label), so it now says both: "on the Wire Brush, higher strikes harder, louder and a little brighter; on the Spring, higher sounds brighter" (EN and ES guide data). The Wiki's Wire Brush page (EN + ES), the code comment and the Internals Hit Exciters page say the same. No preset or clip moves.
- `wire_stiffness_sets_the_strikes_force` (in `src/dsp/exciters/wire_brush.rs`) guards it: louder and no darker at 0, 0.3, 0.6, 1, over 10 dB of span. It describes today's behaviour, so it passed before too.

### Group 8: stale comments and docs (list rebuilt, task 8.1)

The backlog's "about 30, listed in the archived `add-internals-wiki` design" list doesn't exist (that file only says "stale comments and docs"). Rebuilt from the Internals pages' notes ("still says", "despite its name", "the comment says", "describe richer physics") and the backlog's examples, each checked against the code; tidy-review-nits' N3/N4/N7 and Spread Width's help (`widen-hrtf-spread`) excluded:

| # | Where (before) | What it said | Fixed to |
|---|---|---|---|
| 1 | `src/lib.rs:194`, `:244` | Brightness "±2 octaves" | ±1 octave (`2^(2·b)`, `b` in ±0.5); also Internals Signal-Chain's table |
| 2 | `src/params.rs:283` | Global Time "scales all envelope times proportionally" | multiplies the MSEG's speed (10 = ten times faster) |
| 3 | `src/params.rs:1262` | `PlayMode::Kit` as 10-note object slots | per-key pads, keys without a pad silent |
| 4 | `src/gui/mod.rs:1-10` | a four-section layout (Exciter, Object, Damage, Space) | header, macro strip, three columns, footer, keyboard strip |
| 5 | `src/dsp/utils/mod.rs:1-5` | "not used in the real-time plugin path" | `noise`, `dc_blocker`, `rate`, `contact` run per sample |
| 6 | `src/dsp/utils/mod.rs:8` | `GOLDEN_STEP` used by exciters, voices and the chain | the Chain generator only |
| 7 | `src/dsp/utils/budget.rs:1-5` | the voice uses the estimates | only a test; `MAX_MODES` is the bound |
| 8 | `src/dsp/resonators/basic.rs:1-12`, `:239` | waveguide, cylindrical shell, "chaotic weakly-coupled oscillators", "Gaussian Orthogonal Ensemble" | the closed formulas that run |
| 9 | `src/dsp/resonators/coil_spring.rs:1-3` | "helical waveguide", "comb-filter pickup structure" | a compressed mode series with a cosine gain comb |
| 10 | `src/dsp/exciters/heavy_grinding.rs:107-111` | Grit Color's upper half "HPF" | one low-pass, brighter above 0.5 |
| 11 | `src/lib.rs` `reset()` doc | "called when playback starts/stops" | after `initialize` and on host resets |
| 12 | `src/gui/editor.rs` `selected_factory_preset` | an index into factory and user presets | renamed `selected_preset` |
| 13 | `tests/velocity_expressivity.rs` `high_velocity_has_faster_decay` | checks energy, not decay | renamed `high_velocity_keeps_at_least_half_the_low_velocity_energy` |
| 14 | `src/dsp/post_processing/wdf_filter.rs`, `WdfLadderFilter` | "WDF" for a TPT ladder | renamed `ladder_filter.rs`, `LadderFilter` (task 8.3, own commit) |
| 15 | `src/dsp/exciters/wire_brush.rs` comment | "brighter, sharper" | the strike's force (group 2) |

Not changed: Vel To Peak's name ("despite its name it doesn't read velocity", Envelopes and Modulation) is a host parameter name, and renaming it is a host-visible change outside this list. The Internals notes for items 1–13 were reworded (task 8.4).

### Group 4 in the browser (task 4.3)

The web app built with `web/scripts/build.sh` and served by `serve.cjs`, driven by Playwright in headless Chromium: after "Audio on", the engine's report (the first `f32` of `window.corrosionMeter.report`) stayed at 0 dB while idle and reached 1.15 dB on an eight-note velocity-127 chord on the default patch; the screenshot shows the Brickwall Limiter panel's dot lit. Before this change the report could only be 0.
