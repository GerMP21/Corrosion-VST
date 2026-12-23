# Proposal


## Why

The preset seeder can't level the drum kits. Run on an unchanged engine it moves 117 of the 120 pads, by up to 8.2 dB of pad gain, and stops before reaching its target on the quieter ones. So nobody can trust it: the last five changes that moved levels kept or shifted the pads by hand, and the committed levels have drifted up to 3.4 dB from the target.

## What Changes

- The pad leveller finds the level that meets the target, whatever it starts from, and gives the same answer every time.
- Reseeding on an unchanged engine leaves every pad as it is.
- **The factory drum kits' balance changes once**, when the pads are re-levelled: most by under 2 dB of loudness, a few hats by about 3 dB. The maintainer listens before it is committed, and can keep today's levels.
- User kits, saved projects and the engine don't change.

## Capabilities

### New Capabilities

(none)

### Modified Capabilities

- `factory-preset-bank`: a new requirement that levelling a pad converges and repeats.

## Impact

- Code: `level_pad` in `src/presets/factory/mod.rs`; `levels.rs` and the ten files in `presets/factory/drums/`.
- Docs: `docs/internals/Factory-Bank.md`, `docs/ARCHITECTURE.md`; Wiki clips that play a kit.
