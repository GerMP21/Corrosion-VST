# Design: tidy-review-nits

## Context

Each item was re-checked on `dev` (2026-11-26); the review's line numbers still hold:

| Item | Where | Confirmed |
|---|---|---|
| O8 | `src/lib.rs:1077-1092` | Literal `match` arms 0..3 for `space_mode` (fallback Off) and `quality_mode` (fallback Normal). `SpaceMode` is in `space.rs:7`, `PostQualityMode` in `post_chain.rs:16`; the params enums already have `from_int` (`params.rs:907`, `:1222`, …). |
| N1 | `src/dsp/resonators/core.rs:1753-1763` | Nine arms, all `mode_sum`. |
| N2 | `core.rs:1238-1243` | `rebuild_in_place` writes `SizeScale::default()`, `RustAmount::default()`, … The only readers are tests that pin the defaults (`src/dsp/tests.rs:450-451`, `:497`, `:576`). `src/offline/mod.rs` reads `rust_amount` of a spec or artifact, not of the resonator. |
| N3 | `src/dsp/interaction.rs:109` | `pub fn calculate_mode_coefficients` allocates a `Vec`; one caller, a test at `:268`. P3.1 comments at `:17-21`, `:125-127`, `:214-216`. |
| N4 | `src/voice/mod.rs:1891-1893`, `:1943-1944` | Wrapper ignores `_width`; the comment talks about a `0` branch that no longer exists. |
| N5 | `voice/mod.rs:1203`, `:1213`, `:1224` | `Voice::set_rate` (`:1606-1625`) already calls `set_sample_rate` on all three when the rate changes; each exciter's `set_sample_rate` only stores the rate (e.g. `wire_brush.rs:83`). |
| N7 | `src/dsp/envelopes/mod.rs:5-11`, `:260`; `voice/mod.rs:957` | Doc split by `#[derive]`; `let dt = 1.0 / self.sample_rate;` per sample; `self.mseg.set_sample_rate(self.sample_rate)` per sample. The note-on path builds a fresh `MSEG` and sets its rate once (`voice/mod.rs:842-843`), which is the call to keep. |
| N8 | `src/lib.rs:1385-1386` | `URL` and `EMAIL` are `""`. Internals `Plugin-Lifecycle.md:44` and `:225` describe them as empty. |
| N10 | `hrtf_spread.rs:109`, `fem_body.rs:104` and `:112`, `lorenz_drive.rs:183`, `:190`, the filter's stage saturators | Clamps exist and are undocumented in ARCHITECTURE. |

## Goals / Non-Goals

**Goals:** readable code with no dead branches or misleading state; per-sample work only where it must be; the vendor URL set; the clamps written down. Every audio item bit-identical.

**Non-Goals:** removing or changing any clamp (N10 is documentation only); the file splits (O6) and the mono/stereo merge (O7); N6, N9, N11 (other changes).

## Decisions

1. **O8 as `from_int` on the DSP enums**, matching `Object::from_int` and the params enums, rather than `From<i32>`: the codebase already uses `from_int`, and an inherent function can document its fallback. The fallbacks stay exactly as they are (Off, Normal) so hosts sending out-of-range values behave as today. Unit tests pin every value and the fallback.
2. **N2: drop the fields** if, after the change, nothing but the three tests reads them. Storing the real values would add six writes per note-on for state no code uses. The tests that pinned the defaults are rewritten to check what matters (the bank), or removed if they only checked the fields. If a reader turns up during implementation, store the real values instead and note it *As built*.
3. **N7: cache `dt` in `MSEG::set_sample_rate`.** `1.0 / sample_rate` computed once gives the same `f32` as computing it every sample, so the envelope is bit-identical. The note-on path already sets the fresh MSEG's rate (`voice/mod.rs:843`); a rate change during a held note is handled by also calling `mseg.set_sample_rate` from `Voice::set_rate`'s rate-changed branch, not per sample.
4. **N8: `URL = "https://corrosion-vst.org/"`.** The site's only domain is `corrosion-vst.org` (CLAUDE.md). `EMAIL` is a maintainer decision: leave it empty (hosts show nothing, as today) or set a project address the maintainer gives. This design does not invent one; the default is empty.
5. **Proof of bit-identity:** `tests/tidy_render_hash.rs` (`print_tidy_render_hashes`, ignored) already renders damaged stereo friction and hit notes; extend it with a Specialty exciter, a Drone note (friction MSEG) and the post chain with Space on, then compare its hashes and `print_48k_exciter_render_hashes` (`src/voice/mod.rs:2949`) against a clean worktree of the base commit, gnu target.

## Risks / Trade-offs

- [A "tidy" item changes rounding (for example N7 reorders arithmetic)] → the hash comparison catches it; any item that can't be made bit-identical is dropped from this change and reported, not merged with a sound change.
- [Conflicts with `split-largest-source-files` / `merge-mono-stereo-render-paths`, which move the same code] → apply these changes one at a time; whichever lands second rebases. Prefer landing this one first: it is smaller.
- [A host caches vendor metadata] → harmless; the URL shows after a rescan.

## Migration Plan

None: no parameter, preset or project format changes.

## Measurements

Render hashes (FNV-1a over the stereo frames, 48 kHz, release, `x86_64-unknown-linux-gnu`), base commit vs the final tree. Before: `print_tidy_render_hashes` (extended first, task 1.1) and `print_48k_exciter_render_hashes` run on the base commit's code with the extended test file; after: the same on the finished change.

| Scenario | Base | Final |
|---|---|---|
| Damaged stereo notes: bow / hand strike / hard mallet | `13ac737051f197f7` / `d3bc23131499e3bd` / `eac413ddf848d891` | identical |
| Specialty, held then released: pneumatic jet / electromagnetic hum / particle rain | `c75bef80ca4726fb` / `ec9debbdeb5622a6` / `52f46c977523faf6` | identical |
| Drone (looping MSEG): bow / stiff point | `b0bea02b62db1b65` / `be7e303172f8ec7d` | identical |
| Space 0–4 × Quality 0, 1, 2, 3, 7 (hard mallet, Space Amount 0.6, Spread Width 0.7): 25 renders | e.g. Off/Eco `6162480cd240f60b`, Factory/Normal `a7287a19174cbbc3`, Spring/High `26a7d04ce75b5a6a`, Echo/Render `7bcd866950907c7b` | all 25 identical |
| The 16 exciters (`print_48k_exciter_render_hashes`) | e.g. exciter 1 `b22e142694c29f9c`, 2 `5f2fd9cfe80cf8b3`, 3 `a79576a0c51b3b5e` | all 16 identical |

49 of 49 hashes identical. Space 4 renders as Space 3 (the host parameter clamps it to Echo before `from_int` sees it); Quality 7 renders as Quality 1 (Normal, the fallback).

**As built:**
- **N2:** nothing but the three tests read the fields, so they are dropped, from `from_profile` too (which stored the real values, unlike `rebuild_in_place`). The tests now compare the bank (each mode's frequency, decay and gain) with `with_profile_and_size(profile, SizeScale::default())`.
- **N7:** the MSEG's `sample_rate` field is replaced by the cached `dt` (nothing else read it). `mseg_times_its_stages_in_seconds_at_96_khz` checks Onset + Attack + Hold + Decay = 70 ms within 0.25 ms at 48 and 96 kHz (3356 and 6718 samples). A "96 kHz is twice 48 kHz within 2 samples" bound was tried and dropped: each stage boundary rounds to a sample, 6 samples apart in all. It is a guard, not a red test: the old code timed stages in seconds too.
- **N8:** the maintainer chose `EMAIL = "g.martinez@synaptech-solutions.com"` (2026-12-02). Only VST3 shows it (factory info); CLAP has no email field. `CLAP_MANUAL_URL` and `CLAP_SUPPORT_URL` stay `None`: not in the finding.
- **N10:** the Internals pages already listed every clamp with the right value (Post-Chain's Traps called them guards); this change adds the "guard, not the diode stage" framing to Body, Spread and Space and to Filter and Drive, and a "Safety clamps" row to ARCHITECTURE's post-chain table. The HRTF clamp is at `hrtf_spread.rs:154` and `:318` now (mono and stereo paths), not `:109`.
- **N4:** the stale comment now reads "The velocity-scaled high-pass boost, as in the mono path."

