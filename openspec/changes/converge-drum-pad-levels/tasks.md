# Tasks


## 1. Leveller

- [x] 1.1 Sweep all 120 pads over the gain range and record that both ratios rise; **stop and ask if one doesn't**
- [x] 1.2 Tests: levelling a pad from its committed level, 0 dB and +40 dB gives the same level within 0.1 dB, and lands within 0.2 dB of the target unless the headroom or the range binds; verify they fail on the current leveller
- [x] 1.3 Implement decision 1; verify 1.2 passes and record the seeder's time

## 2. Kits

- [ ] 2.1 Re-level the ten kits in a scratch copy, render before and after clips and tabulate each pad's change in gain and loudness. **Stop for the maintainer's choice.**
- [ ] 2.2 Commit the chosen levels; verify the bank tests pass, `drum_kits_have_drum_character` included, and that levelling again moves no pad
- [ ] 2.3 Re-encode the Wiki clips that play a kit

## 3. Docs and close-out

- [ ] 3.1 Update `docs/internals/Factory-Bank.md` and `docs/ARCHITECTURE.md` (how pads are levelled), and remove the backlog item; verify `internals_wiki`
- [ ] 3.2 `cargo fmt --check`, clippy with `-D warnings`, `cargo test --workspace --no-default-features` and `cargo test --lib` pass; update CLAUDE.md, commit and push to `dev`
