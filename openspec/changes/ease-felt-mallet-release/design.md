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

Before the change: see Context. After: filled in during apply.
