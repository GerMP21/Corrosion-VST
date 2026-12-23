# Tasks


## 1. Tests first

- [x] 1.1 Editor tests: at the minimum and the maximum the thumb's rectangle overlaps neither the label's nor the value's; value to y to value returns the same value; dragging past each end reaches the exact minimum and maximum. Verify the overlap test fails on the current code

## 2. Implement

- [x] 2.1 Add the shared mapping and use it for drawing, dragging and clicking; verify 1.1 and the GUI lane pass at UI Scale 75 %, 100 % and the largest

## 3. Images, docs and close-out

- [x] 3.1 Run `visual.cjs` and check that only the vertical faders differ, then `--update`; retake the Wiki screenshots and check their callouts
- [x] 3.2 Update `docs/internals/Editor.md` and remove the backlog item; verify `internals_wiki`
- [x] 3.3 `cargo fmt --check`, clippy with `-D warnings`, `cargo test --workspace --no-default-features` and `cargo test --lib` pass, and `web/scripts/build.sh` builds; update CLAUDE.md, commit and push to `dev`
