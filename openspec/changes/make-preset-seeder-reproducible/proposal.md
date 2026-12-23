# Proposal


## Why

Running the preset seeder on an unchanged tree should change nothing. Today the result depends on the computer: Linux gnu rewrites 20 of the 204 non-kit presets and musl 3, and it re-draws up to five experimental ones into different sounds. Every change that reseeds therefore has to run it twice, on the base and on the change, and pick the real differences by hand.

## What Changes

- The seeder keeps a preset's committed draw and level unless the preset really moved, so a reseed on an unchanged engine writes nothing, on any platform.
- An experimental preset is re-drawn only when its committed draw fails the quality floor, or when asked for by name. The seeder lists what it kept, re-levelled and re-drew, and why.
- A `--check` mode reports what would change and writes nothing.
- No preset, sound or parameter changes.

## Capabilities

### New Capabilities

(none)

### Modified Capabilities

- `factory-preset-bank`: a new requirement that reseeding an unchanged engine changes no file.

## Impact

- Code: `src/bin/seed_presets.rs`, `src/presets/factory/mod.rs` (reading stored levels), the `redraw_named_preset` and `relevel_named_presets` tools in `src/presets/factory/tests.rs` if the seeder replaces them.
- Docs: `docs/internals/Factory-Bank.md`, `Contributing-and-Keeping-This-Wiki-Current.md`, `CONTRIBUTING.md` and CLAUDE.md where they describe reseeding.
