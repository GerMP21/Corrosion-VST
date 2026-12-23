# Proposal


## Why

The preset browser names a preset nobody loaded. A new instance shows "Bass / Bowed Cable Sub" while the default patch plays, and so does a project reopened with any other sound. Players trust that name: they save, export or go looking for "their" preset by it.

## What Changes

- A new instance shows "Init" in the preset browser until a preset is loaded.
- A project reopens with the name of the preset it was saved with. A project from before this change, or a sound that came from no preset, shows no preset's name: "Init" when every parameter is at its default, "Unsaved sound" otherwise.
- With no preset loaded, › loads the bank's first preset and ‹ the last, no menu entry is highlighted, and Export proposes "Init" or the typed name.
- As today, editing a loaded preset keeps its name.
- The sound, the parameters and preset files don't change.

## Capabilities

### New Capabilities

(none)

### Modified Capabilities

- `user-presets`: a new requirement on the name the browser shows.

## Impact

- Code: `src/gui/editor.rs` (`EditorUiState::selected_preset`), `src/gui/editor/browser.rs`, `src/params.rs` (a persisted field), the web editor's session restore (`src/web/`, `web/www/app.js`).
- Docs: Wiki Browse and save, Editor, DAW projects and Your first note (EN + ES) where they show or describe the header; the header and editor screenshots; `tests/fixtures/visual/`; Internals Editor and Presets-and-Migrations; `docs/BACKLOG.md`, README's Roadmap.
