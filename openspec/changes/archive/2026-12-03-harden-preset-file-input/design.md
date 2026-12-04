# Design

## Context

See proposal.md for why. Checked on `dev` (2026-11-26):
- `src/kit/mod.rs:95-104`: `KitPad { key, tune, level_db, values }`, `level_db` defaults to 0 and is deserialized as is. `from_params` (`:138-151`) clamps `tune` to ±`MAX_TUNE` but stores `level_db` unchanged; `build` (`:191-199`) clamps tune again and computes `gain: 10f32.powf(self.level_db / 20.0)`.
- `src/kit/mod.rs:156-188`: `params()` builds a JSON preset from the defaults, writes each stored value (`serde_json::Value::from(value as f64)`; a non-finite `f32` becomes `null`), then `Preset::from_json_str(..).expect("pad values parse as a preset")`. A `null` in a float field fails the typed parse, so the `expect` panics.
- Callers of `params()`/`build()`: `KitTable::load` (`src/kit/mod.rs:340-347`, from `initialize` and state restore), the editor's `load_pad` (`src/gui/editor.rs:4081-4082`) and the pad build at `src/gui/editor.rs:4059`.
- `src/presets/mod.rs:770-773`: `Preset::load` does `fs::read_to_string(path)?`; it serves the user-folder scan (`:929`). `import_preset_files` (`:1114-1137`) reads each picked file whole.
- Sizes: the largest factory file is 50 330 bytes (`drums/junk_percussion_kit`); `PAD_LEVELS` spans +0.1…+56.7 dB.

## Goals / Non-Goals

**Goals:** no file can produce an infinite pad gain, a panic, or an unbounded read.

**Non-Goals:**
- A level control for pads in the editor.
- Bounding host project state (the host hands it over in memory).
- The seqlock's formal data race (F1), which the review left as FYI.

## Decisions

1. **Clamp `level_db` at the boundaries.** A `deserialize_with` on `level_db` clamps to `PAD_LEVEL_DB_RANGE = −60.0..=72.0` (non-finite → the nearer bound, NaN → 0); `from_params` and `build` clamp too, so a pad made in code is bounded the same way. Clamping on deserialize means a saved-again file holds the clamped value.
   - Range: −60 dB is effectively silent, +72 dB leaves 15 dB above the loudest factory pad.
   - *Alternative:* clamp only in `build`. Fixes the gain but keeps an absurd value in the file and the editor; rejected.
2. **`params()` returns `Result<CorrosionParams, KitPadError>`; `build()` returns `Option<Pad>`.** `KitTable::load` writes `None` for a key whose pad fails and logs it once with `nih_log` (key and reason), on the thread that already loads (never the audio thread). The editor's paths treat a failure like an empty key. The non-finite value is also caught early: `params()` skips a stored value that isn't finite, so the pad loads with that one parameter at its default; only a value the parser still rejects fails the whole pad.
   - *Alternative:* skip only the bad value and never fail the pad. Covers the known case, but other parser rejections (an enum out of its type) would still need a path; the `Result` is the general guard and the skip keeps most pads playable.
3. **`MAX_PRESET_FILE_BYTES = 4 * 1024 * 1024`.** `Preset::load` and `import_preset_files` check `fs::metadata(path)?.len()` first and return an `io::ErrorKind::InvalidData` error ("preset file too large") without opening the file for reading. Both callers already count an error as skipped.
   - 1 MB (the review's example) is closer to a full kit (≈ 0.5 MB) than comfortable; 4 MB leaves room and still bounds the read.
   - A race between `metadata` and the read (a file growing in between) is not a concern for a GUI-thread file picker; reading through `take(limit + 1)` would close it at no cost, so do that too.

## Risks / Trade-offs

- [A legitimate user kit somewhere outside −60…+72 dB] → none can be made in the editor; only a hand-edited file can, and it loads at the bound.
- [Changing `params()`'s signature touches tests] → a handful of `.unwrap()`s in tests.

## Migration Plan

None; not BREAKING. Valid files load identically.

## Measurements

Measured 2026-11-30 (gnu, x86_64).

**R7, pad level.** `"level_db": 800`: gain `inf` before (the review's measurement; `an_absurd_pad_level_loads_at_the_bound` failed first on the re-serialized 800), 3981.07 (+72 dB) after, saved back as 72. `factory_kit_pad_gains_are_unchanged` compares all 120 factory pads (10 kits × 12) with `10^(level_db/20)` of the value in their files: identical before and after.

**N9, bad pad values.** Probe (not committed) storing one bad value in key 38's pad of a three-pad kit, before the fix:

| Stored value | Before | After |
|---|---|---|
| `size` = `1e40` (→ `inf` in `f32`) | panic at the `expect` | loads; key 38 plays with Size at its default |
| `exciter` = `1e10` (integer out of range) | panic at the `expect` | loads; key 38 empty, logged, 36 and 42 play |
| `exciter` = `99` | loads (clamped by the parameter) | same |
| `object` = `1e10` | loads (`Object::from_int` falls back) | same |
| `res_damping` = `1e30` | loads (clamped) | same |

The panic happens inside `Preset::from_json_str`-then-`into_params`, i.e. in `initialize` / state restore and on the GUI thread, as the review said.

**N11, file size.** A full 128-pad kit of default pads saves as 498 067 bytes, 12 % of the 4 MB limit. A valid preset padded with spaces to 5 MB imported and listed before (that's how `an_oversized_file_is_skipped_on_import` and `the_user_folder_scan_skips_an_oversized_file` were made red: 2 imported / 2 listed); after, it is refused from its metadata (`InvalidData`, "preset file too large"). A file of exactly 4 MB still loads.

**As built:**
- *Decision 2 vs the spec scenario.* The spec's only N9 scenario used `1e40` and expected key 38 to be silent, but decision 2's skip of non-finite values makes that pad play with Size at its default. The maintainer chose the design (2026-11-30): the scenario was split in two, `1e40` → plays at the default (`a_non_finite_pad_value_loads_at_its_default`), and a value the loader still rejects (`exciter` = `1e10`) → key empty and logged (`a_pad_the_parser_rejects_leaves_only_its_key_empty`).
- `build()` returns `Option<Pad>` as designed; a `try_build()` returning `Result<Pad, KitPadError>` was added so `KitTable::load` can log the reason.
- The log line (`nih_log!`, "kit: the pad on key N can't be built, skipped: …") is not asserted by a test: nih-plug's logger isn't capturable from the tests.
- The editor's `store_pad` (Assign and the tune box) keeps a pad that can't be built in the kit, as the file had it, and leaves the table's key empty, like `KitTable::load`. `load_pad` returns without touching a parameter (`selecting_a_pad_that_cannot_be_built_loads_nothing`, GUI lane).
- Import's message still reads "N file(s) skipped (not a preset)" for an oversized file; the Wiki's Troubleshooting (EN + ES) says that this covers files over 4 MB.
