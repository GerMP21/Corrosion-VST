# Design


## Context

`level_pad` starts at 0 dB and takes up to five steps, each adding the dB still missing. That assumes 1 dB of pad gain gives 1 dB of loudness. The pad feeds the shared post chain, which compresses, so it doesn't. Measured 2026-12-23, level against the target for a low tom at pad gains 0, 10, 20, 30, 40, 50 dB:

| Kit | 0 | 10 | 20 | 30 | 40 | 50 |
|---|---|---|---|---|---|---|
| Rust Belt | −12.0 | −5.9 | −1.2 | +1.2 | +3.0 | +4.6 |
| Pipe | −12.3 | −6.6 | −0.5 | +2.2 | +4.7 | +7.2 |
| Boiler Room | −4.0 | +1.0 | +6.0 | +10.5 | +12.5 | +13.0 |

- The curves measured rise all the way (one pad per kit, ten kits), but by as little as 0.05 dB per dB. Each step then covers a fraction of what is left, so five steps stop short: re-levelled pads end up to 2.6 dB under the target, all inside the ±6 dB floor, so nothing fails.
- Committed pads sit from −3.4 dB (Boiler Room's closed hat) to +2.0 dB (Pipe's kick) from the target.
- The leveller gives the same pads on gnu and musl: this isn't a platform problem.

## Goals / Non-Goals

**Goals:** a leveller that reaches its target and repeats; kits levelled by the tool again.

**Non-Goals:** the 204 non-kit presets (their Output comes after the chain, so one step is exact); how hard the pads drive the chain; the ±6 dB floor.

## Decisions

1. **Bracket and bisect.** Find the pad gain in −40…+60 dB where the louder of two ratios reaches 1: RMS over the target, and the full-velocity peak over the ceiling. Both rise with gain, so bisection always converges. Halve until the bracket is under 0.05 dB (11 halvings of 100 dB), then round to 0.1 dB as today. A secant step may speed it up, but only inside the bracket.
2. **A pad that can't reach the target** within the range takes the end of it and must still meet the floor.
3. **Check that the curve rises** for every pad before relying on it (task 1.1). If one doesn't, stop and ask.
4. **The maintainer hears the ten kits before and after.** Options: take the new levels (recommended: every pad where the bank says it should be), or keep today's levels and use the new leveller from the next change on. If kept, the seeder needs the "unchanged pads stay" rule of `make-preset-seeder-reproducible`.

## Risks / Trade-offs

- [Where the curve is flat, 1 dB of loudness costs over 10 dB of pad gain, which changes the pad's colour as well] → compare `drum_kits_have_drum_character` and the clips, and flag every pad that moves more than 6 dB of gain.
- [About twice as many renders per pad] → record the seeder's time before and after.

## Measurements

Before the change: see Context. After: filled in during apply.
