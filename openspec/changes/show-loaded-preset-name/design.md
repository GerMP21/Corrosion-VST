# Design


## Context

`EditorUiState::new` sets `selected_preset: 0`, an index into factory presets followed by user presets, and nothing about it is saved. The header, the menu's highlight, the arrows (`step_in_folder`) and `export_file_name` all read that index. `CorrosionParams` already persists non-parameter state with the project (`#[persist = "kit"]`).

## Goals / Non-Goals

**Goals:** the header never names a preset that wasn't loaded; the name survives a project round trip.

**Non-Goals:** marking a loaded preset as edited (an asterisk); an "Init" entry in the menu to reset the sound; showing the preset's name to the host.

## Decisions

1. **`selected_preset: Option<usize>`.** `None` means no preset loaded. The compiler then finds every reader, which a sentinel index wouldn't.
2. **Persist folder and name, not the index**, as `#[persist = "loaded-preset"]`: the index moves whenever a preset is added. On open, look the pair up. If the preset is gone (a deleted user preset, another computer), show the saved name with no entry selected: it is still the sound's name.
3. **"Init" or "Unsaved sound".** With no saved name, compare the parameters with their defaults once, when the editor opens or the state is restored, not on every frame. An old project can't tell us its preset, and guessing by comparing sounds against 214 presets could name the wrong one.
4. **Any path that loads a preset sets it:** browser, arrows, Import, Save, and the web page's own preset and session loading.
5. **The host may restore state while the editor is open.** The editor reads the persisted value, not a copy taken when it opened.

## Risks / Trade-offs

- [The new persisted field changes the saved state] → it's additive: older versions ignore it, older states lack it and get decision 3.
- [Tests and the visual references rely on index 0 at start] → update them; the default view's reference changes on purpose, retaken with `visual.cjs --update`.

## Measurements

Before (2026-12-23): a new editor's text included "Bass / Bowed Cable Sub"; the first test failed on it. After:

- 9 editor tests and 2 host-state tests cover the spec's scenarios; the changed-parameter case is in `web/engine/tests/bridge.rs`, since a native test can't set a live parameter outside a host.
- Web: a fresh page names no preset, › loads Bass / Bowed Cable Sub, a reload keeps the name, an opened file is named (`features.cjs`).
- REAPER 7.85 smoke test (Linux, CLAP): loads, renders, saves and restores. It doesn't open the editor, so the name itself wasn't seen in a DAW.
- Images: the four visual references and the `editor`, `header`, `preset-browser` and `randomizer` screenshots change by the name only.

*As built:*

- "Init" or "Unsaved sound" is decided on each frame, not once (decision 3): the spec asks for "Init" only while every parameter is at its default, and it only costs a pass over the parameters while no preset is loaded.
- nih-plug leaves a persisted field that isn't in the state as it was. An old project restored over a loaded preset would have kept that preset's name, so `filter_state` writes the missing field as `null` (`forget_host_loaded_preset`).
- An index that already names the loaded preset is kept, so the arrows can pass two presets of the same name in one folder.
- A preset that fails to load no longer becomes the selected one.
- The web page keeps the name in its own `localStorage` key, beside the session.
