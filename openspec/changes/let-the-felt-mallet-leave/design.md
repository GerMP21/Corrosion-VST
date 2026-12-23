# Design

## Context

`FeltMallet` has no working exit. Its position is pulled toward the object on every sample (`mallet_velocity += 0.01`), so after the hit it returns and settles there; the only exit test, `mallet_position > 1.0`, isn't reached in practice (`docs/internals/Hit-Exciters.md`). What ends the note's force is the envelope.

Since `scope-gesture-modifiers`, the Hit envelope has a `Rest` stage: below Env Amount 1 it holds a flat push of `1 − a` until note-off. For the Felt Mallet that push multiplies the force of a mallet resting on the object, and since the contact is solved against the object's motion, the mallet damps it. At Env Amount 1 the envelope reaches `Idle` after the fall and the mallet's force ends.

Both halves were confirmed with a prototype in a scratch worktree: removing either the resting push (A) or the return of the mallet (B) removes the muting and the ring on release.

## Goals / Non-Goals

**Goals:**
- A held Felt Mallet note rings on at every Env Amount, close to how it does at 1.
- Env Amount 1 stays bit-identical, and so do the curated presets and the kits.

**Non-Goals:**
- The other struck exciters' resting push.
- The Felt Mallet's sound during the hit. The long felt contact damps the object there too, at every Env Amount: with B, the default Pipe is 18 dB louder between 0.1 and 0.5 s at Env Amount 1. That thud is the instrument's character and the presets are built on it.

## Decisions

### Which half to remove (the maintainer's choice)

- **A, recommended: no resting push for the Felt Mallet.** When its fall ends, the envelope releases from the push it has reached, over Release, instead of entering `Rest`. A note-off during that fade must continue it, not restart it. Env Amount 1 never reaches this path, so it is bit-identical (all 8 curated presets and the experimental ones at 1 hash the same).
- **B, rejected: the mallet leaves after its first contact**, as the Hard Mallet does. It is physically tidier, but it changes the Felt Mallet at every setting: seven of the eight curated presets move, by up to 13 dB.
- **C: Release Snap eases the mallet too** (option B of `ease-felt-mallet-release`). It removes the ring on release but not the muting.
- **D: keep it and document it**, as the Wiki does today.

### Old patches

Under A, patches with a Felt Mallet and Env Amount below 1 change without a migration. A marker that keeps the old behaviour would mean carrying the bug as a mode for good. The maintainer confirms this with the choice of option.

### The three presets that lose their sustain

On Plate, Sheet Metal and Industrial Cog the resting mallet feeds a steady sound (their last held second is −18 to −21 dBFS today) that A removes (−22 to −59 dBFS). The likely cause is the mallet chattering against the object; that hasn't been analysed. The clips must include these three, because this is what A costs.

## Risks / Trade-offs

- [A patch that relies on the sustained chatter loses it] → heard in the clips before choosing; Troubleshooting says so.
- [Env Amount means something slightly different on one exciter] → the Wiki's Gesture Modifiers page says that a Felt Mallet always lets go.
- [Re-levelling redraws presets] → re-level only the six that move, at their committed tries, base against change on one platform.

## Measurements

Prototype, release build on gnu, 2026-12-23. Default patch with a Felt Mallet, held 3 s, dBFS RMS. "Tail" is the 0.5 s after note-off.

| Object, Env Amount | 1–2 s now | 1–2 s A | 2–3 s now | 2–3 s A | Tail now | Tail A |
|---|---|---|---|---|---|---|
| Pipe, 1 | −65.0 | same | −71.4 | same | −82.3 | same |
| Pipe, 0.99 | −101.9 | −64.8 | −137.3 | −71.2 | −55.9 | −82.1 |
| Pipe, 0.9 | −102.6 | −64.5 | −115.7 | −71.0 | −44.9 | −81.9 |
| Pipe, 0 | −106.6 | −51.6 | −106.6 | −67.0 | −48.7 | −77.9 |
| Tank, 1 | −41.8 | same | −44.1 | same | −45.8 | same |
| Tank, 0.9 | −92.3 | −41.6 | −114.6 | −43.9 | −33.5 | −45.7 |
| Tank, 0 | −31.6 | −38.5 | −31.5 | −42.5 | −38.7 | −44.3 |
| I-Beam, 1 | −58.3 | same | −64.4 | same | −75.1 | same |
| I-Beam, 0.9 | −99.5 | −57.9 | −118.0 | −64.0 | −41.5 | −74.7 |
| Plate, 1 | −89.0 | same | −113.2 | same | −138.0 | same |
| Plate, 0.9 | −109.2 | −87.3 | −133.0 | −111.6 | −51.4 | −136.3 |

Under A the tail is below the last held second in all 20 combinations measured (4 objects × Env Amount 1, 0.99, 0.9, 0.5, 0).

Factory presets that A moves; the other 11 non-kit Felt Mallet presets hash the same. The 40 Felt Mallet kit pads all use Env Amount 1.

| Experimental preset (Env Amount) | 0–2 s now | 0–2 s A | 2–3 s now | 2–3 s A | Tail now | Tail A |
|---|---|---|---|---|---|---|
| Pipe (0.98) | −19.13 | −19.00 | −56.3 | −40.1 | −51.0 | −46.7 |
| Plate (0.74) | −17.74 | −17.92 | −18.2 | −30.5 | −19.9 | −48.4 |
| Chain (just under 1) | −18.15 | −18.15 | −65.6 | −98.5 | −61.9 | −98.5 |
| Coil Spring (0.80) | −17.72 | −17.72 | −33.8 | −33.9 | −45.6 | −55.6 |
| Sheet Metal (0.73) | −18.35 | −18.70 | −21.4 | −59.3 | −25.9 | −67.2 |
| Industrial Cog (0.74) | −17.72 | −18.38 | −17.9 | −22.2 | −18.5 | −34.6 |

Under B, over 0–2 s: Hollow Pipe Sub −17.72 → −4.37, Tank Boom Bass −17.72 → −5.23, Heavy Felt Beam −17.72 → −6.69; only Felt Cable Upright is unchanged among the curated ones.

**Clips** (`clips/<name>.opus`): each is today's sound, a pause, then option A; a middle C held 3 s and released.

**Decision (maintainer, 2026-12-23, after the clips): A**, old patches changing without a migration.

**As built.** When a Felt Mallet's fall ends, `process_force_envelope` calls `release_force_envelope`, so the push goes through the same `Release` as a note-off, and a later note-off changes nothing. The four tests are in `src/voice/felt_mallet_leave_tests.rs`; before the change the held-note one failed in all 24 cases (−19 to −71 dB) and the note-off ones too. "Unchanged at 1" is `neutral_modifiers_leave_the_ad_bit_identical`, which includes the Felt Mallet.

Compared with the base, on gnu:

- The 16 exciter render hashes are identical, and so are all 514 Wiki clips: none re-encoded.
- With keys held 2 s, 209 of the 214 presets are bit-identical, every kit included. Plate, Sheet Metal, Industrial Cog, Pipe and Chain move (Coil Spring's long Release puts its change after 2 s).
- Output, at the committed tries: Plate 0.4979 → 0.5084, Sheet Metal 1.334 → 1.492, Industrial Cog 0.2342 → 0.2526 (+0.2 to +1.0 dB); Chain and Coil Spring don't move. **Pipe keeps its 1.634:** it is a knife edge on the base too (3.1 dB of instability, over the seeder's 2 dB), a re-level there gives 1.916 on the base and 1.888 now, so the change itself is worth −0.13 dB.
