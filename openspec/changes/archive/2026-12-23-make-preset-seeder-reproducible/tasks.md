# Tasks


## 1. Tests first

- [x] 1.1 Tests on the decision logic with given measurements (no rendering): kept within the band, re-levelled past it, re-drawn on a floor failure, only warned on instability, re-drawn by name; verify they fail or don't compile on the current code

## 2. Implement

- [x] 2.1 Start from the stored draw and level, with the dead bands of decisions 2 to 4; verify 1.1 passes
- [x] 2.2 Add `--check`, `--redraw` and the kept, re-levelled and re-drawn report; drop the test tools they replace
- [x] 2.3 Verify that a reseed on the unchanged tree leaves `git status` clean on gnu and on musl; record both. Windows: the maintainer has been asked to run `--check` (not confirmed yet)
- [x] 2.4 Verify that a real change still lands: a scratch build with one exciter 1 dB louder re-levels that exciter's presets and no others

## 3. Docs and close-out

- [x] 3.1 Update the docs in the proposal (one run is enough; no base against change comparison), and remove the backlog item; verify `internals_wiki`
- [x] 3.2 `cargo fmt --check`, clippy with `-D warnings`, `cargo test --workspace --no-default-features` and `cargo test --lib` pass; update CLAUDE.md, commit and push to `dev`
