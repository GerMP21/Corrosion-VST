# Tasks


## 1. Tests first

- [ ] 1.1 Editor tests for the spec's scenarios (fresh instance, loaded preset, restored state with and without a name, missing user preset, arrows from no preset, export name); verify they fail on the current code

## 2. Implement

- [ ] 2.1 Make `selected_preset` an `Option` and persist the loaded preset's folder and name; verify 1.1 passes and a state round trip through `PluginState` keeps the name
- [ ] 2.2 Carry the name through the web app's session; verify with `features.cjs` or a new check that a reload shows it
- [ ] 2.3 Run `tests/daw/reaper-smoke.sh` where REAPER is available, or record that it wasn't run

## 3. Docs and close-out

- [ ] 3.1 Update the Wiki pages in the proposal (EN + ES); retake the header and editor screenshots and check their callouts; run `visual.cjs --update` and look at the four images; verify `npm run check -- --complete`
- [ ] 3.2 Update Internals Editor and Presets-and-Migrations, README's Roadmap and the backlog; verify `internals_wiki`
- [ ] 3.3 `cargo fmt --check`, clippy with `-D warnings`, `cargo test --workspace --no-default-features` and `cargo test --lib` pass, and `web/scripts/build.sh` builds; update CLAUDE.md, commit and push to `dev`
