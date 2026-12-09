# Design

## Context

- `MSEG::loop_region` (`src/dsp/envelopes/mod.rs:373-384`) maps `LoopMode::PingPong` to the fixed region `(3, 4)`; `advance_stage` (`:344-367`) jumps from the end stage back to the start stage, which is all Forward does. There is no notion of direction.
- `process_sample` (`:259-320`) computes each stage as `start_level + (target − start)·curve(progress)`, with a fixed `(start, target)` pair per stage. A backward stage is that same mapping with `progress` replaced by `1 − progress`.
- Only friction exciters run the MSEG (`Voice::configure_envelope`, `src/voice/mod.rs:811`, loop set at `:866-875`). Drone mode forces Forward 3 → 4 (`src/lib.rs:713-720`), so Ping-Pong never runs in Drone mode.
- The factory bank: `experimental.rs:173` draws `loop_mode` from `[0, 0, 1, 2]`; 33 presets store 2 and 9 of those use a friction exciter (Bow 1, Corrugated Drag 2, Heavy Grinding 3, Stiff Point Scrape 2, Tension Rise 1). The curated folders set `loop_mode` only to 1 (`curated.rs:648`).

## Goals / Non-Goals

**Goals:** Ping-Pong honours Start and End, never jumps, stays real-time safe and bounded (the `MAX_TRANSITIONS` cap still applies); Forward and Off are bit-identical to today.

**Non-Goals:** changing Drone mode's forced loop (that is `decide-drone-loop-step`); looping Onset or Release; per-stage direction controls.

## Decisions

1. **Implement, don't remove (recommended).** Ping-Pong as specified gives something Forward can't: a loop without the jump back to the start level, i.e. a smooth tremolo or swell for bowed and scraped sounds. Removal is cheaper and bit-identical (Ping-Pong → Forward 3 → 4) but throws away a mode users can already pick, and needs a host migration plus a BREAKING note for Loop Mode automation (range 0..2 → 0..1).
2. **A direction flag plus the existing stage table.** Add `loop_backward: bool` to `MSEG` (runtime state, reset on `trigger`). When backward, `progress` becomes `1 − progress` and `advance_stage` walks to the previous stage of the region; at the start stage it flips forward and re-enters the start stage forward; going forward, reaching the end stage flips backward and re-enters the stage before it. Each re-entered stage starts at `step`, as transitions do now. No new allocation, one branch per sample in a cold-ish path.
3. **Turns repeat the boundary stage.** The sequence for region `s … e−1` is `s → … → e−1 → (e−1)← → … → s← → s → …`. Played backward, a stage ends at its own start level, which is the previous stage's end level, so every turn is continuous. A single-stage region (the default 3 → 4) becomes a triangle between the peak and the sustain level, one Decay time per slope.
4. **Hold played backward is still flat**, Sustain is never inside a region (it can only be the end stage), so only Attack, Hold and Decay ever run backward.
5. **Release from a backward stage** keeps today's rule: `release()` stores `current_level` and ramps from it.

### If the maintainer chooses removal instead

- Spec delta: MODIFY "Every loop configuration is real-time safe" to modes Off and Forward (0–1); REMOVE nothing else; ADD "Ping-Pong state migrates to Forward 3 → 4" to `mseg-envelope` (preset files in `migrate_preset_json`, host state in `Plugin::filter_state`).
- `loop_mode_param` range 0..1, `LOOP_MODE_ITEMS` two entries, the experimental generator maps a drawn 2 to `(1, 3, 4)`, and the proposal gains a **BREAKING** line for Loop Mode automation.

## Risks / Trade-offs

- [9 experimental presets change character] → the bank tests (floor and character) and a reseed; their names say "experimental", and the gating task plays them first.
- [Golden pin `loop_output_matches_golden` changes for the `pingpong` row] → re-pin it in the same commit, with the reason in its doc comment; the Off and Forward rows must stay unchanged, which proves Forward is untouched.
- [A backward Attack with a strong curve sounds like a reversed swell, not like Decay] → intended; curves are mirrored in time, which is what "backward" means.

## Migration Plan

None for the recommended branch: same parameter, same range, same values. Saved projects using Ping-Pong sound different (called out in the proposal and the Wiki).

## Open Questions

(none: the only decision is the gating choice in tasks 1.1, and each branch is specified above)

## Measurements

### A/B renders (2026-12-05)

`render_pingpong_ab` (ignored, `src/lib.rs`, in progress): each preset through the full post chain, C4 held 6 s at velocity 100, 7 s at 48 kHz; "today" is the fixed Forward Decay → Sustain loop (with the 2 ms restart glide of `decide-drone-loop-step`), "pingpong" the prototype of design decision 2 (`LEGACY_PINGPONG` switch). The last column is the largest change between consecutive 10 ms RMS windows of the held part: a rough measure of how hard the level pulses. Clips in `clips/` (Opus 48 kbps).

| clip | option | out RMS dBFS | largest 10 ms level change dB |
|---|---|---|---|
| bow-tank | today | -17.1 | 13.9 |
| bow-tank | pingpong | -19.3 | 17.9 |
| corrugated_drag-pipe | today | -18.7 | 17.8 |
| corrugated_drag-pipe | pingpong | -18.6 | 17.4 |
| corrugated_drag-plate | today | -19.4 | 17.7 |
| corrugated_drag-plate | pingpong | -19.4 | 17.7 |
| heavy_grinding-chain | today | -18.0 | 5.2 |
| heavy_grinding-chain | pingpong | -18.0 | 5.2 |
| heavy_grinding-plate | today | -17.1 | 7.8 |
| heavy_grinding-plate | pingpong | -17.3 | 7.8 |
| heavy_grinding-tank | today | -17.7 | 1.5 |
| heavy_grinding-tank | pingpong | -17.7 | 1.7 |
| stiff_point_scrape-chain | today | -17.5 | 5.8 |
| stiff_point_scrape-chain | pingpong | -18.2 | 4.8 |
| stiff_point_scrape-industrial_cog | today | -16.9 | 3.8 |
| stiff_point_scrape-industrial_cog | pingpong | -17.8 | 1.6 |
| tension_rise-sheet_metal | today | -16.8 | 8.8 |
| tension_rise-sheet_metal | pingpong | -16.8 | 8.8 |
| default-bow-pingpong-3-4 | today | -11.4 | 7.4 |
| default-bow-pingpong-3-4 | pingpong | -28.6 | 25.4 |
| default-bow-pingpong-1-3 | today | -11.4 | 7.4 |
| default-bow-pingpong-1-3 | pingpong | -9.6 | 17.1 |

- Three of the nine presets render identically: `corrugated_drag/plate`, `heavy_grinding/chain` and `tension_rise/sheet_metal` are in Drone mode, which forces Forward 3 → 4 whatever Loop Mode says. Six presets can move; with Decays of 1–2.5 s most of them barely turn within 6 s (±0.9 dB). The largest: `bow/tank` (1 → 5, i.e. Attack to Decay) −2.2 dB, the two Stiff Point Scrape presets −0.7 / −0.9 dB.
- **The default Bow patch with Ping-Pong 3 → 4 drops 17 dB** (−11.4 → −28.6 dBFS) and pulses hard (25 dB swings): the triangle never kicks the bow back to the peak, so the bow stalls on the slow way up, like Drone without its forced loop (`decide-drone-loop-step` option C, −29.5 dB). With 1 → 3 (Attack, Hold and back) it is 1.8 dB louder than today and swells (17 dB).
- Removing Ping-Pong instead maps it to Forward 3 → 4: every "today" clip, bit for bit.

### Choice (2026-12-05)

**Implement** (maintainer, after the clips), as design decisions 2–5 describe. The spec delta now carries `decide-drone-loop-step`'s restart glide in the Forward requirement, and "Ping-Pong differs from Forward" compares the largest one-sample change (Forward's 2 ms glide back to the peak) instead of "a step".

*As built:* `loop_backward` on `MSEG` (cleared by `trigger` and `release`); a backward stage uses `1 − progress`; `advance_stage` handles Ping-Pong first while the gate is held: going forward, reaching the end stage turns back into the same stage; going backward, it walks to the previous stage (`previous_stage`) and, at the start stage, turns forward into it again. `loop_region` clamps Ping-Pong's Start and End like Forward's. Ping-Pong never restarts, so it never takes the restart glide. The A/B switch and render module are removed.

### Tests

Red on the old Ping-Pong, green now: `default_pingpong_is_a_triangle` (0.5 → 1 → 0.5 at 0.38 / 0.68 / 0.98 s, largest step ≤ one sample's slope), `pingpong_honours_start_and_end` (Onset, Attack, Hold, Hold←, Attack←, Attack, Hold, Hold←; never Decay or Sustain), `pingpong_differs_from_forward` (Forward's largest step > 20× Ping-Pong's), `degenerate_pingpong_matches_loop_off`, `pingpong_releases_from_a_backward_stage`. `loop_output_matches_golden`: only the `pingpong` row re-pinned (gnu and musl agree); Off, Forward and scrape unchanged. `every_loop_configuration_is_bounded`, `default_and_drone_loops_never_hit_transition_cap`, `mseg_loop_safety` and `no_alloc` pass.

### Presets and clips

Reseeded at committed tries, base vs change on musl: only `heavy_grinding/plate` (+0.10 dB of Output) and `heavy_grinding/tank` (0.00 dB, 0.3181 → 0.318) moved. The other four Tonal friction presets that store Ping-Pong turn after the leveller's window (Decays 1–2.5 s), so their stored level holds. One guide clip differs between base and change and was re-encoded: `params/loop_mode/max`. The fingerprint is unchanged.

*Found:* the new level 0.318 tripped clippy's `approx_constant` (≈ 1/π) in the generated `levels.rs`; the seeder now writes `#[allow(clippy::approx_constant)]` above `LEVELS`.

### Help

Ping-Pong's ⓘ text describes the new loop; Forward's says it swings back in 2 ms (it said "jumps", stale since `decide-drone-loop-step`); End's says "back toward Start". Guide data exported, Spanish entries updated.

### Docs and close-out

- Wiki (EN + ES): Envelopes (what Ping-Pong does, the stall trap with numbers, short stages or Forward as the fix), Drone (Loop Mode is ignored there), DAW projects, Preset files and Troubleshooting (old Ping-Pong patches sound different; the restart-glide lines scoped to Forward). Internals: Envelopes and Modulation (mechanism, a Ping-Pong state diagram with its text twin, tests; a stale Pos Wander bullet fixed), Friction Exciters, Parameters, Testing. ARCHITECTURE, README, the backlog item removed.
- A reviewer pass corrected 11 claims, mainly: 1 → 3 at the default stage times flutters (about 0.14 s per cycle) rather than swells, and a slow climb stalls the bow again (writer's renders: MSEG Attack 0.3 s −31.3 dBFS, 1 s −45.9 dBFS, vs −9.6 at the default); a 50 ms Decay on 3 → 4 is about 4 dB under the default Forward loop (−15.7 vs −11.4 dBFS).
- `cargo fmt --check`, clippy `-D warnings`, `cargo test --workspace --no-default-features` (575 lib tests), `cargo test --lib` (657), `no_alloc`, `mseg_loop_safety`, `internals_wiki` and `npm run check -- --complete` pass.

