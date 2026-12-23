# Proposal


## Why

On the editor's vertical faders the thumb covers the control's label at the maximum and its value at the minimum. Release Snap sits at its maximum by default, so its "SNAP" label can't be read until the player moves it: a control with no visible name.

## What Changes

- The thumb of a vertical fader stays inside its track over the whole range, so the label above and the value below are always readable.
- Dragging follows the thumb: the pointer and the thumb's centre stay together over its travel.
- Values, ranges and the sound don't change.

## Capabilities

### New Capabilities

(none)

### Modified Capabilities

- `editor-controls`: a new requirement that a fader's label and value stay readable at every value.

## Impact

- Code: `industrial_vfader` in `src/gui/editor/widgets.rs`.
- Images: `tests/fixtures/visual/` and the Wiki screenshots that show vertical faders.
- Docs: `docs/internals/Editor.md`, `docs/BACKLOG.md`. No Wiki text is expected to change.
