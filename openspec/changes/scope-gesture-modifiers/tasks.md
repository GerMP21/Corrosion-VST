# Tasks

## 1. Decide (maintainer)

- [x] 1.1 Take editor screenshots of Hand Strike, Pneumatic Jet and Bow with the panel hidden for non-friction exciters (a local build of the change's first commit, or the web app) next to today's; verify the maintainer's choice of Decision 1 is recorded in design.md (*As built*), and if they choose the alternative, stop and rewrite this change's specs and tasks before continuing

## 2. Tests first

- [x] 2.1 Write the `force-envelopes` scenarios as tests (Vel To Peak on a hit, Global Time on an ADSR, Env Amount 0 on a hit, neutral bit-identity against in-test copies of today's AD and ADSR with note-offs in every stage); verify the behaviour tests fail and the neutral test passes on current code
- [x] 2.2 Write the migration scenarios (old Hit preset, old friction preset, old kit pad, old project); verify they fail on current code

## 3. Implement

- [x] 3.1 AD and ADSR follow the modifiers (Decision 2): share `apply_curve`, add the Rest phase, keep the voice alive in it; verify 2.1 passes, `no_alloc` passes, and the 16 exciter render hashes at neutral values equal a clean worktree's
- [x] 3.2 Migrations (Decision 3): preset marker and kit pads in `migrate_preset_json`, persisted marker in `filter_state`; verify 2.2 passes and the legacy corpus renders as before
- [x] 3.3 Help texts without "friction"; verify the help-coverage and direction tests pass

## 4. A/B gate (maintainer)

- [x] 4.1 Render old vs new clips (Hand Strike and Pneumatic Jet on Plate, each modifier at minimum, default and maximum, a velocity ladder at the defaults) and record levels in design.md; the maintainer listens and confirms the laws (or a law is adjusted and re-rendered)

## 5. Bank, clips and Wiki

- [x] 5.1 Reseed the factory bank at committed tries; verify the bank tests (counts, floor, character checks, kits) pass and record what moved; stop and ask if a character check fails
- [x] 5.2 Add the six modifiers on Hand Strike and Pneumatic Jet to the control-response test; verify it passes
- [x] 5.3 `cargo run --bin export_guide_data`, Spanish entries for the changed help texts; regenerate the guide clips (`scripts/build-guide-clips.sh`); verify `guide_data_equals_the_files_on_disk` and `npm run check -- --complete` pass
- [x] 5.4 Update the user Wiki in English and Spanish (Gesture Modifiers, Envelopes, Editor item 5, Hand Strike / Pneumatic Jet pages where they mention the envelope, DAW projects, Preset files, Troubleshooting); verify `npm run check -- --complete` passes
- [x] 5.5 Update Internals (`Envelopes-and-Modulation.md`, `Voices-and-Polyphony.md` or wherever the AD/ADSR are described, `Presets.md` migrations), `docs/ARCHITECTURE.md`, README if it mentions the panel, and remove the Gesture Modifiers item from `docs/BACKLOG.md`; verify `internals_wiki` passes

## 6. Close-out

- [x] 6.1 Run fmt, clippy `-D warnings`, `cargo test --workspace --no-default-features`, `cargo test --lib`, musl parity of the new tests, and `cargo doc`; verify all pass and record the counts
- [x] 6.2 Update "Current state" in `CLAUDE.md`, commit on `dev` and push; verify `git log origin/dev` shows it

## Workflow follow-up

- Archive with `/opsx:archive`; the `force-envelopes` capability syncs into `openspec/specs/`.
