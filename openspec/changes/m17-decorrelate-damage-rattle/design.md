# Design: m17-decorrelate-damage-rattle

## Context

Checked on `dev` (2026-11-26), `src/voice/mod.rs`:
- `rattle_noise(signal_level)` (`:1632-1655`) returns 0 at Damage 0; otherwise white noise from `self.rattle_noise` (a `Noise` seeded per note with `salted(seed, 0)`, `:1088`), rate-levelled with `rate::white_noise`, halved, and scaled by `damage·(level − threshold)·0.08` above a damage-dependent threshold.
- The stereo path (`:1936-1947`) calls it once with the mono level and adds the same sample to both channels, and to the high-pass boost path through `mono + rattle`. The mono path (`:1852-1859`) adds it to the one channel.
- The comment at `:1648-1651` and Internals `Material-Transformations` document the mono rattle.

## Goals / Non-Goals

**Goals:** a rattle that spreads with the note (A1), optionally buzzier (A2), with the same per-channel level; Damage 0 untouched.

**Non-Goals:** the rattle's gate and threshold, its level law, Metal Chain's own Internal Rattle (a different control), and the damage companion modes.

## Decisions

### A1: a second noise stream for the right channel

- Add `rattle_noise_right: Noise` beside `rattle_noise`, preallocated, seeded per note with `salted(seed, 1)` (a new salt, so it is independent of every other stream) and reseeded where the first one is (`:1548`).
- Split the gate from the noise: compute the gate amount once from the mono level, then multiply it by each channel's noise. Left keeps today's stream, so a mono fold-down of the old left channel is unchanged in character.
- The high-pass boost path takes the average of the two rattles (it is a mono path, as today).
- The mono path keeps one stream: offline mono renders and `process_sample` stay bit-identical.

*Alternative:* a decorrelating all-pass or a one-sample delay on one channel. Cheaper, but a short delay of white noise is still strongly correlated after any filtering downstream, and an all-pass colours it. Two streams cost one RNG step per sample on damaged voices only.

### A2: optional high-pass

A one-pole high-pass per channel, about 1 kHz (coefficient from `rate`, exactly its 48 kHz value at 48 kHz), with a fixed make-up gain so the rattle's RMS stays within 1 dB of A1's. Under A2 the spec gains a scenario: "the rattle's energy below 300 Hz is at least 10 dB under its energy above 2 kHz".

### B: keep it

The spec delta becomes "the rattle is the same noise on both channels, by design", with a test pinning left = right in the rattle; the comment and docs already describe it.

## Risks / Trade-offs

- [The mono fold-down of the rattle is 3 dB quieter] → inherent to decorrelation; the rattle is a texture well under the note's level; mention it in the Wiki only if the maintainer hears it.
- [Presets with Damage move] → bank tests; reseed if levels move; the maintainer listens to the percussion folder.
- [`no_alloc`] → the second `Noise` lives in the voice from `new()`.

## Migration Plan

None. Presets keep their values; damaged presets sound wider.

## Decision

**A1, decorrelate** (maintainer, 2026-12-05, after the A/B clips below, with the levels in hand).

*As built:*
- `rattle_gain(level)` holds the gate and level law; `rattle_noise` (mono path) and `rattle_noise_stereo` (stereo path) multiply it by their noise. The mono path's samples are bit-identical (render hashes at Damage 6, 16 exciters × 2 objects, against a clean tree).
- The right channel's stream is `rattle_noise_right`, seeded per note with `salted(seed, 1)` and reset with the other.
- A test-only `RattleMode` (Independent, the default, or Shared) and a test-only `rattle_tap` (the last stereo rattle pair) replace the A/B switch; the A/B render module was removed (it is in git).
- **Spec scenario changed:** the Bow on a Plate never opens the gate at the voice (its level stays under the threshold), and subtracting a rattle-off render can't isolate the rattle on a chaotic exciter (the note itself diverges). The scenario now uses a Bow on a Tank (gate open for the whole second) and records the rattle inside the voice. The bounds (correlation < 0.1, level within 1 dB) are unchanged. A scenario pins the mono path's bit identity.

## Measurements

### A/B prototype (task 1.1, 2026-12-05)

A test-only switch (`RATTLE_MODE_DEFAULT`, `Voice::rattle_mode`: shared, A1, A2, off) selects the rattle from one build; the default position is today's code path. `rattle_ab::render_rattle_ab` (ignored, `src/lib.rs`) renders each case four times, and the rattle is isolated as the render minus the rattle-off render. Clips in `clips/` (48 kbps Opus, `<name>-today`, `-A1`, `-A2`). Velocity 100, release build, gnu.

| clip | mode | rattle L/R corr | rattle L dBFS | rattle R dBFS | rattle vs note dB |
|---|---|---|---|---|---|
| bow-plate-damage6 (the spec's case: Bow, Plate, Damage 6, Width 1.5) | today | 1.000 | −91.9 | −91.9 | −54.2 |
| | A1 | 0.911 | −95.0 | −94.9 | −57.2 |
| | A2 | 0.808 | −98.3 | −98.3 | −60.6 |
| rust_belt_kit-snare (pad 38, Damage 2) | today | 0.444 | −72.4 | −73.5 | −54.7 |
| | A1 | 0.037 | −74.6 | −76.8 | −57.4 |
| | A2 | −0.016 | −75.3 | −77.8 | −58.2 |
| rust_belt_kit-crash (pad 49, Damage 2.5) | today | 1.000 | −68.1 | −68.2 | −46.8 |
| | A1 | 0.863 | −70.0 | −69.1 | −48.2 |
| | A2 | 0.886 | −71.4 | −70.8 | −49.8 |
| electromagnetic_hum-taut_cable (Damage 0.58) | today | 0.916 | −65.0 | −65.0 | −47.2 |
| | A1 | 0.029 | −65.0 | −65.0 | −47.3 |
| | A2 | −0.222 | −66.0 | −66.1 | −48.3 |
| particle_rain-tank (Damage 0.59) | all | — | silent | silent | the gate never opens |

**What this shows:**
- The rattle sits **47–60 dB under the note** in every case, including the spec's own scenario. Its level law (`damage·(level − threshold)·0.08·0.5` on a voice signal of order 0.1) keeps it there; on some presets the gate never opens at all. Decorrelating or filtering it is a change to a texture nobody can hear under the note.
- The subtraction isn't a clean isolation on chaotic exciters (Bow, the crash): the rattle enters the voice's peak tracking and governor, so the note itself diverges slightly between renders, which is why A1's measured correlation there is 0.86–0.91 rather than ≈ 0, and "today" on the snare reads 0.44. Where the note is stable (the hum), A1's correlation is 0.03, as built.
- The design's "Non-Goals" exclude the rattle's level law, so making the rattle audible would be a different change.


### After (A1)

Bow on a Tank, C4 velocity 100, Damage 6, Width 1.5, the rattle recorded inside the voice over 1 s after 0.5 s (gate open on all 48 000 samples):

| | L/R correlation | left RMS dB | right RMS dB |
|---|---|---|---|
| shared (old) | 1.0000 | −51.48 | −51.48 |
| independent (A1) | −0.0136 | −51.48 | −51.50 |

- Damage 0: stereo renders bit-identical to the shared rattle's for all 16 exciters (`undamaged_notes_are_bit_identical`).
- Mono path: render hashes at Damage 6 (16 exciters × Tank and Pipe, 1 s) identical to `a30e0af`.
- Presets, seeded on musl at the committed tries, base vs change: only 7 experimental presets move: `felt_mallet/tank` +0.23 dB of Output, `bow/taut_cable` +0.07 dB, the other five ≤ 0.01 dB. Rust Belt Kit (the only damaged kit) moves one pad 0.1 dB in a leveller that doesn't converge; kept as committed. Bank tests pass.
- Guide clips: WAVs rendered on base and change; 6 differ and were re-encoded: `params/damage/{min,mid,max}`, `kits/rust-belt-kit`, `params/macro_violence/max`, `recipes/rusted-bell/after`. (opusenc output isn't byte-deterministic, so a full regeneration would rewrite every file.)
- `no_alloc` passes (the second `Noise` lives in the voice from `new()`).
