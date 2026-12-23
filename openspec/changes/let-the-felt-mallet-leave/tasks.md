# Tasks

## 1. Clips and choice

- [x] 1.1 Render before and after clips (option A) into the change's `clips/`: the default patch with a Felt Mallet on Tank and Pipe at Env Amount 0.9 and 0, and the experimental Plate, Sheet Metal and Industrial Cog presets, each held 3 s and released
- [ ] 1.2 **Stop for the maintainer's choice.** Options A to D of the design, with the numbers and the clips; confirm that old patches change without a migration. Continue below only for A; for another option, rewrite the design, spec and tasks first

## 2. Tests first

- [ ] 2.1 Voice tests for the spec's five scenarios; verify that the held-note and note-off ones fail on the current code
- [ ] 2.2 Save render hashes of the non-kit Felt Mallet presets, the kits and the 16 exciters from a clean worktree

## 3. Implement

- [ ] 3.1 Release the Felt Mallet's push at the end of its fall in the Hit envelope; verify 2.1 passes, `no_alloc` passes, and the 2.2 hashes differ only on Felt Mallet notes below Env Amount 1

## 4. Bank and clips

- [ ] 4.1 Re-level only the presets that moved, at their committed tries; verify the bank tests pass, and record before and after Output in the design
- [ ] 4.2 Check which Wiki clips changed by rendering the plan on base and change; re-encode only those

## 5. Docs and close-out

- [ ] 5.1 Wiki, EN + ES: Felt Mallet, Gesture Modifiers, Envelopes, DAW projects and Troubleshooting (drop the advice about the resting mallet, say that old patches changed); `npm run check -- --complete` passes
- [ ] 5.2 Internals (Envelopes and Modulation, Hit Exciters), ARCHITECTURE, README; remove the backlog item; `internals_wiki` passes
- [ ] 5.3 `cargo fmt --check`, clippy with `-D warnings`, `cargo test --workspace --no-default-features` and `cargo test --lib` pass; update CLAUDE.md, commit and push to `dev`
