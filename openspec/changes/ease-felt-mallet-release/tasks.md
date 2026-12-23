# Tasks


## 1. Decide

- [ ] 1.1 Render the three presets as they are and with options A and B (B as a scratch prototype); put the clips and their numbers in design.md. **Stop for the maintainer's choice.** (Rendered and measured; waiting for the choice.)

## 2. Implement

- [ ] 2.1 Widen `friction_presets_release_near_their_held_level` to every non-kit preset; verify it fails on exactly Tank, I-Beam and Taut Cable
- [ ] 2.2 Apply the chosen option and re-level only the presets it moves; verify 2.1 and the bank tests pass, and record the Output changes
- [ ] 2.3 Check whether any Wiki clip renders one of the three presets; re-encode those only

## 3. Docs and close-out

- [ ] 3.1 Wiki Felt Mallet, Gesture Modifiers and Troubleshooting (EN + ES): the mallet leans on the object below Env Amount 1; verify `npm run check -- --complete`
- [ ] 3.2 Update `docs/internals/Factory-Bank.md` and `docs/ARCHITECTURE.md` if they state the friction-only bound; remove the backlog item; verify `internals_wiki`
- [ ] 3.3 `cargo fmt --check`, clippy with `-D warnings`, `cargo test --workspace --no-default-features` and `cargo test --lib` pass; update CLAUDE.md, commit and push to `dev`
