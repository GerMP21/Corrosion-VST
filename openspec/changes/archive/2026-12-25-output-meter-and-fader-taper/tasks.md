# Tasks

## 1. The OUTPUT fader (tests first)

- [x] 1.1 Editor tests: OUTPUT drawn at 57 % and 76 % for 0 and +20 dB; a click gives the host's level for that position; the ends are exact; WIDTH and BODY are drawn where they are today. Verify the OUTPUT ones fail on the current code
- [x] 1.2 Use the parameter's own mapping in `vfader_global` (D1); verify 1.1 passes
- [x] 1.3 Tests for the value under each header fader at the smallest, default and largest UI Scale, then add it (D2); verify the header's height is unchanged and `header_faders_have_room` passes
- [x] 1.4 Tests for Shift-drag (a tenth of the travel, no jump when Shift changes), then add it (D3)
- [x] 1.5 Test that the CUTOFF knob sits and drags on Filter Cutoff's taper, then use the parameter's mapping in the knobs (D9)

## 2. The meter's data (tests first)

- [x] 2.1 Store render hashes of the current code (struck, bowed and kit notes, Hard and Lookahead) and benchmark medians from a clean worktree
- [x] 2.2 Tests: published peaks and dB over the ceiling for known signals, in both limiter modes; not-a-number is ignored; the diode meter behaves as before
- [x] 2.3 Move the diode meter's cell into a shared type, add the output meter and publish from `process_block` (D4, D6); verify 2.2, the hashes and `no_alloc`
- [x] 2.4 Compare benchmarks with 2.1 and record the medians in `design.md`

## 3. The meter on screen (tests first)

- [x] 3.1 Editor tests: bar heights for known levels, red over the ceiling and not from the diode stage, the 20 dB/s fall, no repaint requests at rest, empty when the window opens after a loud passage
- [x] 3.2 Draw the bars beside the OUTPUT track (D5, D7); verify 3.1. Look at them at UI Scale 50 %, 75 % and 100 %; if they can't be read at 50 %, stop and ask the maintainer with D5's alternative rendered
- [x] 3.3 Web app: extend `Report` and `apply_report` (D8), with a round-trip test; verify `web/scripts/build.sh`, `smoke.cjs` and `features.cjs`

## 4. Images and docs

- [x] 4.1 Run `visual.cjs`, check only the header differs, then `--update`; retake the Wiki screenshots and check their callouts
- [x] 4.2 Wiki (EN + ES): Output and Width (fader, Shift-drag, meter; OUTPUT drives the output limiter, not the diode stage), and every tip that ties the red dot to OUTPUT (Output chain, Macros; check Recipes and Diode and limiter); Editor; Troubleshooting (the fader moved, the sound didn't). Help text for OUTPUT if it needs it, then `export_guide_data`
- [x] 4.3 Internals: Editor, Post-Chain (also its stale "default 1.0 (0 dB)"), Output Protection, Real-Time Safety, Plugin Lifecycle, Web App; `docs/ARCHITECTURE.md`; README; verify `internals_wiki`
- [x] 4.4 Remove the meter and the fader bug from `docs/BACKLOG.md`

## 5. Close-out

- [x] 5.1 Format, clippy, `cargo test --workspace --no-default-features`, `cargo test --lib`, musl tests, `npm run check -- --complete` and `openspec validate --strict` pass; update CLAUDE.md, commit and push to `dev`
