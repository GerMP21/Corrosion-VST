# Proposal

## Why

With Env Amount below 1, even at 0.99, a held Felt Mallet note dies early and the object rings when the key is released. On the default patch the second second is 19 to 58 dB lower than at Env Amount 1 on Pipe, Tank, I-Beam and Plate (except Tank at Env Amount 0). The mallet comes back to rest on the object and the envelope's flat push keeps it pressed there, like a hand on a bell. No other struck exciter measured does this. `ease-felt-mallet-release` moved the factory presets that rang on release out of the way, but user patches still do it.

## What Changes

If the maintainer picks the recommended option (A, after listening):

- Once a Felt Mallet's hit is over, its flat push fades out over Release instead of holding until note-off, so the object rings freely while the key is held.
- Env Amount still shapes the hit itself: the fade starts from the push it leaves.
- At Env Amount 1 nothing changes, bit for bit.
- Six experimental Felt Mallet presets (Pipe, Plate, Chain, Coil Spring, Sheet Metal, Industrial Cog) change and are re-levelled. Three of them (Plate, Sheet Metal, Industrial Cog) lose a steady sound that the resting mallet sustains today.
- **Saved user patches and projects** with a Felt Mallet and Env Amount below 1 sound different. No migration is proposed: the old behaviour is the bug.

## Capabilities

### New Capabilities

(none)

### Modified Capabilities

- `force-envelopes`: a new requirement that a Felt Mallet leaves the object after its hit at every Env Amount. The capability comes from `scope-gesture-modifiers`, so archive that change first.

## Impact

- Code: the Hit envelope in `src/voice/envelope.rs`; the model in `src/dsp/exciters/felt_mallet.rs` isn't touched.
- Bank: six experimental presets and their entries in `src/presets/factory/levels.rs`. No curated preset and no kit pad moves: all of them use Env Amount 1.
- Wiki clips: none plays a Felt Mallet below Env Amount 1 in the clip plan, except possibly preset demos; checked in the tasks.
- Docs (EN + ES Wiki): Felt Mallet, Gesture Modifiers, Envelopes, Troubleshooting, DAW projects. Internals: Envelopes and Modulation, Hit Exciters. ARCHITECTURE, README, `docs/BACKLOG.md`.
