# Design


## Context

Measured 2026-12-23 at the plugin's output (middle C at velocity 100, held 3 s, then released):

| Felt Mallet preset | Env Amount | Tail RMS over held | Loudest 50 ms: strike / after release | After release with Env Amount 1 |
|---|---|---|---|---|
| Tank | 0.78 | +12.9 dB | −5.3 / −16.8 dBFS | −33.4 dBFS |
| I-Beam | 0.92 | +22.2 dB | −4.6 / −20.1 dBFS | −47.0 dBFS |
| Taut Cable | 0.80 | +21.9 dB | −4.5 / −22.8 dBFS | −49.7 dBFS |

- **Cause.** Below Env Amount 1 a hit rests on a flat push of `1 − a` until note-off (`OneShotEnvelopePhase::Rest`, `src/voice/envelope.rs`). The mallet leans on the object, which stays bent like a spring; letting go frees it. With Env Amount 1 the jump is gone in all three. Pipe (+5.4 dB) and Chain (+3.7 dB) do the same under the bound.
- **Pneumatic Jet isn't affected.** The +9 to +12 dB in the backlog compared the loudest 50 ms after release with a 0.5 s mean while held. The jet is noise and its level wanders: a note that is *never* released is as loud or louder in that same second (Pipe −11.4 against −15.8 dBFS released). Its tail RMS is −3.1 to +2.8 dB over the held level.
- Across all 204 non-kit presets, at velocities 100 and 127, only these three exceed 6 dB.
- Release Snap does this job for the friction exciters and acts on them only.

## Goals / Non-Goals

**Goals:** no factory preset plays a second note on release; players know why their own patches can.

**Non-Goals:** changing the friction exciters' release; the kits (every pad has Env Amount 1, so none leans); a new parameter.

## Decisions

1. **The maintainer chooses by ear**, from clips of the three presets as they are and with each option:
   - **A (recommended): Env Amount 1 on the three presets.** Set after the draw in `experimental.rs`, as Bow · Coil Spring's Release Snap already is. Nothing else moves. User patches keep the behaviour, documented.
   - **B: Release Snap also acts on Felt Mallet**, default 1 (today's sound), and the three presets go to 0. Players get a control, but the panel, the help text, the clip plan and `Voice` all change for one exciter.
   - **C: keep it**, as the sound of a mallet lifting off, and exempt the three from the test.
2. **Bound and measure.** 6 dB, 0.5 s after note-off against the last held second, both velocities: the friction test's own measure (`released_over_held_db`), so one test covers the bank.

## Risks / Trade-offs

- [Env Amount 1 changes the held sound too: less push, a quieter hold] → the leveller's window is the strike's first 2 s; re-level the three and record how far Output moves.
- [The seeder's re-draws would touch other presets] → use `relevel_named_presets` on the three only.

## Measurements

Auditions (2026-12-23), middle C at velocity 100, held 3 s, clips in `clips/` (`<preset>-now`, `-A`, `-B`). A is re-levelled; B is a scratch prototype that lets Release Snap ease the Felt Mallet's push, at Release Snap 0.

| Preset | Version | Strike, loudest 50 ms | Last held second | After release, loudest 50 ms | Tail over held, velocity 100 / 127 |
|---|---|---|---|---|---|
| Tank | now | −5.3 | −36.6 | −16.8 dBFS | +12.9 / +13.1 dB |
| | A | −5.5 | −30.1 | −33.6 | −4.5 / −4.5 |
| | B | −5.3 | −36.6 | −34.1 | −0.9 / −0.4 |
| I-Beam | now | −4.6 | −48.6 | −20.1 | +22.2 / +22.6 |
| | A | −4.6 | −48.4 | −46.9 | −0.2 / −0.9 |
| | B | −4.6 | −48.6 | −46.9 | +0.4 / −0.2 |
| Taut Cable | now | −4.5 | −53.3 | −22.8 | +21.9 / +21.6 |
| | A | −4.6 | −45.4 | −49.8 | −6.4 / −6.3 |
| | B | −4.5 | −53.3 | −35.1 | −1.2 / −0.4 |

- **Both options remove the jump** in all three presets, at both velocities.
- **A barely moves the note:** the first second changes by at most 0.3 dB, Output 1.313 → 1.289 (Tank), 66.23 → 66.25 (I-Beam) and 6.601 → 6.507 (Taut Cable); floor met, instability ≤ 0.02 dB. The risk above guessed a quieter hold; Tank and Taut Cable ring 6 to 8 dB *louder* in the last held second, because nothing leans on them.
- **B leaves the held note as it is**, and on the other six Felt Mallet presets it lowers or leaves the tail except Plate (−1.8 → +0.5 dB) and Coil Spring (−11.8 → −11.6 dB).

**The maintainer chose A** (2026-12-23), after first answering B. Applied: `LEANS_OFF` in `experimental.rs`; Output as in the audition; seed tries unchanged; no other preset, clip or engine code moved. `presets_release_near_their_held_level` failed on exactly the three presets before, and passes on all 204.

### Found while checking the Wiki tips

The mallet doesn't only leave the object bent: it mutes it. Default patch with Felt Mallet, C4 at velocity 100, held 3 s (RMS, dBFS):

| Object | Env Amount | Release | 0–0.1 s | 1–2 s | 2–3 s | 0.1 s after release |
|---|---|---|---|---|---|---|
| Tank | 1 | 0.5 s | −7 | −42 | −44 | −45 |
| Tank | 0.9 | 0.5 s | −8 | −92 | −115 | −28 |
| Tank | 0.9 | 0.05 s | −6 | −79 | −92 | −12 |
| Tank | 0.9 | 2 s | −8 | −92 | −54 | −44 |
| I-Beam | 1 | 0.5 s | −14 | −58 | −64 | −68 |
| I-Beam | 0.9 | 0.5 s | −14 | −99 | −118 | −35 |

Env Amount 0.99 behaves like 0.9. Hand Strike, Hard Mallet, Drumstick and Metal Pipe never exceed the held level. User patches keep this: it is outside option A, documented in the Wiki and filed in `docs/BACKLOG.md`.
