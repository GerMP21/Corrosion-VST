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

2026-12-23, release build on gnu, 48 kHz.

**Sweep** (`print_pad_level_sweep`: 120 pads, −40 to +60 dB in 5 dB steps, 59 s). Loudness and full-velocity peak rise everywhere, except two falls of 0.03 and 0.04 dB in the peak of Boiler Room's 36 and 41 at +60 and +55 dB, 40 dB above where those pads cross the target. The bisection only needs a pad that is under the target to stay under it at every lower gain, which holds for all 120. Around the target 1 dB of gain gives as little as 0.19 dB of loudness. The full-velocity peak never binds; loudness decides every pad. Sheet Storm's 42 and 44 stay under the target at +60 dB (by 0.42 and 0.16 dB).

**Leveller.** The two tests' pads: the old leveller left Rust Belt's 41 (from 0 dB) 0.78 dB short; now within 0.2 dB, and equal from +24.7, 0 and +40 dB. All 120 pads take 28 s on 4 cores.

**Re-levelling the kits** (prototype, not committed). 114 of 120 pads move; five by more than 6 dB of gain (the closed hats of Boiler Room, Pipe and Junk Percussion, Sheet Storm's 44, Scrapyard's 49). Loudness alone against the target:

| Kit | Pad gain change | Pad loudness, now | Pad loudness, re-levelled |
|---|---|---|---|
| Boiler Room Kit | -2.3 to +7.0 dB | -3.42 to +1.27 dB | -0.03 to +0.04 dB |
| Clockwork Kit | -5.5 to +2.6 dB | -1.34 to +1.60 dB | -0.03 to +0.02 dB |
| Foundry Kit | -2.5 to +5.1 dB | -1.70 to +1.28 dB | -0.04 to +0.03 dB |
| Junk Percussion Kit | -2.0 to +6.4 dB | -3.17 to +1.03 dB | -0.02 to +0.05 dB |
| Pipe Kit | -3.0 to +6.4 dB | -1.84 to +1.99 dB | -0.03 to +0.01 dB |
| Rail Yard Kit | -1.5 to +6.0 dB | -1.75 to +0.92 dB | -0.06 to +0.01 dB |
| Rust Belt Kit | -4.7 to +5.0 dB | -1.41 to +0.92 dB | -0.03 to +0.02 dB |
| Scrapyard Kit | -2.6 to +6.4 dB | -1.58 to +1.14 dB | -0.04 to +0.02 dB |
| Sheet Storm Kit | -1.4 to +6.8 dB | -2.15 to +0.74 dB | -0.42 to +0.05 dB |
| Wire Kit | -2.7 to +3.8 dB | -1.28 to +1.52 dB | -0.04 to +0.02 dB |

The median pad moves 0.52 dB in loudness, 34 move more than 1 dB and 2 more than 3 dB. Only Sheet Storm's closed hat (42) stays outside 0.2 dB, at the end of the range. With the new levels every pad meets the floor, but `drum_kits_have_drum_character` fails on one: Rail Yard's closed hat (+46.1 → +52.1 dB) takes 1.05 s to fall 30 dB, over the test's 1.0 s, because the louder pad is compressed for longer. Its Damping is 0.95; re-levelled at 0.97 it takes 1.00 s and at 1.0, 0.95 s, with the same centroid (2616 Hz). **Proposed:** Damping 1.0 on that pad (the clip still has 0.95).

**Clips** (`clips/<kit>.opus`): two bars, then the 12 pads one by one; the committed levels, a pause, then the new ones.

| Kit | Key | Gain now (dB) | Re-levelled (dB) | Change | Loudness change (dB) |
|---|---|---|---|---|---|
| Boiler Room Kit | 36 | +19.8 | +18.1 | -1.7 | -0.80 |
| Boiler Room Kit | 37 | -2.2 | -4.2 | -2.0 | -0.85 |
| Boiler Room Kit | 38 | +18.3 | +17.1 | -1.2 | -0.79 |
| Boiler Room Kit | 39 | +19.8 | +19.6 | -0.2 | -0.13 |
| Boiler Room Kit | 41 | +10.4 | +8.1 | -2.3 | -1.29 |
| Boiler Room Kit | 42 | +15.5 | +22.5 | +7.0 | +3.42 |
| Boiler Room Kit | 44 | +14.9 | +17.5 | +2.6 | +1.47 |
| Boiler Room Kit | 45 | +12.4 | +10.1 | -2.3 | -1.15 |
| Boiler Room Kit | 46 | +13.9 | +13.7 | -0.2 | -0.12 |
| Boiler Room Kit | 48 | +14.2 | +12.6 | -1.6 | -0.79 |
| Boiler Room Kit | 49 | +47.1 | +52.8 | +5.7 | +1.70 |
| Boiler Room Kit | 51 | +34.0 | +34.6 | +0.6 | +0.44 |
| Clockwork Kit | 36 | +30.5 | +29.2 | -1.3 | -0.83 |
| Clockwork Kit | 37 | +4.7 | +4.9 | +0.2 | +0.11 |
| Clockwork Kit | 38 | +21.8 | +19.8 | -2.0 | -0.98 |
| Clockwork Kit | 39 | +27.1 | +29.6 | +2.5 | +1.25 |
| Clockwork Kit | 41 | +32.1 | +32.5 | +0.4 | +0.14 |
| Clockwork Kit | 42 | +47.8 | +46.0 | -1.8 | -0.52 |
| Clockwork Kit | 44 | +45.9 | +40.4 | -5.5 | -1.59 |
| Clockwork Kit | 45 | +33.9 | +33.4 | -0.5 | -0.16 |
| Clockwork Kit | 46 | +42.1 | +39.4 | -2.7 | -1.38 |
| Clockwork Kit | 48 | +35.0 | +34.1 | -0.9 | -0.29 |
| Clockwork Kit | 49 | +16.8 | +16.9 | +0.1 | +0.08 |
| Clockwork Kit | 51 | +41.2 | +43.8 | +2.6 | +1.36 |
| Foundry Kit | 36 | +20.1 | +18.4 | -1.7 | -0.55 |
| Foundry Kit | 37 | +24.1 | +23.9 | -0.2 | -0.13 |
| Foundry Kit | 38 | +17.1 | +16.7 | -0.4 | -0.28 |
| Foundry Kit | 39 | +11.3 | +11.3 | +0.0 | +0.00 |
| Foundry Kit | 41 | +11.7 | +9.2 | -2.5 | -1.30 |
| Foundry Kit | 42 | +21.7 | +22.0 | +0.3 | +0.16 |
| Foundry Kit | 44 | +21.5 | +20.5 | -1.0 | -0.52 |
| Foundry Kit | 45 | +14.1 | +12.5 | -1.6 | -0.79 |
| Foundry Kit | 46 | +18.3 | +16.8 | -1.5 | -0.86 |
| Foundry Kit | 48 | +15.6 | +13.9 | -1.7 | -0.78 |
| Foundry Kit | 49 | +47.4 | +52.5 | +5.1 | +1.71 |
| Foundry Kit | 51 | +34.6 | +34.6 | +0.0 | +0.00 |
| Junk Percussion Kit | 36 | +19.4 | +17.4 | -2.0 | -1.04 |
| Junk Percussion Kit | 37 | +37.5 | +39.9 | +2.4 | +1.16 |
| Junk Percussion Kit | 38 | +29.3 | +30.0 | +0.7 | +0.54 |
| Junk Percussion Kit | 39 | +26.9 | +27.5 | +0.6 | +0.44 |
| Junk Percussion Kit | 41 | +32.0 | +32.1 | +0.1 | +0.04 |
| Junk Percussion Kit | 42 | +16.3 | +22.7 | +6.4 | +3.19 |
| Junk Percussion Kit | 44 | +16.1 | +20.1 | +4.0 | +2.02 |
| Junk Percussion Kit | 45 | +33.8 | +33.1 | -0.7 | -0.23 |
| Junk Percussion Kit | 46 | +15.2 | +14.5 | -0.7 | -0.37 |
| Junk Percussion Kit | 48 | +34.7 | +33.8 | -0.9 | -0.30 |
| Junk Percussion Kit | 49 | +16.7 | +16.8 | +0.1 | +0.08 |
| Junk Percussion Kit | 51 | +10.1 | +10.3 | +0.2 | +0.19 |
| Pipe Kit | 36 | +11.3 | +8.3 | -3.0 | -1.98 |
| Pipe Kit | 37 | +13.8 | +13.7 | -0.1 | -0.08 |
| Pipe Kit | 38 | +9.1 | +8.1 | -1.0 | -0.64 |
| Pipe Kit | 39 | +17.8 | +17.6 | -0.2 | -0.13 |
| Pipe Kit | 41 | +22.3 | +21.5 | -0.8 | -0.23 |
| Pipe Kit | 42 | +47.5 | +53.9 | +6.4 | +1.84 |
| Pipe Kit | 44 | +46.7 | +52.7 | +6.0 | +1.77 |
| Pipe Kit | 45 | +24.5 | +24.9 | +0.4 | +0.12 |
| Pipe Kit | 46 | +24.8 | +24.7 | -0.1 | -0.09 |
| Pipe Kit | 48 | +26.3 | +28.0 | +1.7 | +0.38 |
| Pipe Kit | 49 | +41.0 | +45.3 | +4.3 | +1.36 |
| Pipe Kit | 51 | +22.5 | +22.4 | -0.1 | -0.10 |
| Rail Yard Kit | 36 | +15.7 | +14.2 | -1.5 | -0.92 |
| Rail Yard Kit | 37 | +9.2 | +9.3 | +0.1 | +0.07 |
| Rail Yard Kit | 38 | +23.8 | +22.6 | -1.2 | -0.41 |
| Rail Yard Kit | 39 | +17.4 | +17.2 | -0.2 | -0.13 |
| Rail Yard Kit | 41 | +19.6 | +18.3 | -1.3 | -0.42 |
| Rail Yard Kit | 42 | +46.1 | +52.1 | +6.0 | +1.76 |
| Rail Yard Kit | 44 | +45.2 | +50.9 | +5.7 | +1.70 |
| Rail Yard Kit | 45 | +21.9 | +20.6 | -1.3 | -0.39 |
| Rail Yard Kit | 46 | +29.9 | +31.3 | +1.4 | +1.17 |
| Rail Yard Kit | 48 | +23.1 | +22.8 | -0.3 | -0.08 |
| Rail Yard Kit | 49 | +37.4 | +41.3 | +3.9 | +1.21 |
| Rail Yard Kit | 51 | +24.0 | +23.8 | -0.2 | -0.21 |
| Rust Belt Kit | 36 | +13.8 | +12.0 | -1.8 | -0.67 |
| Rust Belt Kit | 37 | +19.7 | +18.7 | -1.0 | -0.50 |
| Rust Belt Kit | 38 | +22.7 | +22.4 | -0.3 | -0.10 |
| Rust Belt Kit | 39 | -1.2 | -1.3 | -0.1 | -0.08 |
| Rust Belt Kit | 41 | +24.7 | +24.3 | -0.4 | -0.10 |
| Rust Belt Kit | 42 | +46.2 | +46.8 | +0.6 | +0.12 |
| Rust Belt Kit | 44 | +44.0 | +39.3 | -4.7 | -0.92 |
| Rust Belt Kit | 45 | +25.4 | +24.9 | -0.5 | -0.12 |
| Rust Belt Kit | 46 | +40.4 | +38.0 | -2.4 | -0.80 |
| Rust Belt Kit | 48 | +26.4 | +26.0 | -0.4 | -0.10 |
| Rust Belt Kit | 49 | +41.7 | +46.7 | +5.0 | +1.42 |
| Rust Belt Kit | 51 | +33.0 | +33.0 | +0.0 | +0.00 |
| Scrapyard Kit | 36 | +27.0 | +24.9 | -2.1 | -1.14 |
| Scrapyard Kit | 37 | +5.2 | +5.2 | +0.0 | +0.00 |
| Scrapyard Kit | 38 | +34.7 | +39.4 | +4.7 | +0.97 |
| Scrapyard Kit | 39 | +18.2 | +17.5 | -0.7 | -0.37 |
| Scrapyard Kit | 41 | +20.6 | +19.9 | -0.7 | -0.24 |
| Scrapyard Kit | 42 | +32.3 | +29.7 | -2.6 | -0.62 |
| Scrapyard Kit | 44 | +28.0 | +25.7 | -2.3 | -0.69 |
| Scrapyard Kit | 45 | +23.2 | +22.6 | -0.6 | -0.20 |
| Scrapyard Kit | 46 | +25.6 | +23.0 | -2.6 | -1.03 |
| Scrapyard Kit | 48 | +25.4 | +25.1 | -0.3 | -0.09 |
| Scrapyard Kit | 49 | +53.4 | +59.8 | +6.4 | +1.58 |
| Scrapyard Kit | 51 | +37.3 | +39.7 | +2.4 | +1.16 |
| Sheet Storm Kit | 36 | +14.5 | +13.1 | -1.4 | -0.74 |
| Sheet Storm Kit | 37 | +16.4 | +16.6 | +0.2 | +0.23 |
| Sheet Storm Kit | 38 | +15.6 | +14.8 | -0.8 | -0.53 |
| Sheet Storm Kit | 39 | +10.5 | +10.6 | +0.1 | +0.09 |
| Sheet Storm Kit | 41 | +32.4 | +31.6 | -0.8 | -0.25 |
| Sheet Storm Kit | 42 | +54.1 | +60.0 | +5.9 | +1.73 |
| Sheet Storm Kit | 44 | +53.2 | +60.0 | +6.8 | +1.94 |
| Sheet Storm Kit | 45 | +34.2 | +34.0 | -0.2 | -0.06 |
| Sheet Storm Kit | 46 | +35.7 | +35.9 | +0.2 | +0.19 |
| Sheet Storm Kit | 48 | +35.1 | +34.9 | -0.2 | -0.06 |
| Sheet Storm Kit | 49 | +48.5 | +53.7 | +5.2 | +1.73 |
| Sheet Storm Kit | 51 | +24.5 | +24.9 | +0.4 | +0.40 |
| Wire Kit | 36 | +14.2 | +11.5 | -2.7 | -1.52 |
| Wire Kit | 37 | +12.8 | +13.6 | +0.8 | +0.65 |
| Wire Kit | 38 | +14.3 | +14.3 | +0.0 | +0.00 |
| Wire Kit | 39 | +21.7 | +21.5 | -0.2 | -0.12 |
| Wire Kit | 41 | +21.5 | +20.3 | -1.2 | -0.42 |
| Wire Kit | 42 | +36.6 | +34.0 | -2.6 | -0.55 |
| Wire Kit | 44 | +31.4 | +29.3 | -2.1 | -0.62 |
| Wire Kit | 45 | +23.6 | +23.7 | +0.1 | +0.03 |
| Wire Kit | 46 | +29.4 | +26.9 | -2.5 | -1.02 |
| Wire Kit | 48 | +25.3 | +25.3 | +0.0 | +0.00 |
| Wire Kit | 49 | +40.4 | +44.2 | +3.8 | +1.28 |
| Wire Kit | 51 | +32.4 | +33.4 | +1.0 | +0.86 |


## Balance by role (decided, 2026-12-23: soft)

The maintainer heard the re-levelled kits: well levelled, but the kicks a little low and the high pads too loud. That is what an RMS target does: equal energy isn't equal loudness. Median over the ten kits of each pad's loudest 0.4 s, K-weighted (ITU-R BS.1770), against the median of all pads: kick −14.8 dB, toms −7 to −8, crash −5.1, side stick, snare and clap about +1, open hat +5.6, ride +5.4, pedal hat +5.9, closed hat +6.1.

Two candidates move the target by role; snare, side stick, clap and toms keep it:

| Role | Even | Soft | Strong |
|---|---|---|---|
| Kick | 0 | +2 dB | +4 dB |
| Hats and ride | 0 | −4 dB | −5.5 dB |
| Crash | 0 | −2 dB | −3 dB |

Every pad meets the floor in both, within 0.2 dB of its role's target. The hats at −7 dB fall outside the floor's ±6 dB. With either, Sheet Storm's closed hat reaches its target, and Rail Yard's closed hat passes its decay test without a change of Damping.

`clips/balance/<kit>.opus`: the same two bars three times, even, soft, strong.

**Decision (maintainer, by ear): soft.** `role_level_db` in `drums.rs` holds the offsets. Applied on gnu: 120 pads from −4.2 to +52.2 dB, all within 0.2 dB of their role's target; the bank tests pass, `drum_kits_have_drum_character` included, so Rail Yard's closed hat keeps Damping 0.95. No non-kit preset changes. The ten kit clips of the Wiki were re-encoded; the other 504 render identically.
