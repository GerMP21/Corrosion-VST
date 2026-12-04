# Design

## Context

See proposal.md for why. The specialty ADSR lives as plain fields on `Voice` (`adsr_phase`, `adsr_level`, `adsr_attack`, `adsr_decay`, `adsr_sustain`, `adsr_release`) and advances once per sample in `Voice::process_force_envelope`.

Checked on `dev` (2026-11-26); the review's line numbers have moved by a few lines:
- `src/voice/mod.rs:940-945`: the `Sustain` arm re-checks `!self.active` and moves to Release. `note_off` (`src/voice/mod.rs:1476-1479`) sets `active = false` and calls `release_force_envelope` (`:963-979`), which already moves Attack, Decay and Sustain to Release. The only other writer of `active = false` is `reset` (`:1537`), which also sets the phase to Idle. So the branch is unreachable (N6).
- `src/voice/mod.rs:946-952`: `release_rate = adsr_sustain / adsr_release.max(dt)`; at Sustain 0 the rate is 0 and the level never falls (C1).
- The voice stops rendering only when the ADSR is Idle (`src/voice/mod.rs:1739-1744`), so a stalled Release keeps the voice alive.

The friction MSEG already solved this: `MSEG::release` stores `release_level` (`src/dsp/envelopes/mod.rs:236-240`) and Release ramps from it.

## Goals / Non-Goals

**Goals:**
- Every released specialty note reaches silence in Env Release from its note-off level.
- Notes released in Sustain stay bit-identical.

**Non-Goals:**
- Curves for the ADSR (it stays linear).
- Gesture Modifiers on the ADSR (`scope-gesture-modifiers`).
- Changing the Hit AR or the MSEG.

## Decisions

1. **Store the level at note-off.** `release_force_envelope` copies `adsr_level` into a new `adsr_release_from: f32` when it moves the ADSR to Release. The Release arm uses `release_rate = adsr_release_from / adsr_release.max(dt)`. A note released in Sustain has `adsr_level == adsr_sustain`, so the rate is the same `f32` value as today and the output is bit-identical.
   - *Alternative:* store a precomputed rate. Same cost, but keeping the level mirrors the MSEG's `release_level` and is easier to read in a debugger.
   - *Alternative:* compute the slope from `max(level, sustain)`. Still stalls when both are 0 (released at the very start of Attack); rejected.
2. **The level at note-off is the Sustain level in the Sustain phase.** In Sustain `adsr_level` is already `adsr_sustain` (Decay clamps to it), so `adsr_release_from = adsr_level` covers all three phases with one line.
3. **Release from level 0 ends at once.** If the level at note-off is 0 (released on the first sample, or Sustain 0 after the Decay ended), the Release arm goes Idle on its first sample. That's what happens today in the second case; the first case used to stall when Sustain was 0.
4. **Remove the `!self.active` check in the Sustain arm (N6)** in the same edit; the Sustain arm just returns `adsr_sustain`. Proven unreachable above; a test that releases a note in Sustain and checks the phase is Release on the next sample guards it.
5. **Spec as a new capability, `specialty-envelope`.** No existing spec covers the ADSR (`mseg-envelope` is the friction MSEG). `scope-gesture-modifiers` and `env-amount-flat-envelope` may add requirements here later.

## Risks / Trade-offs

- [Presets whose notes are released during Decay above a low Sustain now release faster] → the bank tests and `curated_measurements_table` show it; only `percussion/chain_snap` has Sustain 0 among the 44 top-level specialty presets, and it is a Tension Snap (one snap per note). Record the before/after table in Measurements.
- [Tension Snap's single snap may already be over at note-off] → then nothing changes for it; the measurement says so.
- [Drum-kit pads on specialty exciters] → `PAD_LEVELS` are levelled on the held pad; the bank's kit checks run in CI.

## Migration Plan

None: no parameter changes meaning, so presets and projects load as before; only the release of some notes changes. Not BREAKING.

## Measurements

Measured on 2026-11-30 (gnu, x86_64), before = clean worktree of `dev` at `e7dd3fd`, after = this change.

**The review's stuck-note table** (`sustain_zero_notes_end_after_release`: `VoiceManager`, Pipe C4, Env Attack 0.05 s, Decay 0.3 s, Sustain 0, Release 0.5 s; output RMS 19–20 s after note-off):

| Exciter | Held | Before: RMS, voices sounding | After |
|---|---|---|---|
| 13 Pneumatic Jet | 0.1 s (in Decay) | 0.1467, 1 | 0, 0 |
| 14 Electromagnetic Hum | 0.1 s | 0.1764, 1 | 0, 0 |
| 16 Particle Rain | 0.1 s | 0.1427, 1 | 0, 0 |
| 13 / 14 / 16 | 1 s (Decay done) | 0, 0 | 0, 0 |

The review measured about half these RMS values (0.07–0.09); the voice's levels have moved since (re-levelling, the DC blocker), not the bug.

**Release from above a low Sustain** (`release_from_above_a_low_sustain_lasts_the_release_time`, Sustain 0.1, released at 0.1 s): silent 4.245 s after note-off before (Release · level ÷ Sustain), 0.5 s after (Release).

**Notes released in Sustain are bit-identical:**
- `print_48k_exciter_render_hashes` (all 16 exciters, Pipe C4, default controls: Sustain 0.7, held 1 s, released 1 s): the 16 hashes are identical before and after.
- `a_note_released_in_sustain_is_bit_identical` compares the envelope sample by sample against a copy of the old ADSR, for the four specialty exciters; it is portable across libm (no transcendental functions), so it runs in CI where render hashes can't.

**Factory bank:**
- `curated_measurements_table`: the 72 rows are identical before and after, `percussion/chain_snap` included (`| percussion | Chain Snap | 1.154 | 0.1127 | 273 | 0.75 | 0 | … | yes |`). The table measures notes held past their Decay; at Sustain 0 the level there is 0, so the release starts from 0 either way.
- Bank tests (`presets::factory::tests`) pass.
- `seed_presets` (release, `--no-default-features`): the bank and `levels.rs` it writes are identical with and without the fix, so nothing to commit. *As built:* on this container (gnu libm) the seeder rewrites 141 files of the committed bank by third-decimal level differences (e.g. `output` 3.942 → 3.941), the same with the clean worktree; that is the seeder's platform dependence, not this change, and the files were left as committed (`generated_bank_equals_the_files_on_disk` passes).

**Drum kits: the audible fix.** Every pad has Sustain 0 and Decay 0.3 (`drums.rs`), and three pads use a specialty exciter: the Clockwork Kit clap and the Junk Percussion Kit side stick (Tension Snap), and the Junk Percussion Kit snare (Particle Rain). A drum hit shorter than Attack + Decay is exactly C1. Throwaway probe (not committed) approximating the Junk Kit snare (Particle Rain on a Plate, Flow Rate 2.5, Rust 1, through `VoiceManager`), RMS 19–20 s after note-off:

| Held | Before | After |
|---|---|---|
| 0.05 s | 0.1614, 1 voice sounding | 0, 0 |
| 0.1 s | 0.1386, 1 | 0, 0 |
| 0.2 s | 0.0888, 1 | 0, 0 |
| 0.5 s | 0, 0 | 0, 0 |

So a drum pattern on that snare used to pile up voices that rained forever, until stolen. `PAD_LEVELS` are measured on the held pad, so they don't move.

**Wiki clips** (not in the tasks; added because two clips played the bug). Rendering all 511 clips with and without the fix (gnu, the platform the committed clips come from: the committed manifest matches the "before" render exactly) differs in four:
- `kits/junk-percussion-kit`: the kit clip holds each pad 0.125 s, so its Particle Rain snare rained to the end of the clip; its set gain rises from −8.7 to −4.8 dB now that the stuck rain no longer fills its RMS. The Clockwork Kit clip is identical (its Tension Snap has already snapped when the level would have stalled).
- `params/env_decay/max` and `mid`: released at 2 s while still in Decay above Sustain, so they release in Release instead of `Release · level / Sustain`; `min` changes only through the set's shared gain (rounding).

Only these four were re-encoded (opusenc, 48 kbps) and their manifest rows updated, with `generator_commit` set to the base commit as the script does; regenerating all would rewrite every `.opus` (opusenc picks a random stream serial). The clip plan's fingerprint is unchanged.

**Test setup note.** `triggered()` in the new tests sets `active = true` before triggering the ADSR, as `note_on` does: on a bare `Voice` the old Sustain arm's `!self.active` check released the note as soon as it reached Sustain, which made the first run of the bit-identity test fail for the wrong reason.

**As built (1.3):** the bit-identity test compares against an in-test copy of the old ADSR rather than a stored render or a switch on `Voice`, so it needs no extra field and stays valid on musl; the stored-render check was done once by the render hashes above.
