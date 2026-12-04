# Design: smooth-quality-switch-and-stereo-factory

## Context

Checked on `dev` (2026-11-26):
- **O9.** `PostProcessingChain::set_quality_mode` (`post_chain.rs:100`) calls `clipper.set_oversample_factor(mode.clipper_oversample_factor())` (factors 1/4/8/16, `post_chain.rs:27-30`). `set_oversample_factor` (`oversampled_clipper.rs:261-268`) clears every half-band state and the DC blocker (`clear_filters`, `:314-320`) when the number of stages changes. The parameters reach the chain once per block, so the switch lands on a block boundary.
- **O10.** `process_space` (`post_chain.rs:243-256`) feeds `FactoryReverb::process((left + right) * 0.5)` and returns `(wet, wet)`. `FactoryReverb` (`space.rs:53-170`) is four parallel combs (`COMB_DELAYS_48K`, 32–40 ms, mutually prime) into two all-passes, buffers sized for 192 kHz in `new()`. Spring is per channel, Echo stereo.
- The space-effects spec already asks that Spring give a mono tail from mono input; nothing pins the Factory tail as mono.

## Goals / Non-Goals

**Goals:** no click on a Quality change; a Factory room that is as wide as the other two, if the maintainer wants it, without changing its level or decay.

**Non-Goals:** Space mode switching (R1, `smooth-space-and-width`); Factory Size and the other delay-length zippers (O5, `glide-delay-length-controls`); held notes' mode counts on a Quality change (M14, `m14-quality-reaches-held-notes`).

## Decisions

### O9: crossfade between the old and new oversampling

Cascaded 2× stages keep their rates when a stage is added or removed: stage 0 always runs host→2×, stage 1 2×→4×, and so on. So the states of the stages both factors share are still valid; only an added stage starts cold, and a removed stage simply stops. Clearing everything throws away good state.

Plan:
1. **Measure first** (task 1.1): the largest output step at each switch, against the signal's own largest step. If no switch exceeds the signal's step (the cold stage's transient is tiny), take the fallback: keep the code, and say "switching Quality while a note rings can give a tiny click" in the Quality help and the Wiki.
2. **Otherwise, crossfade:** keep a second, preallocated set of half-band states. On a change, run the old configuration and the new one side by side for 3 ms (144 samples at 48 kHz, converted with `rate`), the new one starting from the old one's shared-stage states, and crossfade linearly (equal-gain: both paths carry the same correlated signal). Then drop the old one. At most one switch per block can be in flight; a switch during a crossfade restarts it from the current mix.

*Alternatives:* not clearing at all (an added stage's zero state still gives a small transient, and a removed stage's DC path changes level); a mute-and-fade (audible dip). Rejected.

### O10: a Freeverb-style stereo room (decide by ear)

Options for the maintainer, rendered as A/B clips in task 1.2 (`Chords → Cable Echo Pad` with Mode = Factory, a struck Pipe, and the default patch with Amount 0.5):
- **A (recommended):** a right-channel comb and all-pass set with delays offset by a small mutually prime spread (Freeverb uses 23 samples at 44.1 kHz; here about 1 ms, converted to the rate), fed by the same mono sum. Proven, cheap to reason about, keeps decay and level.
- **A′ (cheaper):** shared combs, a second pair of all-passes for the right channel. Half the memory, less decorrelation (the comb tails stay identical, so low frequencies stay mono).
- **B:** keep the mono room; document it in ARCHITECTURE, the Internals page and the Wiki's Space page as a choice.

The spec delta is written for A (and A′, which must pass the same correlation bound or it isn't chosen). Under B it becomes "the Factory room's left and right tails are identical, by design".

Level: the comb gains stay as they are and each channel averages its own four combs, so the RMS per channel stays close to the mono room's; the spec bounds it to 1 dB. The size-0 bypass (`size < 0.001 → 0`) stays.

## Risks / Trade-offs

- [Crossfade needs a second filter-state set] → preallocated in `new()`, sized for `MAX_FACTOR`; `no_alloc` covers a Quality switch.
- [The stereo room changes every Factory preset] → bank tests and reseed; guide clips regenerated; the maintainer listens before merge.
- [More CPU in Factory mode] → measure with `scripts/bench_ratios.py 5` (median of 5); the room is a small part of a voice-heavy patch.
- [Correlation bound too strict for A′] → the bound comes from what A measures; if A′ can't meet it, it isn't offered.

## Migration Plan

None: no parameters or formats change. Presets keep their values and sound wider under A.

## Measurements

### O9 before (task 1.1)

`changing_quality_does_not_click`: a 200 Hz sine at 0.9 of the ceiling through the post chain (BODY 0, Space off), Quality switched at 0.5 s; the largest sample-to-sample step in the 10 ms after the switch against the 10 ms before (0.0228 in every case):

| From \ to | Eco | Normal | High | Render |
|---|---|---|---|---|
| Eco | | 1.86× | 1.86× | 1.86× |
| Normal | 5.52× | | 6.06× | 6.06× |
| High | 6.03× | 6.57× | | 6.57× |
| Render | 6.30× | 6.84× | 6.84× | |

Every switch exceeds the 1.1× bound, so the tooltip fallback doesn't apply: the crossfade is built (group 2). From Eco the step is smaller (only cold stages start; nothing is cleared mid-signal).

### O10 options (task 1.2)

Impulse into the Factory room alone (Size 0.5, Clutter 0.3, Impedance 0.5): L/R correlation over 500 ms, mean wet RMS, 30 dB decay (Schroeder) per channel:

| Option | Correlation | Wet RMS | T30 left / right (48 kHz) | T30 at 44.1 / 96 / 192 kHz |
|---|---|---|---|---|
| Mono (today) | 1.000 | −55.79 dB | 0.617 / 0.617 s | 0.616, 0.617, 0.617 s |
| **A: own right combs and all-passes, delays +48 samples at 48 kHz** | **0.009** | −55.81 dB | 0.617 / 0.636 s (+3.1 %) | right 0.638, 0.636, 0.636 s |
| A′: shared combs, own right all-passes | 0.032 | −55.81 dB | 0.617 / 0.619 s | right 0.619 s at every rate |

Clips (Cable Echo Pad with Factory 0.4, a Hard Mallet Pipe and the default patch with Factory 0.5): whole-mix L/R correlation 0.94–0.96 for A (the dry signal is mono), 0.85–0.96 for A′; levels within 0.3 dB of today, except A′ on Cable Echo Pad (−0.8 dB). **Maintainer (2026-12-03): A.**


### O9 after (task 2.1)

The same test after the crossfade: every switch within 1.00–1.04× the step before it (Eco → any 1.00×; Normal → Render 1.04×; Render → Eco 1.03×), under the 1.1× bound. The fixed-quality renders of `tests/tidy_render_hash.rs` (Space Off, Spring and Echo at Quality 0, 1, 2, 3, 7; the damaged, Specialty and Drone notes) are bit-identical to the base commit; only Space = Factory moved (O10). `quality_changes_are_alloc_free` added to `tests/no_alloc.rs`.

*As built:* the fade length is 3 ms (`FACTOR_FADE_SECONDS`, 144 samples at 48 kHz, set with the rate); before the first sample a change still just clears the filters (so a preset's first configuration doesn't fade in); the two paths are mixed before the DC blocker, so its memory is kept rather than cleared; a change during a fade restarts the fade from the newest configuration (the design said "from the current mix"; restarting from the newest is simpler and the switch stayed within 1.04×). The fade advances once per frame, so the mono `process` path ends its fade too (`a_factor_change_fades_and_ends_on_the_mono_path`).

### O10 after (tasks 3.1–3.2)

*As built:* `FactoryReverb` holds two `RoomChannel`s (four combs and two all-passes each); the right one's delays are the left's plus `STEREO_SPREAD_48K` = 48 samples, scaled with the rate and Size like the rest, and both channels share Size's glide and the wet gain. Buffers for both are sized for the right channel's longest delay at 192 kHz in `new()`. `FactoryReverb::process` returns `(left, right)`. The left channel is the old mono room bit for bit: `static_settings_are_bit_identical` (stored hashes of the old room) passes on it.

- `the_factory_room_tail_is_stereo` (chain, impulse, Amount 1): the wet tails' correlation over 10–500 ms is under 0.5 (the room alone: 0.009; the old room returned `(wet, wet)`, correlation 1). *As built:* the window starts at 10 ms, after the dry impulse, which is mono and dominated the sum over 0–500 ms (0.734); the shortest comb answers after about 40 ms.
- `the_stereo_factory_room_keeps_level_and_decay`: mean wet RMS within 0.02 dB of the left (old) room, right T30 0.636 s against 0.617 s (+3.1 %).
- `the_stereo_factory_decay_holds_at_every_rate`: each channel's T30 at 44.1, 96 and 192 kHz within 0.4 % of 48 kHz.
- `factory_combs_stay_distinct_at_every_size` now checks all eight combs (left and right) are distinct at every size.

### CPU (task 3.3)

Base and change binaries run interleaved, five runs, median of the per-run ratios (change ÷ base; `scripts/bench_ratios.py`'s method, with the two builds instead of in-run twins, because the right channel is new work with no twin):

| Benchmark | Base | Change | Median ratio |
|---|---|---|---|
| `post_processing_chain` (Factory room) | 2.254 ms | 2.386 ms | 1.076 |
| `post_processing_chain_steady` | 2.200 ms | 2.273 ms | 1.032 |
| `post_processing_chain_body_zero` | 2.099 ms | 2.132 ms | 1.015 |
| `post_processing_chain_eco` | 0.510 ms | 0.568 ms | 1.113 |
| `plugin_output_path_sixteen_voices` | 29.960 ms | 29.694 ms | 0.996 |
| `plugin_output_path_sixteen_voices_render` | 61.937 ms | 62.591 ms | 1.013 |

The second channel of combs and all-passes costs about 0.13 ms per post-chain run (+7.6 %); in the plugin path, with 16 voices, it is within noise (0.996× / 1.013×). The Eco ratio (1.113, runs 1.057–1.322) is the noisiest; the Eco chain runs the same room.

### Bank (task 3.4)

`seed_presets` (gnu) run on the base commit and on the change; only the entries that differ between the two runs are taken (the seeder is platform-dependent, so the committed files carry values no gnu run reproduces).

- 51 presets re-levelled, all with Space Mode Factory: 6 Chords, 9 Drones, 1 Lead (Felt Plate Bell, Output 2.014 → 1.995), 35 experimental. Most moved under 0.5 dB of Output. The largest: `experimental/felt_mallet/chain` 13.33 → 9.262 (−3.2 dB), `experimental/metal_chain/tank` 0.7211 → 0.3471 (−6.4 dB; it was +6.4 dB over the target, outside the ±6 dB floor, before the reseed), `experimental/drumstick/plate` 11.61 → 9.485 (−1.8 dB), `experimental/hard_mallet/tank` 1.514 → 2.154 (+3.1 dB).
- *As built:* `experimental/felt_mallet/pipe` came out re-drawn (try 1) in the change's run, but its try 0 measures the same in both trees (Output 2.796, instability 2.01076 dB, over the 2 dB bound in both): the re-draw isn't this change's, so its committed entry (try 0, 2.252) is kept.
- *As built (maintainer):* Boiler Room Kit's pad levels are kept. The seeder moved its hats by up to +12.3 dB (pad 42: 16.3 → 28.6 dB; 44 +5.4, 46 +2.9, 51 +2.0 dB), but at the current levels the stereo room moves those pads' RMS by −0.17, +0.66, −0.29 and −0.18 dB. The pad leveller's five correction steps don't converge through the compressing chain (+12.3 dB of pad gain on pad 42 gives +3.7 dB of RMS), so a small change jumps far. Every pad still meets the floor.
- The bank tests (`presets::factory::tests`, 24) pass, `generated_bank_equals_the_files_on_disk` included.

### Guide clips (task 3.5)

All 511 clips rendered in both trees: 27 differ and were re-encoded. They are the 12 Factory parameter clips (Factory Size, Machinery Clutter, Wall Impedance, Space Amount; Amount 0's clip glides from the default amount over the first 20 ms, so it carries a short room too), the presets and kit with a Factory room (4 exciter, 2 object, Boiler Room Kit), 7 recipe clips and the Chords home demo. `npm run check -- --complete` passes.
