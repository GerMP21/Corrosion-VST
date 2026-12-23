# Proposal


## Why

Three experimental Felt Mallet presets get much louder when the key is let go: Tank +13 dB, I-Beam +22 dB and Taut Cable +22 dB (the 0.5 s after note-off against the last held second of a 3 s note). After a strike that has died away, releasing the key sounds like a second, unasked-for note. `docs/BACKLOG.md` listed nine presets; measuring again leaves these three.

## What Changes

- The three presets release within 6 dB of their held level, by the way the maintainer picks after hearing clips. Recommended: Env Amount 1 for those three, so the mallet leaves the object after the hit.
- The bank test that holds friction presets within 6 dB on release covers every non-kit preset.
- The Wiki says why a mallet with a low Env Amount "speaks" again on release, and how to avoid it.
- Pneumatic Jet is dropped from the backlog item: it has no jump (see design).
- No engine change with the recommended option; no parameter, default or saved project changes.

## Capabilities

### New Capabilities

(none)

### Modified Capabilities

- `factory-preset-bank`: a new requirement bounding every non-kit preset's level after note-off.

## Impact

- Code: `src/presets/factory/experimental.rs`, `levels.rs`, three files in `presets/factory/experimental/felt_mallet/`, `src/presets/factory/tests.rs`.
- Docs: Wiki Felt Mallet, Gesture Modifiers and Troubleshooting (EN + ES), `docs/internals/Factory-Bank.md`, `docs/BACKLOG.md`. Wiki clips only if one renders a changed preset.
