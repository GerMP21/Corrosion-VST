# Design

## Context

See proposal.md for why. Checked on `dev` (2026-11-26):
- `src/lib.rs:713-720` (`note_setup`): in Drone mode, `controls.loop_mode = 1` (Forward), start 3, end 4, overriding the preset. Comment: "so friction voices ring indefinitely" (they would anyway: Sustain holds while the gate is held). The Internals page (`docs/internals/Envelopes-and-Modulation.md`, "Drone mode") gives the real reason: without the loop a held friction note pushes almost constantly and the object sits nearly still.
- `src/dsp/envelopes/mod.rs:344-366` (`advance_stage`): with the gate held, Decay hands over to Sustain, which is the loop end, so the stage becomes Decay again with `stage_time = 0`.
- `src/dsp/envelopes/mod.rs:305-313`: Decay's start level is `l_peak`, Attack's is `l_onset`; the per-sample level is `start + (target − start)·curve(progress)`. So the restart is a one-sample jump from `l_sustain` to `l_peak`.
- `src/dsp/envelopes/mod.rs:372-381`: PingPong currently loops 3 → 4 too, so it steps the same way (`mseg-pingpong-loop` reworks it).
- The user Wiki presents the pulse as a feature (`note-modes/drone.mdx`: "the drone pulses at the Decay's rate"; `exciters/envelopes.mdx`: "a looping grinder is half a groove already").

## Goals / Non-Goals

**Goals:**
- The maintainer hears the options and picks one; the chosen one is implemented with tests and docs.
- Under A/A′: no step in the force envelope at a loop restart; the pulse's rate and depth stay.

**Non-Goals:**
- PingPong's region and direction (`mseg-pingpong-loop`).
- Release Snap (`add-release-snap`), Env Amount at 0 (`env-amount-flat-envelope`).

## Decisions

1. **Decide by ear first (task group 1).** Render 8 s clips, through the full post chain, of `drones/grinding_beam`, `drones/bowed_beam_drone`, `drones/chain_drag_drone` and one Tonal preset with a Forward loop, under: current, A at 2, 5 and 10 ms, and C. Put them in the session's scratchpad with a short table (peak-to-sustain distance, pulse period, the largest force step), and ask the maintainer to choose the option and the glide time. Implementation waits for that answer.
2. **Option A (recommended): a restart glide in the MSEG.** When `advance_stage` restarts the loop, the MSEG enters a `glide` sub-state: for `glide_samples` it ramps linearly from the current level to the restart stage's start level, then runs the stage from `stage_time = 0` as today. `glide_samples` is computed from the chosen time with the sample-rate rule (a duration, so the same in seconds at every rate). The glide adds its length to the loop period (5 ms on a 300 ms Decay is under 2 %).
   - *Alternative:* start the restarted stage from the current level (the review's "smooth sawtooth"). For the default Decay → Sustain loop that makes Decay run from sustain to sustain: a flat line, no pulse at all. Rejected.
   - *Alternative:* restart Attack instead of Decay in Drone (loop 1 → 4). Uses the Attack time as the rise, which couples the pulse's shape to the note's attack. Rendered only if the maintainer asks.
   - Linear glide: simplest and has no step; a raised-cosine glide is a one-line change if the maintainer hears a corner.
3. **Why all loops, not just Drone.** The step comes from `advance_stage`, not from Drone: a user's Forward loop clicks the same way. One rule is easier to explain in the Wiki. A′ (Drone only) is the fallback if the maintainer wants the hard edge kept for user loops as a rhythmic effect.
4. **Spec delta per option.**
   - A: as written in `specs/mseg-envelope/spec.md` (MODIFIED loop requirement, ADDED "A loop restart has no step").
   - A′: no MODIFIED; the ADDED requirement is renamed "Drone's loop restart has no step" and scoped to Drone mode; the loop requirement's "identical output" scenario stays.
   - C: the ADDED requirement becomes "Drone mode keeps the MSEG's own loop settings" (a held Drone friction note with Loop Off holds Sustain); no MODIFIED; `drone_mode_forces_mseg_loop_on` is replaced by its inverse.
   - D: the delta is dropped and `.openspec.yaml` gets `skip_specs: true`; only docs change.
   The delta file is rewritten to the chosen option before implementation (task 1.3).
5. **Golden fixture.** `loop_output_matches_golden` pins the Decay → Sustain loop. Under A it is regenerated once, with the reason in its doc comment, after the new tests pass.

## Risks / Trade-offs

- [The glide softens the attack of fast rhythmic loops] → the clips include 2 ms; A′ keeps the hard edge for user loops if wanted.
- [Many presets move (Drone and looping Tonal)] → bank tests and reseed; record the level and character changes in Measurements.
- [Ordering with `mseg-pingpong-loop`] → whichever lands second applies the glide to PingPong's turnarounds (noted in both).

## Migration Plan

None: no parameter changes meaning, so saved state loads as before; the sound of looped notes changes. Not BREAKING.

## Open Questions

- The glide time within 2–20 ms (picked by ear in task 1.2; the spec allows the whole range).

## Measurements

### A/B renders (2026-12-05)

`render_drone_loop_ab` (ignored, `src/lib.rs`, in progress): each preset through `note_setup` and the full post chain, C3 held 7 s at velocity 100, 8 s at 48 kHz. The envelope columns are read from the voice's own MSEG rebuilt from the same controls (force level, before Env Amount). Pulse period: mean spacing of upward midpoint crossings while held. Clips in `clips/` (Opus 48 kbps).

| clip | option | largest env step | env range (held) | pulse period s | out RMS dBFS |
|---|---|---|---|---|---|
| drones-grinding_beam | today | 0.2234 | 0.223 | 0.305 | -17.5 |
| drones-grinding_beam | A-2ms | 0.0023 | 0.223 | 0.307 | -17.5 |
| drones-grinding_beam | A-5ms | 0.0009 | 0.223 | 0.310 | -17.5 |
| drones-grinding_beam | A-10ms | 0.0005 | 0.223 | 0.315 | -17.5 |
| drones-grinding_beam | C-no-forced-loop | 0.0000 | 0.000 | 0.000 | -17.8 |
| drones-bowed_beam_drone | today | 0.2234 | 0.223 | 0.305 | -16.5 |
| drones-bowed_beam_drone | A-2ms | 0.0023 | 0.223 | 0.307 | -17.1 |
| drones-bowed_beam_drone | A-5ms | 0.0009 | 0.223 | 0.310 | -17.2 |
| drones-bowed_beam_drone | A-10ms | 0.0005 | 0.223 | 0.315 | -20.5 |
| drones-bowed_beam_drone | C-no-forced-loop | 0.0000 | 0.000 | 0.000 | -29.5 |
| drones-chain_drag_drone | today | 0.2234 | 0.223 | 0.305 | -12.4 |
| drones-chain_drag_drone | A-2ms | 0.0023 | 0.223 | 0.307 | -12.9 |
| drones-chain_drag_drone | A-5ms | 0.0009 | 0.223 | 0.310 | -19.1 |
| drones-chain_drag_drone | A-10ms | 0.0005 | 0.223 | 0.315 | -22.1 |
| drones-chain_drag_drone | C-no-forced-loop | 0.2234 | 0.223 | 0.305 | -12.4 |
| experimental-bow-plate | today | 0.0121 | 0.012 | 1.499 | -24.5 |
| experimental-bow-plate | A-2ms | 0.0001 | 0.012 | 1.501 | -24.6 |
| experimental-bow-plate | A-5ms | 0.0001 | 0.012 | 1.504 | -24.6 |
| experimental-bow-plate | A-10ms | 0.0000 | 0.012 | 1.509 | -24.6 |

- The step today is 0.223 in the drones (peak to sustain, one sample); every glide length removes it (≤ 0.0023 at 2 ms). The glide adds its length to the period (0.305 → 0.307 / 0.310 / 0.315 s).
- **Longer glides change the friction drones' level:** Bowed Beam Drone −0.6 / −0.7 / −4.0 dB and Chain Drag Drone −0.5 / −6.7 / −9.7 dB at 2 / 5 / 10 ms. The kick of the step is what re-grips the friction loop each pulse; a softer restart lets the bow or drag settle. Grinding Beam (a grinder) is unchanged at every length. The reseed would take the level back, but the character of those two drones moves at 5 ms and above.
- C (no forced loop): Grinding Beam loses its pulse (flat Sustain, −0.3 dB); Bowed Beam Drone drops to −29.5 dB (the bow sits nearly still, as the Internals page says); Chain Drag Drone is identical, because the preset loops itself.
- A Tonal Forward loop (`experimental/bow/plate`, step 0.012) loses its step at every length, −0.1 dB.

