# Corrosion: notes for Claude

Corrosion is a physical-modeling instrument plugin (VST3 + CLAP, Rust, nih-plug, egui editor): MIDI notes excite modal resonators (pipes, plates, cables, …) through 16 exciter models, then a post chain (filter, drive, FEM body, HRTF spread, Space, clipper, limiter). `README.md` describes the sound surface; `docs/ARCHITECTURE.md` is the as-built reference and is kept current.

## ⚠️ Branches: the maintainer works on `dev`, contributors send pull requests to `dev`

The maintainer is GerMP21. Every session is either the maintainer's or a contributor's; if you can't tell whose it is, ask before you touch git. `dev` and `main` are protected on GitHub: only the maintainer can push to them.

**In the maintainer's sessions, every change goes on the `dev` branch. No exceptions.**

- **Start of every session:** `git fetch origin && git checkout dev && git pull origin dev`. Check `git branch --show-current` says `dev` before editing anything.
- **Commit on `dev`, push to `dev`:** `git push origin dev`.
- **Never** commit to `main`, and never create or push any other branch, including the `claude/*` branch a session may start on or be told to use. If the session starts on another branch, switch to `dev` first. Only the maintainer can make an exception, explicitly.
- **PRs** go from `dev` into `main`, and only when the maintainer asks for one.
- **After a PR merges**, bring `dev` up to date with `main` (`git fetch origin && git merge --ff-only origin/main`, then push) before any new work.

**In a contributor's session, never push to `dev` or `main`.**

- Work on a branch in the contributor's fork, created from `dev` (`git fetch upstream && git switch -c <name> upstream/dev`).
- Open the pull request against `dev`, never against `main`, and fill in `.github/pull_request_template.md`.
- Follow `CONTRIBUTING.md`: where to post, how to build and test, commit messages, sign-off and AI disclosure.

## ⚠️ The Wiki follows the plugin, ALWAYS

**Any change to how the plugin works or sounds MUST be recorded in the Corrosion Wiki (`/wiki/`, `web/guide/`) in the same change, in English and Spanish.** A control that acts differently, a new or removed behaviour, a new model or mode, a fixed surprise, a changed default or range: update every Wiki page that describes it (and Troubleshooting when it surprises people) before the change is closed. No change is done while the Wiki says something the plugin no longer does. This binds contributors' pull requests too: both languages, in the same pull request. The mechanics (data export, clips, screenshots, style) are in "User guide data and clips" and "Wiki writing style" below.

## ⚠️ The Internals wiki follows the code, ALWAYS

**Every change MUST update, in the same change, every page of the Internals wiki (`docs/internals/`, published as the repository's GitHub Wiki, "Corrosion Internals") that describes what it touched.** This covers code, build, tests, CI, scripts and tooling, not only sound. A new file is named in a page's `## Source files` section in the same change. No change is done while an Internals page says something the code no longer does. This binds contributors' pull requests too. The pages are English only.
- **Find the affected pages:** `grep -rl '<path>' docs/internals/` for each file the change touches, then read what they say about it.
- **The check:** `cargo test --no-default-features --test internals_wiki`. It runs in CI's test lane and fails:
  - when a named path no longer exists;
  - when a non-test `src/` file, or a top-level item of `web/`, `scripts/`, `tests/`, `benches/` or `.github/workflows/`, is named by no page;
  - when a page or heading link is broken;
  - when a page is missing from `_Sidebar.md`.

  It can't tell whether the prose is still true; that's this rule.
- **Format and voice:**
  - one file per page, named as the wiki names it (`Signal-Chain.md`), first line `# Page Name`;
  - links between pages as `[text](Page-Name#heading)`;
  - Mermaid diagrams, each with a text twin;
  - a final `## Source files` list of `https://github.com/GerMP21/Corrosion-VST/blob/main/<path>` links;
  - written for a developer who has never seen the code: plain words, why before how, numbers where they matter, no review IDs or change names in the prose.

  A new page goes in `_Sidebar.md`.
- **Publishing:** `.github/workflows/wiki.yml` mirrors `docs/internals/` into the GitHub Wiki on every push to `main` (`scripts/publish-wiki.sh`). Never edit the wiki on GitHub: the next publish overwrites it.
- **Alongside the other docs.** This doesn't replace `docs/ARCHITECTURE.md`, the as-built record with history and measurements, or the user Wiki (`web/guide/`, for players, EN + ES); update those as before.

## Third-party notices

`THIRD-PARTY-NOTICES.md` holds the notices for everything in Corrosion that someone else wrote. The release zips carry it next to `LICENSE`, and the site's footers link it.

- **Sections 1–3 are written by hand:**
  - material in the repository: the OpenSpec skills and commands in `.claude/` and `.opencode/`, the editor's fonts in `assets/fonts/` (Inter, IBM Plex Sans), `vendor/nih_log`, `vendor/egui-baseview`, and the NIH-plug patch;
  - the npm code the site ships;
  - trademarks.

  New third-party material that isn't a crate gets an entry there in the same change: vendored or copied code, generated files such as skills, fonts, data, and site code.
- **Section 4 (Rust crates) is generated** by `python3 scripts/third_party_notices.py` from `Cargo.lock` and `web/Cargo.lock`. It covers every target the bundles and the web app ship. Rerun it after any lockfile change, `cargo update` included, and commit the result.
  - CI's `web` job and `verify-local.sh` run it with `--check`.
  - It fails on a license outside its GPLv3-compatible allowlist (`ALLOWED`). Stop and ask the maintainer then; don't widen the list yourself.
  - It also fails when a crate in `FORBIDDEN` ships: `epaint_default_fonts` (egui's default fonts), which the editor replaced with its own (`replace-editor-fonts`).

## Working with the maintainer and contributors

- **Language.** Talk to the maintainer in Spanish. Talk to contributors in English, or in the language they write in. Code, comments, docs, commit messages, issues and PR descriptions are in English.
- **Update a PR's description only when a change is finished**, not after every commit.
- When a plan, spec bound or design decision turns out not to hold, stop and ask, with the numbers and the options. Don't silently relax a spec.
- Report results faithfully: say what was measured, what failed, what was skipped.

## Factory presets

The factory bank (214 presets in folders under `presets/factory/`: 204 plus 10 drum kits) is built in code by `src/presets/factory/` and written by `cargo run --release --bin seed_presets`. Since `reorganize-factory-presets` it is real: **its levels and character matter.**

- Change a preset in `curated.rs` (or the generator in `experimental.rs`), then rerun the seeder. It re-levels only the presets that moved, lists them with the reason, and rewrites their files and `src/presets/factory/levels.rs` (`-- --check` only lists; `-- --redraw bow/taut_cable` re-draws one). One run is enough: no base against change comparison. `generated_bank_equals_the_files_on_disk` fails if they drift.
- The bank tests (`presets::factory::tests`, CI lane) must pass: counts, the 16 × 9 grid, determinism, parameter variation, the quality floor for all 204 non-kit presets and for every drum pad alone, each curated folder's character checks and the drum kits' character (`drum_kits_have_drum_character`). `curated_measurements_table` (ignored) prints the per-preset table for the change's design.
- A change that moves levels or timbre engine-wide (a new stage, a gain change) can push presets off the floor or out of character: run the bank tests and reseed, and say what moved.
- Tuning notes for designing presets are at the top of `curated.rs`. Pitch is roughly the key ÷ Size, with an offset per object. Space and BODY add partials of their own. Pipe, I-Beam and Taut Cable strikes ring for seconds.
- A schema change that adds a field: reseed so the files stay valid.
- **User presets and saved DAW projects still matter: keep their migrations** (see "Migrations" below).
- Tests that need one specific preset read the old placeholder bank, kept as a corpus in `tests/fixtures/presets/legacy/` (the benchmark and `render_presets`' test use `sheet_lightning`; `render_presets` itself renders the whole factory bank by default). Don't regenerate the corpus: it doubles as a check that old presets keep loading.

## User guide data and clips

The Corrosion Wiki at `/wiki/` (`web/guide/`, `add-user-guide`; readers see it as "Corrosion Wiki" / "Wiki de Corrosion", the code keeps the `guide` names) is partly generated from the plugin, like the factory bank:
- **After changing a parameter** (range, default, name, unit), a control's label or ⓘ text, a model, a mode or the factory bank: `cargo run --bin export_guide_data`, then add or fix the parameter's Spanish entry in `web/guide/src/data/parameters.es.json`. `guide_data_equals_the_files_on_disk` and `npm run check` (in `web/guide/`) fail until then.
- **After a change that moves the sound engine-wide** (the trigger that reseeds presets) or a change to `src/guide/clip_plan.rs`: `scripts/build-guide-clips.sh` (needs `opusenc`), and say in the close-out that the clips were regenerated. The fingerprint test only sees plan changes, not engine changes.
- A new parameter needs a clip plan entry or an exclusion with a reason (`guide_clip_plan_covers_every_parameter`); a minimum that renders silent needs a `QUIET` reason or a fix.
- A new model or mode needs a page declaring it in `covers:`, in English and Spanish (`npm run check`).
- **A change users can see or hear** (a control acts differently, a new behaviour, a fixed surprise) updates the guide pages that describe it, in English and Spanish, in the same change. Use the wiki writing style below, and add Troubleshooting when it surprises people.
- **After an editor change** (layout, a panel, a control's position): `node web/scripts/screenshots.cjs` against the local web app (needs ImageMagick; about 3 minutes), then check the callouts on the guide's screenshots still point at the right parts. Also `node web/scripts/visual.cjs http://localhost:8787/ --update`: CI compares four views of the editor with `tests/fixtures/visual/`; look at the new images and commit them with the change.
- CI runs `npm run check -- --complete`: no page may be a placeholder.

## Wiki writing style

The guide's voice is the maintainer's choice (2026-11-14), set as the `guide-writing-style` spec of `write-user-guide-content`. The model is the best synth manuals, those u-he publishes, written by Howard Scarr: people read them for pleasure, not as spec sheets. Take the qualities, never their text.
- **Warm and conversational.** Write as an experienced sound designer sitting next to the reader in the studio: second person, witty when it helps, never corporate or marketing ("powerful", "unleash", "seamless"). Spanish pages use *tú* and natural Spanish, not a word-for-word translation.
- **Explain why.** Don't write "this knob controls the cutoff". Say what the listener hears and the physics or circuit behind it, in plain words.
- **Practical.** Every page gives sound-design tips: sweet spots, combinations, what to try when a sound is too dull, harsh or quiet, and traps to avoid. Longer topics get step-by-step walkthroughs from a named preset or the default patch, with values as the plugin shows them.
- **Respect the reader.** Assume no DSP training, but never talk down. Explain a term or link the glossary the first time it appears on a page. Use maths only when it's the simplest way to say something.
- **Accuracy over charm.** Every claim, tip and joke must agree with the plugin. Check tips by ear, by a render or in the code. Say plainly when an effect is subtle.

## Current state (2026-12-24)

The current code review is `FABLE-CODE-REVIEW-2026-11-14.md` (the plugin; its open findings are also in `docs/BACKLOG.md`). The previous one, `docs/archive/FABLE-CODE-REVIEW-2026-07-07.md`, is closed: each fixed finding there is struck through, with a `Status: FIXED` note naming its OpenSpec change. The table below follows that previous review.

| Findings | State |
|---|---|
| C1–C6 (critical) | Fixed, archived in `openspec/changes/archive/` |
| H1–H10 | Fixed. All H changes archived 2026-11-08 |
| H11 (prune unsoundable modes), H12 (skip redundant retunes) | Fixed. H12 bounds re-verified: bent 1.019×, dynamics 1.535× (median of 5) |
| H13 `h13-render-presets-through-post-chain` | Fixed. Also fixed `reset()`'s unbiased drive start |
| H14 `h14-wrap-low-kit-notes` | Fixed |
| Medium M1–M20 | All closed (2026-11-10), by the 7 M changes applied in the order below, plus `block-voice-mix-dc`, `add-asymmetric-diode-stage` and `add-parameter-tooltips` in between. M16 fixed with H10; M2 and M19 confirmed resolved and M14 documented by `m10-m18-tidy-dead-code-and-docs`; M17's decorrelation deliberately not done then (it would change the sound); done 2026-12-05 by `m17-decorrelate-damage-rattle`. **Next:** nothing in the review; `docs/BACKLOG.md` |
| Rust, Damage, Heat (reported by the maintainer, not in the review) | Fixed by `fix-rust-damage-heat-response`: Rust and Damage no longer silence notes or lose the fundamental (worst −3.2 dB across their ranges); Heat darkens spectrally and warbles. Softening the exciter for Heat was dropped (maintainer, 2026-11-09) |
| Site and guide (maintainer request) | `add-site-shell` done (2026-11-13), archived 2026-11-15: home at `https://corrosion-vst.org/`, the web app at `/play/`, themed 404; the site's only domain is `corrosion-vst.org`, and `preview.` 301s to `/play/`; tokens in `web/theme/tokens.css` checked against `src/gui/palette.rs`; the host's analytics beacon kept (maintainer). `add-user-guide` done (2026-11-13), archived 2026-11-15: Starlight guide at `/wiki/` and `/wiki/es/` (74 stub pages per language, generated parameter reference, 491 generated audio clips, home demos, `npm run check`, CI `guide` job; see "User guide data and clips" above). Home demos chosen by the maintainer (`HOME_DEMOS`; triads for Chords, a held note for Drones); clips at 48 kbps, each cut where its tail falls 60 dB under its peak, at most 2 s past the last note-off (4 s for the home demos; `trim_to_silence`, `RELEASE_TAIL`, `DEMO_RELEASE_TAIL`), 15 MB (regenerated by `fix-inert-controls`); 511 clips, 16 MB, with the 20 recipe clips of `write-user-guide-content`. **Next:** `write-user-guide-content` waits on the maintainer's review (below) |
| Inert controls (maintainer request) | `fix-inert-controls` done (2026-11-14), archived 2026-11-15. Every sound-shaping control now changes its note by the floor, guarded by `every_sound_shaping_control_changes_its_note`; High Frequency Damping and Diode Softness are accepted under it (`UNDER_FLOOR`).
- Most fixes are identity at the control's default.
- Releases now reach the friction and specialty exciters.
- Metal Chain's links are audible; its experimental presets were re-levelled and Plate re-drawn.
- Drumstick re-strikes: manual presets −0.3..−0.7 dB, untouched; 12 kit pads re-levelled by gain (maintainer).
- Bow: Slip Curve shapes the sliding grip. Real stick-slip broke the bowed chords (later declined, `bow-stick-slip`).
- Numbers in its `design.md`; guide clips regenerated. |
| Guide content (maintainer request) | `write-user-guide-content` written (2026-11-14): every page of the guide in English and Spanish, no placeholder left (CI runs the check with `--complete`), in the voice of the new `guide-writing-style` spec (see "Wiki writing style"); the pages written before the spec were restyled. 10 recipes with before and after clips (`RECIPES`). **Waiting on the maintainer:** approving the Spanish pages (task 3.1, the review table in its `design.md`) and listening to the recipe clips. The three English model and tooltip texts flagged in the task 2.10 notes (Bow, Corrugated Drag, Rosin Grip) are fixed. Then close-out (3.4) and archive |
| Wiki refinements (maintainer request) | `refine-wiki-naming-and-clips` done (2026-11-14), to archive after `write-user-guide-content` (its requirements add to the `user-guide` and `guide-audio-clips` capabilities).
- Every clip row has a caption: the control's label, or its unique host name when two parameters share a label (MSEG Attack vs Attack). Each parameter button states its value, choices by name. `src/lib/clip-labels.mjs` is shared by `<Clips>` and `npm run check`, which fails on an uncaptioned or ambiguous row.
- The ADSR section has its Attack and Release rows.
- Readers see "Corrosion Wiki" / "Wiki de Corrosion" (site, app, 404, pages); code names stay `guide`.
- Header links read Home / Play.
- A note that one-control clips sound alike and combinations make the character.
- Moving presets between the web app and the plugin is documented.
- The "Wiki follows the plugin" rule is at the top of this file.

No clips regenerated. |
| Preset import/export (maintainer request) | `add-preset-import-export` done (2026-11-14), archived 2026-11-15.
- Import… and Export… in the plugin's preset browser through the system file dialog (`rfd` 0.18, XDG portal then zenity on Linux, no GTK; `src/gui/file_dialog.rs`). The dialog runs on its own thread, polled per frame; on macOS it is modal on the main thread.
- Import copies files that load into the Save folder, numbering clashes (`Name (2)`), skips non-presets, and loads the last one. Export writes what Save writes, anywhere, named after the chosen file.
- No dialog (an empty answer under 250 ms) shows a message pointing to Open folder.
- +2.1 % stripped library size, no new shared libraries.
- Checked in REAPER (Linux) with zenity and with no dialog; the portal, Windows and macOS dialogs are not checked here.
- Zenity ignores the proposed export name (a zenity limit).
- Wiki: Browse and save, Preset files, Editor, Troubleshooting (EN + ES). |
| Third-party notices (maintainer request) | Done (2026-11-18), no OpenSpec change: `THIRD-PARTY-NOTICES.md` (see "Third-party notices" above), generated by `scripts/third_party_notices.py`, checked in CI's `web` job; in the release zips; linked from the site's footers. |
| Editor fonts (maintainer request) | `replace-editor-fonts` done (2026-11-19), archived 2026-11-19; checked in a DAW by the maintainer (2026-11-25).
- Inter 4.1 Regular for the interface, IBM Plex Sans SemiBold for the brand block (maintainer), and Corrosion Icons, a 5-glyph font built in code for egui's submenu arrow `⏵`. In `src/gui/fonts.rs`, with the files in `assets/fonts/`.
- Sizes × `UI_EM_SCALE` 0.9525: same cap height as Ubuntu Light, rows +0.3 %. Layout tests unchanged.
- egui's default fonts are out of every build: `vendor/egui-baseview` drops `default_fonts`, and the notices script's `FORBIDDEN` guards it. Fonts 1.41 MB → 0.61 MB; web editor wasm −777 KB.
- Wiki screenshots retaken. Not checked in REAPER (not in the container). |
| Internals wiki (maintainer request) | `add-internals-wiki` done (2026-11-19), archived 2026-11-19.
- The GitHub Wiki "Corrosion Internals" is written in `docs/internals/` (see "The Internals wiki follows the code" above): 36 pages, about 87k words and 57 Mermaid diagrams, every page ending with its source files.
- `tests/internals_wiki.rs` (CI lane) checks paths, coverage of every source file and script, links and anchors, and the sidebar.
- `.github/workflows/wiki.yml` publishes on `main` through `scripts/publish-wiki.sh`. The wiki is initialized and published (maintainer, 2026-11-25).
- `add-developer-site` was deleted.
- The writers found bugs and stale docs, listed in its `design.md` Measurements and filed in `docs/BACKLOG.md` (not fixed). |
| Backlog | `docs/BACKLOG.md`, open items only (updated 2026-12-24): saving under host modulation (to check); deferred features (mod matrix, sequencer, MIDI CC mapping, effect mode); smoke tests in DAWs other than REAPER |
| Omnisnap report (maintainer request) | Done (2026-12-04), no OpenSpec change: `.github/workflows/omnisnap.yml` builds the site once on each same-repository pull request, captures `/`, `/play/`, `/wiki/`, `/wiki/es/` and `/wiki/quality/` on Ubuntu, Windows and macOS with `GerMP21/Omnisnap/action` (pinned tag, `OMNISNAP_VERSION` beside it), and posts one merged report comment. Report-only. Documented in Internals CI and Releases. First run on the next pull request. |
| Specialty ADSR release (backlog #1, C1, N6) | `fix-specialty-adsr-release` done (2026-11-30), to archive once the maintainer has listened to the specialty releases.
- The specialty ADSR's Release falls from the level at note-off (`adsr_release_from`) to 0 over Env Release, whatever the stage and Sustain; the unreachable Sustain-arm note-off check is gone.
- Stuck notes (Pipe C4, Sustain 0, released in Decay): 0.15–0.18 RMS 20 s later → 0. Sustain 0.1 released in Decay: 4.2 s → 0.5 s.
- Notes released in Sustain bit-identical (16 exciter render hashes; an in-test copy of the old ADSR, portable to musl). Curated table and seeded bank unchanged.
- Drum kits: every pad has Sustain 0, so a hit shorter than 0.35 s on the Junk Percussion Kit snare (Particle Rain) used to rain forever; now it ends.
- Wiki: ADSR section (EN + ES); 4 clips re-encoded (Junk Percussion Kit, `env_decay` ×3), no full regeneration.
- Found: `seed_presets` on gnu rewrites 141 committed files by third-decimal levels (also on a clean tree): the seeder is platform-dependent; files left as committed. |
| Preset file input (backlog #2, R7, N9, N11) | `harden-preset-file-input` done (2026-11-30), archived 2026-12-03.
- `KitPad::level_db` clamped to `PAD_LEVEL_DB_RANGE` (−60…+72 dB) on deserialize, in `from_params` and `build`: `"level_db": 800` was an infinite gain, now +72 dB. The 120 factory pads' gains are identical.
- `KitPad::params()` returns a `Result` and skips non-finite stored values (a `1e40` loads at the parameter's default: the maintainer chose the design over the spec's silent key, scenario split); `try_build`/`build` return `Result`/`Option`; `KitTable::load` and the editor leave a pad the loader rejects as an empty key, logged with `nih_log!`. Both used to panic at an `expect`.
- `MAX_PRESET_FILE_BYTES` 4 MB, checked from metadata and bounded while reading, in `Preset::load` (user-folder scan) and Import: counted as skipped. A 128-pad kit is 498 KB.
- Wiki: Troubleshooting line (EN + ES) for "skipped (not a preset)" also meaning over 4 MB. The review's Security section now lists no exceptions. |
| Test and CI scripts (backlog #3) | `fix-test-and-ci-scripts` done (2026-12-01), archived 2026-12-03.
- `render_presets` walks subfolders and names outputs by relative path: the plain command writes 214 WAVs in 15 s (was "No preset files found").
- `nightly` needs `[bundle, web, guide]`: a red web app or Wiki blocks the pre-release. First timing on the next `main` run.
- `tests/daw/` (two scripts that rendered nothing, one printing PASSED unconditionally) deleted; `tests/AGENTS.md` rewritten without `.sisyphus/`; `docs/REAPER_TESTING.md` is the manual host check until `add-test-infrastructure`.
- `verify-local.sh` runs every step of CI's Linux `checks` job, sets `CARGO_BUILD_TARGET` itself, and its header and last line name what it skips (validators, web, guide, Windows/macOS); a doc warning fails it at the docs step.
- Also: the README's known issues no longer list C1 and R7/N9/N11. |
| Web canvas at device pixel ratios (backlog #4) | `fix-web-canvas-dpr` done (2026-12-01), to archive once the maintainer has opened `/play/` on a HiDPI screen and with Ctrl +/−.
- Cause: eframe 0.31 takes the canvas buffer from `devicePixelContentBoxSize` and egui's scale from `devicePixelRatio`. Headless Chromium reports them inconsistently (emulated 1.5: CSS-sized box, egui saw 853 pt, canvas 938 CSS px, cut off; forced scale: the opposite, 2103 px). A real HiDPI browser should agree; unconfirmed here.
- Fix (maintainer's choice, defensive): `match_buffer_to_ratio` sets the buffer to CSS size × `devicePixelRatio` every frame when it differs; the CSS height is points × `pixels_per_point` ÷ `devicePixelRatio`. After: 1407–1408 CSS px and buffer = CSS × ratio at 1, 1.5, 2; a ratio change while open settles within about a second (CDP). A second resize observer was tried and dropped (no gain).
- `web/scripts/dpr.cjs` (ratios 1, 1.5, 2: height ≥ content, same as ratio 1 within 2 px, steady, buffer = CSS × ratio) runs in CI's `web` job; `content_height_css()` / `editor_metrics()` exports and their `window.corrosion*` wrappers. No Wiki page mentioned the cut-off. |
| Rate-invariant spread and ridge wrap (backlog #5, R4, R5) | `rate-invariant-spread-and-ridge-wrap` done (2026-12-02), archived 2026-12-03.
- R4: the spread's proximity steps (0.2, 0.5) and the Spring's dispersion step converted with `rate::smoother`; bit-identical at 48 kHz (tests against copies of the old code). 96 kHz vs 48 kHz per third-octave band: spread ≤ 0.23 dB to 10 kHz, 0.52 / 0.99 dB at 12.5 / 16 kHz (was 3.7 dB); Spring ≤ 0.8 dB to 12.5 kHz, 1.28 dB at 16 kHz (was 5.4 dB). The spec's bounds didn't hold in the top bands (48 kHz one-poles warped near Nyquist): relaxed to 1 dB / 1.5 dB there (maintainer). The Spring test measures the second arrival (the first bypasses the filter).
- R5: Corrugated Drag's ridge phase wraps in `[0, 1)`; the old `f32` position stopped after a few minutes (10-min drone: 2343 → 0 bumps/s), now steady.
- Presets: only the 9 Corrugated Drag presets moved (rounding through the friction loop; seeded −0.77…+0.10 dB, committed, gnu values); Chain Drag Drone +0.16 dB RMS. 17 Corrugated Drag Wiki clips re-encoded (fingerprint). Ordering: applied before `smooth-space-and-width` as this file's order says (the proposal said after; they only share a file). |
| Smooth Space and Width (backlog #6, R1, R2, R3) | `smooth-space-and-width` done (2026-12-02), archived 2026-12-03.
- R1: a Space Mode change crossfades the old and new wets linearly over 20 ms, then clears the old processor in one go (Echo: +57 µs in its block, 0.5 % of a 512-sample block; the sliced clear wasn't needed and wasn't built). A change mid-fade clears the outgoing mode at once. Factory from silence 0.146 RMS → silent; Spring cut step 0.175 → within the tail's own; Echo no longer replays.
- R2: Space Amount uses BODY's 20 ms smoother (≤ 0.05 per sample, was 1.0). Space Amount and Space Mode snap on their first set after `new`/`reset` (the mode's snap wasn't in the design; without it every preset's room faded in).
- R3: the spread's delay and filters always run; the stage fades dry → processed over Width 0–0.05 (smoothstep), bit-identical from 0.05 (0.001 was −3.75 dB from 0; re-entry burst +7.9 dB → ≤ 0.5 dB).
- Bank renders (214) and Wiki clips (511) bit-identical; `space_mode_changes_are_alloc_free` added to `no_alloc`. Wiki: Space and Dispersion (EN + ES). **For `widen-hrtf-spread`:** rewrite `HrtfSpread::process_spread` and keep the fade in `process`. |
| Delay-length glides (backlog #7, O5) | `glide-delay-length-controls` done (2026-12-02), archived 2026-12-03.
- Echo Delay Time (and the synced division), Factory Size and Spring Tank Size glide: a 50 ms one-pole capped at one sample per sample (0–2× real time, tape-like), read through Hermite (echo) or linear interpolation (combs, spring) while moving, snapped to the exact whole-sample delay within 1e-3 samples. Glide state in `f64` (an `f32` one-pole stalled 2–4 samples short). Factory combs and the Spring line are now full-buffer rings read at `write − delay`.
- Jumps (wet step after vs steady): Delay Time 11.6× → < 2.5×, sync 1/8 → 1/4 47× → < 2.5×; Factory Size / Tank Size ≈ 22× / 5× → 1.4–1.9× of the larger steady state. Bound for Size/Tank changed to max(before, settled) (maintainer: the size is the wet gain); tests at 203 Hz (200 Hz hid the echo jumps).
- Glide chosen over a 30 ms two-head crossfade by ear (maintainer; `render_echo_glide_auditions`). Static renders bit-identical at 44.1/48/96 kHz vs a clean tree; 9 libm-free hashes stored (gnu and musl). Bank (214) and clips (511) unchanged. Post-chain benchmarks 0.99–1.05× (noise). Wiki Space page (EN + ES) with the tape-dive tip. |
| Review nits (backlog #8, O8, N1–N5, N7, N8, N10) | `tidy-review-nits` done (2026-12-02), archived 2026-12-03.
- O8: `SpaceMode::from_int` / `PostQualityMode::from_int` beside the enums (Off / Normal fallbacks kept).
- N1–N5, N7: dead `match self.profile`, the six resonator control fields (only tests read them; dropped), `calculate_mode_coefficients` `#[cfg(test)]`, `process_exciter_stereo` inlined, three note-on `set_sample_rate` calls removed, MSEG caches `dt` (rated at note-on and on a rate change, not per sample).
- N8: `URL` `https://corrosion-vst.org/`, `EMAIL` the maintainer's address (VST3 only).
- N10: the post chain's safety clamps documented as guards, not the diode stage.
- 49 render hashes identical to the base commit (tidy scenarios incl. Specialty, Drone, Space × Quality; the 16 exciters). No Wiki change (nothing users hear or see). |
| Post-chain per-sample work (backlog #9, O1–O4) | `trim-post-chain-per-sample-work` done (2026-12-02), archived 2026-12-03.
- O1: the chain's and limiters' `set_sample_rate` only on a rate change (`post_chain_rate`, `limiter_rate`). **Found:** the per-block call re-primed the Space glides, so `glide-delay-length-controls`' glides jumped at the next block in the plugin (Delay Time 14.1×, Factory Size 4.5× through `begin_block`); fixed here, plugin-level tests, noted in that change. The filter refreshes on a Tolerance change: automated Tolerance back to 0 is exact one block sooner (maintainer accepted the difference).
- O2: body constants precomputed (bit-identical); the body rests at BODY 0 and starts from rest (−36 dB in the first 50 ms; kept by ear, maintainer).
- O3: drift refreshed every 4 samples, not 16 (16 moved one 50 ms window 0.119 dB, over the 0.1 dB bound; 4 → 0.046 dB; maintainer).
- O4: `f64` Chebyshev recurrence for moving strike weights (3e-8 at 96 modes; the old `f32` formula 3.7e-5); still positions bit-identical.
- Medians of 5: post chain 0.893–0.925×, wander 0.946×, plugin path 0.982× / 1.009× Render. `sheet_lightning`, the 16 exciters and Space/Quality/BODY automation render identically; bank unchanged. No Wiki change. |
| Internals-wiki findings (backlog #10) | `fix-internals-wiki-findings` done (2026-12-03), archived 2026-12-03. Numbers in its `design.md`.
- Bow ripple: `3150 · bow speed` Hz at every rate (was the folded 48 kHz phase step: 942 / 2959 / 45 041 Hz). Chosen by the maintainer over keeping the folded pitch. 28 bowed presets re-seeded (only those that differ between gnu seeder runs on base and change); 4 leads +9.2 to +13.5 dB of Output; Beam Bow Chorale speed 0.6 (by ear, chord character). 54 Bow clips re-encoded.
- Brush Wire Stiffness: kept as a level control and re-described (help, Wiki, comment). A true high-pass is inert behind the brush's rectifier (maintainer).
- Pos Wander: **rescaled** (maintainer's choice; depth = half the value, whole range acts); old presets, kit pads and projects doubled behind a marker (`position_wander_full_range`), bit-identical (all 214 bank renders). **BREAKING** for its automation. 3 clips re-encoded.
- Web diode dot: `process_block` publishes the meter (Chromium: 1.15 dB on a loud chord, was always 0).
- Limiter switch: Lookahead lines fed in Hard, 48-sample crossfade both ways (maintainer, over clearing): no replay, no dropout.
- Empty Kit preset round-trips as Kit. Drop Envelope Spread 40–1000 ms (its min clip re-encoded).
- 15 stale comments/docs fixed (list rebuilt; the backlog's list didn't exist); `WdfLadderFilter` → `LadderFilter` (`ladder_filter.rs`).
- Wiki: Bow, Wire Brush, Mechanical Linkage, presets, DAW projects, Kit, Troubleshooting, a recipe (EN + ES). |
| Quality switch and stereo Factory room (backlog #11, O9, O10) | `smooth-quality-switch-and-stereo-factory` done (2026-12-03), to archive once the maintainer has listened to the stereo room.
- O9: a Quality change while audio plays crossfades the old oversampling (filter states copied into a preallocated second set) into the new one over 3 ms, before the DC blocker; the first configuration still clears. Switch steps 1.86–6.84× → ≤ 1.04× the step before (200 Hz sine at 0.9 of the ceiling). Fixed-quality renders bit-identical.
- O10 (maintainer, option A by ear): Freeverb-style stereo Factory room, right combs and all-passes +48 samples at 48 kHz; the left is the old room bit for bit. Tail correlation 0.009 (was 1), RMS within 0.02 dB, T30 +3.1 %. Post chain 1.076×, plugin path 0.996× / 1.013× (medians of 5).
- 51 Factory presets re-levelled (gnu base-vs-change diff); `felt_mallet/pipe`'s re-draw isn't this change's and was kept as committed; Boiler Room Kit's pad levels kept (maintainer: the pad leveller doesn't converge, the room moves its pads ≤ 0.7 dB at their levels). 27 Wiki clips re-encoded.
- Wiki: Quality and Space (EN + ES). |
| Quality and held notes (backlog #12, M14) | `m14-quality-reaches-held-notes` done (2026-12-04): **B, kept documented** (maintainer, by ear).
- Measured first: Eco banks are a prefix of Render banks except Plate (grid order) and every object with Damage (companions interleave); keeping the shortest run that holds a fresh note's lowest modes costs ≤ 0.4 dB except Chain (−2.0 to −4.7 dB) and Coil Spring (≤ −1.5 dB).
- Option A was prototyped and auditioned (20 ms fade of the extra modes on a downward switch): 16 held drone voices 256 → 64 modes, 2 s render 0.301 → 0.188 s; Pipe and I-Beam unchanged by ear (−50 to −54 dB difference), Chain audibly different (−16 dB). Declined; prototype removed, no engine change.
- `held_notes_keep_their_mode_count_on_a_quality_change` pins both directions. Spec delta is B's requirement.
- Docs: README, ARCHITECTURE, Internals Modal Resonator and Voices and Polyphony, Wiki Quality CPU tip (EN + ES); M14 decided in the archived review, removed from the backlog. |
| Lorenz foldback (backlog #13, R8) | `decide-lorenz-foldback` done (2026-12-04): **A, the fold kept and documented** (maintainer, by ear, after A/B clips against a monotonic `0.5 + 0.5·tanh(2·(|x| − 0.5))` shoulder).
- Measured first: no factory preset drives the curve past 1.5 with a single note (bank peak 1.12, highest Drive Amount 1.165); at velocity 127, 206 of 214 render bit-identically with either curve, the rest move ≤ 0.008 dB. Chords at Drive 5 reach it (curve input 2.6–2.7; −37 to −46 dB difference at the output). Hot sines through the drive alone differ by −9 to −17 dB.
- No engine change: `tube_saturate`'s doc comment calls the fold intended; `tube_curve_folds_back_as_documented` pins 1.0 at 1.5, 0.845 at 3, 0.712 at 5. The A/B switch and its two render tests were removed after the choice (they're in git); 54 clips in the change's `clips/`.
- Docs: README, ARCHITECTURE, Internals Filter and Drive, Wiki Overdrive (EN + ES, a new "When the curve folds back" section); R8 fixed in the review, removed from the backlog. |
| Spread widens (backlog #14, HRTF mono remix, Spread help) | `widen-hrtf-spread` done (2026-12-05): **A, widen** (maintainer, after A/B clips; first answered B, then "Ensancha sí"). **BREAKING** for the sound of saved projects and Spread automation.
- The spread scales the side by `1 + w` (×2 at 1), no crossfeed; the proximity mid is levelled by 1/0.65 (`MID_LEVEL`), so a mono bass note keeps its level (was −3.75 dB as soon as Width left 0). The fade below 0.05 stays. The design's dry-mid term was dropped (comb filter).
- Side/mid of stereo noise, Spread 0 → 1: was −6.0 → −12.0 dB (narrowing), now rises +11.6 dB. The voice mix reaching Spread is near mono (side 15–60 dB under the mid), so on the bank the audible change is mostly the +3.6 dB level the reseed took back; WIDTH makes the stereo, Spread stretches it.
- Presets re-levelled at their committed seed tries (curated Output −2.6 to −5.2 dB, median −3.6; all character checks pass); the seeder's chaotic re-draws (gnu and musl, on the unchanged engine too) not taken. Kit pads −3.7 dB exactly (the pad leveller doesn't converge). 511 clips regenerated.
- Tests: `spread_width_never_narrows_the_image`, `spread_keeps_the_mono_low_end_level`, `spread_keeps_a_mono_input_mono`, `the_side_rises_with_width`. R3's bit-identity scenario now pins the processed spread.
- Wiki: Dispersion, How it sounds, DAW projects, Troubleshooting (EN + ES); help text. Archive after the maintainer has listened to the reseeded bank. |
| Damage rattle per channel (backlog #15, M17) | `m17-decorrelate-damage-rattle` done (2026-12-05): **A1, decorrelate** (maintainer, after A/B clips).
- The stereo path's rattle: one gate from the mono level (`rattle_gain`), an independent noise per channel (right: `salted(seed, 1)`). Bowed Tank, Damage 6: L/R correlation 1.000 → −0.014, per-channel RMS within 0.02 dB. Damage 0 and the mono path bit-identical.
- Measured first: the rattle sits 47–60 dB under the note everywhere; on a bowed Plate the gate never opens, so the spec's scenario moved to a bowed Tank and records the rattle inside the voice (bounds unchanged).
- 7 experimental presets re-levelled (≤ +0.23 dB, base vs change on musl at committed tries); Rust Belt Kit kept. 6 clips re-encoded.
- Wiki: Damage (EN + ES). Archive after the maintainer has listened to the damaged presets. |
| Drone loop restart (backlog #16, R6) | `decide-drone-loop-step` done (2026-12-05): **A, a 2 ms glide** (maintainer, after A/B clips of 2, 5, 10 ms, no forced loop, and keeping the jump).
- Every MSEG loop restart (Drone's forced Decay → Sustain, user Forward loops) glides linearly to the restart stage's start level over `LOOP_RESTART_GLIDE` (2 ms, a duration) instead of jumping: step 0.223 → 0.0023, pulse rate and depth kept (period +2 ms). No glide when the level doesn't change; a note-off mid-glide releases from the glide's level.
- 5 / 10 ms rejected: friction drones lose level (Chain Drag Drone −6.7 / −9.7 dB) as the bow settles; dropping the forced loop: Bowed Beam Drone −16.5 → −29.5 dBFS.
- 28 presets re-levelled at committed tries (base vs change on musl): bowed chords +2.0 to +4.8 dB of Output, Chain Drag Drone +4.8 dB; Beam Bow Chorale's bow speed 0.6 → 0.7 (its I-Beam mode near 2.56 kHz came back, 31 cents). 22 clips re-encoded; `loop_output_matches_golden` re-captured.
- Wiki: Drone, Envelopes, DAW projects, Troubleshooting, a recipe number (EN + ES). The Forward ⓘ text ("jumps back") is fixed with `mseg-pingpong-loop`. Archive after the maintainer has listened to the bowed chords (the Spring Pad recipe's "before" is about 4 dB quieter and brighter). |
| Ping-Pong loop (backlog #17, MSEG PingPong) | `mseg-pingpong-loop` done (2026-12-05): **implement** (maintainer, after A/B clips).
- Ping-Pong plays the stages from Loop Start up to the one before Loop End, then the same stages backward (each mirrored in time), then forward again, turning where the levels meet: no jump and no restart glide. Forward and Off bit-identical (their golden rows hold); only Ping-Pong's row re-pinned. Drone still forces Forward 3 → 4.
- Trap measured: on friction the default 3 → 4 triangle can stall the bow (default Bow patch −11.4 → −28.6 dBFS); 1 → 3 at the default stage times flutters (about 0.14 s per cycle) 1.8 dB louder; a slow climb stalls it again. The Wiki warns and suggests short stages or Forward.
- 2 experimental presets re-levelled (≤ +0.10 dB: the others turn after the leveller's window); 1 clip re-encoded (`loop_mode/max`). Help texts for Forward ("swings back in 2 ms"), Ping-Pong and End; guide data exported. The seeder now writes `#[allow(clippy::approx_constant)]` above `LEVELS` (a level of 0.318 read as 1/π).
- Wiki: Envelopes, Drone, DAW projects, Preset files, Troubleshooting (EN + ES). Not BREAKING; old Ping-Pong patches sound different (not migrated). Archive after the maintainer has listened to a Ping-Pong friction patch. |
| Env Amount as depth (backlog #18) | `env-amount-flat-envelope` done (2026-12-06): **blend** (maintainer, after A/B clips).
- The MSEG shapes the level first, `a · level + (1 − a) · g` (`g` a flat gate rising with Onset, then 1 while held), then applies velocity's gain; Release ramps from the shaped level. At Env Amount 1 bit-identical (every loop configuration against the old law behind `MSEG::legacy_env_gain`; 16 exciter render hashes).
- Below 1 friction notes get **louder**, not quieter: the flat push holds full force while the default envelope sits at Sustain 0.5 (Env Amount 0: Bow · Plate +9.4 dB, Corrugated Drag · Pipe +13.6 dB over 1). 0 now plays instead of silence.
- The 45 experimental friction presets below 1 re-levelled at committed tries, all quieter (30 by < 3 dB, `bow/taut_cable` −21.7 dB); no curated preset or kit moved. 2 clips re-encoded (Gentle Release recipe). **Found:** the six Gesture Modifier clip rows render on Hand Strike, which ignores them, so they sound identical; `scope-gesture-modifiers` made them act on Hand Strike instead.
- Help text and guide data; Wiki Gesture Modifiers, Envelopes, Bow, DAW projects, Preset files, Troubleshooting (EN + ES); ARCHITECTURE, Internals, README, backlog. Not BREAKING for automation, but a sweep down now flattens instead of fading. Archive after the maintainer has listened to a low-Env-Amount friction patch. |
| Gesture Modifiers on every family (backlog #19) | `scope-gesture-modifiers` done (2026-12-06): **act on AD and ADSR** (maintainer, over hiding the panel for non-friction exciters). **BREAKING** for the six parameters' automation on Hit and Specialty patches.
- `EnvShape` (`src/voice/envelope.rs`) gives the AD and ADSR the MSEG's laws: time scale, velocity gain, Env Amount's blend with a held flat push (a hit then rests at `1 − a` until note-off, new `Rest` phase), Release from the shaped level. AD peak `0.5 + 0.5·vtp`; ADSR peak `1 − (1 − S)·(1 − vtp)` (maintainer: with the AD's law the default peak sat on the default Sustain and Env Decay stopped acting). Curve bends the falls, and the attacks only above 0 (maintainer, after the A/B: Curve −1 silenced Hand Strike, −60 dB).
- Neutral values (Env Amount 1, Vel To Peak 1, Global Time 1, Vel To Level 0, Vel To Time 0, Curve 0) bit-identical to the old AD and ADSR (in-test copies, note-offs in every stage). Old presets, kit pads and projects with a Hit or Specialty exciter load at them (`migrate_gesture_modifiers`, `migrate_host_gesture_modifiers`, marker `gesture_modifiers_all_families`); legacy corpus 50/50 bit-identical.
- At the defaults a Hit or Specialty note at velocity 100 is 0.3–3.4 dB quieter and follows velocity. 132 presets re-levelled at committed tries (musl base vs change; 34 curated −0.43 to +4.42 dB of Output, 98 experimental); kit pads moved by the change's own shift (−2.6 to +6.6 dB, median +1.2; the pad leveller doesn't converge). Beam Anvil Damping 0.7 → 0.8 (its decay check, maintainer). `excess_drive_is_reduced_not_clipped` 3 → 5 dB (maintainer). Knife-edge fixture → `metal_chain/plate` try 0. 511 clips regenerated: the six Gesture Modifier rows now differ.
- `gesture_modifiers_act_on_struck_and_specialty_notes` (Vel To Peak on the jet at Sustain 0.3, maintainer); help texts say "force envelope".
- Wiki: Gesture Modifiers, Envelopes, Editor, How it sounds, MIDI, DAW projects, Preset files, Troubleshooting (EN + ES); Internals, ARCHITECTURE, README (also its stale Env Amount line), backlog. Archive after the maintainer has listened to the struck and specialty presets. |
| Default-patch decay (backlog #20) | `default-patch-decay` done (2026-12-06): **defaults BODY 0 and Output +20 dB** (maintainer, on the numbers; no A/B clips).
- Measured first: the plateau wasn't the voice (it decays 6.4 dB/s from the strike) but the FEM body's ±1 safety clamp. On the default note the body sat there 86 → 21 % of each half second for 2.5 s, a near-square wave 20 dB over the dry note, so C4 fell 0.2 dB in its first second. Lowering BODY only scales it.
- Options: the defaults (chosen); 20 dB less into the body (202 presets re-voiced); keep it.
- Now C2–C5 at velocity 100 fall 6.4 dB in the first second, at the old loudness within 0.4 dB. A hard strike's first peak reaches the diode and the limiter (pre-limiter 1.33 at velocity 127).
- No preset moved: `presets::factory::base` pins BODY at `BANK_BASE_BODY` 2.62. Presets and host states without `body`/`output` load 2.62 / 0 dB (`migrate_default_patch`, `migrate_host_default_patch`).
- Two chain tests set the old values explicitly. The Chassis Material/Volume clips open BODY 2.5, Analog Ceiling's push Output +30 dB, and Surface Grit's minimum is declared `QUIET`.
- 511 clips regenerated; header and editor screenshots retaken.
- Wiki: Your first note, Dispersion and BODY (the clamp), Output and Width, Output chain, Randomizer, Preset files, Troubleshooting (EN + ES); Internals, ARCHITECTURE, README, backlog. Archive after the maintainer has listened to the new default note. |
| Bow stick-slip (backlog #21) | `bow-stick-slip` closed (2026-12-23): **declined, the sliding bow stays** (maintainer, on the numbers; no clips).
- The prototype solved the friction against the surface each sample. It stuck 17–66 % of the time but slipped at a high mode's rate, not once per period, and 8 of 12 object and key pairs had a low peak within 20 dB of the fundamental. Force, strike position, governor off, 4× modes and a hair filter didn't fix it.
- Prototype removed (it's in `2b78ad9`); no sound, preset or clip change. `the_default_bow_always_slides` pins the sliding bow; spec delta in `friction-exciters`.
- Wiki Bow page (EN + ES) says the bow slides, and why; Internals, ARCHITECTURE, README, backlog. Archived 2026-12-23. |
| Release Snap (backlog #22) | `add-release-snap` done (2026-12-23): **default 1, today's release** (maintainer, on the numbers and clips).
- New host parameter Release Snap ("Snap", friction MSEG panel). While held the voice tracks the push under 20 Hz; after note-off a share `1 − snap²` of it leaves over 1.5 s, so the spring keeps `snap²` of its size. The designed law (ramp length) wasn't monotonic. At 1 bit-identical (16 exciter render hashes).
- Default patch, held 3 s, 0.5 s tail over the held level: Bow · Pipe +14.8 → −5.4 dB, Bow · Chain +22.4 → −11.2 dB. Taut Cable goes the other way (+3.5 → +6.1 dB: it grows while pushed) and is exempt from the spec's bound (maintainer).
- 5 presets at Release Snap 0 (Bowed Cable Sub, Pipe Bow, Bowed Spring and Bowed Beam Leads, Bow · Coil Spring); a bank test holds friction presets within 6 dB at velocities 100 and 127. No level moved. Old presets, pads and projects load at 1.
- 3 clips added, 3 re-encoded. **Found:** six Felt Mallet and three Pneumatic Jet experimental presets jump +9 to +35 dB at note-off; in the backlog.
- Wiki: Envelopes, the three exciters, Drone, Recipes, Glossary, Troubleshooting (EN + ES). Archive after the maintainer has listened to the five presets. |
| Mono and stereo render paths (backlog #23, O7) | `merge-mono-stereo-render-paths` done (2026-12-23), archived 2026-12-23 (no delta specs).
- `Voice::render_frame` (generic over `Frame`) and `ModalResonator::run_modes` (over `ModeSum`) are the one pipeline behind `process_sample` and `process_sample_stereo`.
- 224 render hashes equal the base's (`print_render_path_hashes`: both paths, widths 0, 0.5, 1, 48 and 96 kHz); benchmarks 0.93–1.03× (medians of 5, interleaved).
- The mono and stereo gain orders differ by a last bit; both kept. No stereo twins added: the 16-voice benchmarks already ran the stereo path. |
| Largest source files (backlog #24, O6) | `split-largest-source-files` done (2026-12-23), archived 2026-12-23 (no delta specs).
- Every inline test module of `lib.rs`, `voice/mod.rs`, `core.rs`, `params.rs` and `editor.rs` is a file of its own, at the same module path (`src/tests/` for `lib.rs`).
- `editor.rs` is split by panel (`src/gui/editor/`), `voice/mod.rs` into `envelope.rs`, `expression.rs` and `render.rs`, `params.rs` into `src/params/enums.rs` and `constructors.rs`. The roots keep their paths; `core.rs` keeps its hot loop whole.
- Same test lists, render hashes identical, CPU within noise; the web app builds. |
| Test infrastructure (backlog #25) | `add-test-infrastructure` done (2026-12-23), archived 2026-12-23. No engine, editor or sound change.
- `tests/daw/reaper-smoke.sh` with REAPER 7.85: loads the CLAP, renders, saves, reopens, reads Rust back; 2.2 s. A muted build, one that forgets a parameter and a corrupt library each fail naming the step; 77 = skipped. Local only.
- `web/scripts/visual.cjs`: four editor views against `tests/fixtures/visual/`, in CI's `web` job. Same build 0.000 %, a column 4 px lower 2.97–3.72 %, limit 0.2 %. Compared in Chromium, no npm packages.
- `scripts/bench_baseline.py save|compare`: medians of 5 per machine, flags over 1.25×, and measures disturbed or slower benchmarks again before judging. Two compares on the same tree 0.87–1.06×, nothing flagged; a slowed benchmark flagged.
- **Found:** a vertical fader's thumb covers its label at the maximum (Snap's always, at its default); fixed by `keep-fader-thumb-off-labels`. |
| Felt Mallet release (open bug #1) | `ease-felt-mallet-release` done (2026-12-23), archived 2026-12-23: **A, Env Amount 1 on three presets** (maintainer, after clips of A and of a Release Snap prototype, B).
- Tail over the held level: Tank +12.9 → −4.5 dB, I-Beam +22.2 → −0.2, Taut Cable +21.9 → −6.4. First second within 0.3 dB; Output −0.024, +0.02, −0.094.
- The release test covers all 204 non-kit presets (`presets_release_near_their_held_level`).
- **Found:** below Env Amount 1 the resting mallet mutes the held note (20–50 dB) and the object rings on release; user patches keep it; in the backlog.
- Wiki: Felt Mallet, Gesture Modifiers, Troubleshooting (EN + ES); Internals, README. |
| Fader thumbs (open bug #3) | `keep-fader-thumb-off-labels` done (2026-12-23), archived 2026-12-23. Editor only; no value, range or sound change.
- A vertical fader's thumb stays inside its track, so Snap's label reads at its default. Drawing, dragging and clicking share `ThumbTravel`; the ends are still exact.
- Tested by drawing the fader at 50–150 % and reading the rectangles back. `tests/fixtures/visual/` and two Wiki screenshots (`editor`, `exciter`) retaken: only the thumbs moved. Not checked in a DAW. |
| Loaded preset's name (open bug #4) | `show-loaded-preset-name` done (2026-12-23), archived 2026-12-23. No sound change.
- `CorrosionParams::loaded_preset` (`#[persist = "loaded-preset"]`, folder and name) is what the browser shows; `selected_preset` is an `Option` looked up from it each frame. With none: "Init" at the defaults, "Unsaved sound" otherwise. Old projects show one of those (`forget_host_loaded_preset`).
- The web app keeps the name with its session. REAPER smoke test passed; the name wasn't looked at in a DAW window.
- Wiki: Browse and save, Editor, DAW projects, Troubleshooting (EN + ES); four screenshots and the visual references retaken. |
| Felt Mallet lets go (open bug #2) | `let-the-felt-mallet-leave` done (2026-12-23), archived 2026-12-23: **A** (maintainer, after clips). Old patches with a Felt Mallet below Env Amount 1 change, with no migration.
- When its fall ends the envelope goes straight to Release (`process_force_envelope`), key held or not. Default Tank at Env Amount 0.9: second held second −92 → −42 dBFS, no ring at note-off.
- 16 exciter hashes, every kit and all 514 clips identical. Plate, Sheet Metal and Industrial Cog re-levelled (+0.2 to +1.0 dB) and lose most of their sustain; Pipe keeps its level (a knife edge on the base too).
- Wiki: Felt Mallet, Gesture Modifiers, Envelopes, DAW projects, Troubleshooting (EN + ES). |
| Drum pad levels (open bug #5) | `converge-drum-pad-levels` done (2026-12-23), archived 2026-12-23: **soft balance** (maintainer, after two rounds of clips).
- `level_pad` bisects over −40…+60 dB: within 0.2 dB of the target from any start (it used to stop up to 3.4 dB short).
- An even RMS target left the kicks low and the hats loud to the ear, so `role_level_db` moves it by role: kick +2 dB, hats and ride −4, crash −2.
- 10 kits re-levelled, no other preset; `every_drum_pad_sits_at_its_roles_level` pins them. 10 clips re-encoded. Saved kits keep their levels.
- Wiki: Kit, Troubleshooting (EN + ES). |
| Preset seeder (open bug #6) | `make-preset-seeder-reproducible` done (2026-12-23), archived 2026-12-23. No preset or sound change.
- `seed_presets` starts from the stored seeds and levels and changes only what moved (`src/presets/factory/reseed.rs`). On an unchanged tree gnu and musl keep 214 of 214 and write the same `levels.rs`; before, gnu rewrote 20 presets and re-drew five.
- The band is 0.1 dB plus the preset's own instability, at most 2 dB (maintainer; the larger of the two was too narrow for two presets on gnu). A stored draw on a knife edge only gets a warning.
- A Hard Mallet 1 dB louder moves only presets and pads that use it. `--check` and `--redraw <exciter>/<object>` replace two test tools.
- Waiting on the maintainer: `--check` on Windows. |
| Output meter, OUTPUT fader, CUTOFF knob (maintainer request) | `output-meter-and-fader-taper` done (2026-12-24), to archive once the maintainer has seen it in a DAW. No sound change (48 render hashes identical, CPU within noise).
- The header's OUTPUT fader follows Output's taper (0 dB at 57 % of its travel, was 1 %). OUTPUT, WIDTH and BODY show their value and drag ten times finer with Shift.
- Two bars beside OUTPUT: peak level after the limiter, −60 to 0 dBFS, 20 dB/s fall, yellow → red while the output limiter cuts (full at 6 dB). `dsp::OutputMeter` (`src/dsp/meters.rs`, with `DiodeMeter`); the web `Report` is 36 bytes.
- The CUTOFF knob follows its taper too (5 kHz at half its turn, was 25 %), in its own commit.
- Wiki (EN + ES): it said OUTPUT drives the diode stage; it drives the limiter. |

**Archived:** `h01`–`h14`, `resolve-exciter-tradeoffs` and `stabilize-mallet-and-grinding-contact` (2026-11-08); `m03-m20-start-at-host-rate-and-report-latency`, `m13-sustain-pedal-and-panic`, `m07-m08-interpolate-echo-and-tidy-spread`, `m06-m09-smooth-starvation-and-oversample-clipper` and `fix-rust-damage-heat-response` (2026-11-09); `m01-m04-m05-clarify-parameters`, `block-voice-mix-dc`, `add-asymmetric-diode-stage`, `add-parameter-tooltips`, `m12-per-note-expression`, `m10-m18-tidy-dead-code-and-docs`, `add-editor-keyboard`, `reorganize-factory-presets`, `fix-pneumatic-jet-saturation` and `per-key-kits` (2026-11-10); `extend-ci-windows-linux-macos`, `add-web-app`, `add-site-shell`, `add-user-guide`, `fix-inert-controls` and `add-preset-import-export` (2026-11-15); `add-internals-wiki` and `replace-editor-fonts` (2026-11-19); `harden-preset-file-input`, `fix-test-and-ci-scripts`, `rate-invariant-spread-and-ridge-wrap`, `smooth-space-and-width`, `glide-delay-length-controls`, `tidy-review-nits` (no delta specs), `trim-post-chain-per-sample-work` and `fix-internals-wiki-findings` (2026-12-03); `m14-quality-reaches-held-notes`, `decide-lorenz-foldback`, `bow-stick-slip`, `merge-mono-stereo-render-paths`, `split-largest-source-files` (the last two without delta specs), `add-test-infrastructure`, `ease-felt-mallet-release`, `let-the-felt-mallet-leave`, `keep-fader-thumb-off-labels`, `show-loaded-preset-name`, `converge-drum-pad-levels`, `make-preset-seeder-reproducible` and `patch-guide-css-dependencies` (2026-12-23). They are in `openspec/changes/archive/`, and their delta specs are synced into `openspec/specs/` (44 capabilities; `voice-mix-dc`, `diode-stage`, `host-parameters`, `note-expression`, `editor-keyboard` and `factory-preset-bank` new on 2026-11-10; `continuous-integration`, `web-app`, `site-shell`, `user-guide`, `guide-audio-clips` and `control-response` new on 2026-11-15; `developer-wiki` and `editor-fonts` new on 2026-11-19; `friction-exciters` new on 2026-12-03; `daw-smoke-tests`, `gui-visual-regression`, `benchmark-baselines` and `force-envelopes` new on 2026-12-23). The diode stage's knee and its Softness/Asymmetry defaults were approved by ear (maintainer, 2026-11-25). Every review finding's change is archived. **Active:** `write-user-guide-content` (written, waiting on the maintainer's Spanish review), `refine-wiki-naming-and-clips` (done, to archive after it), `fix-specialty-adsr-release` (done 2026-11-30, waiting on the maintainer's listen) and `fix-web-canvas-dpr` (done 2026-12-01, waiting on the maintainer's HiDPI check) and `smooth-quality-switch-and-stereo-factory` (done 2026-12-03, waiting on the maintainer's listen to the stereo room) and `widen-hrtf-spread` (done 2026-12-05, A; waiting on the maintainer's listen to the reseeded bank) and `m17-decorrelate-damage-rattle` (done 2026-12-05, A1; waiting on the maintainer's listen) and `decide-drone-loop-step` (done 2026-12-05, A at 2 ms; waiting on the maintainer's listen to the bowed chords) and `mseg-pingpong-loop` (done 2026-12-05, implemented; waiting on the maintainer's listen) and `env-amount-flat-envelope` (done 2026-12-06, blend; waiting on the maintainer's listen) and `scope-gesture-modifiers` (done 2026-12-06, act on AD/ADSR; waiting on the maintainer's listen to the struck and specialty presets) and `default-patch-decay` (done 2026-12-06, BODY 0 / Output +20 dB; waiting on the maintainer's listen to the new default note) and `add-release-snap` (done 2026-12-23, default 1; waiting on the maintainer's listen to the five eased presets) and `output-meter-and-fader-taper` (done 2026-12-24; waiting on the maintainer's look in a DAW). **Proposed (2026-11-28):** 25 changes covering the whole backlog except the deferred features and the browser name; apply them in the order of "Execution order for the backlog changes" below. All 25 are done. **Proposed (2026-12-23):** seven changes, one per open bug, in the order of "Execution order for the open bugs" below; all seven are done and archived. **Next:** the maintainer runs `seed_presets --check` on Windows, then the listening checks and archiving. CI run times are in the archived extend-ci change's `design.md`; `no_alloc` runs on Windows too, with `the_checker_is_armed` proving the checker is installed. A new change syncs its specs on archive as usual (`/opsx:archive`).

### Execution order for the M changes (and two feature changes)

Apply them one at a time, in this order, each closed out (tests, docs, review status, this file) before the next. The order puts cheap host fixes first and the BREAKING change late, and keeps changes that touch the same code apart.

| # | Change | Findings | Notes |
|---|---|---|---|
| 1 ✅ | `m03-m20-start-at-host-rate-and-report-latency` | M3, M20 | Latency at `initialize`; voices rated before they play. No sound change at 48 kHz. Stop and ask if an exciter turns out to depend on the rate at trigger time. |
| 2 ✅ | `m13-sustain-pedal-and-panic` | M13 | CC64, CC120 (5 ms panic fade in the output path), CC121, CC123; new stealing tier. |
| 3 ✅ | `m07-m08-interpolate-echo-and-tidy-spread` | M7, M8 | Echo sound changes; the spread stays bit-identical (maintainer's choice). |
| 4 ✅ | `m06-m09-smooth-starvation-and-oversample-clipper` | M6, M9 | Half-band IIR clipper (maintainer's choice). Bias Starvation also rescaled to act across its range. The clipper clips at the ceiling ÷ 1.3 when oversampling (headroom for the hard clamp) and delays 4–5 samples, unreported. Alias −51 dB Normal, −76 dB Render; CPU within noise (Normal 1.031×, Render 0.992×, median of 5). |
| 5 ✅ | `m01-m04-m05-clarify-parameters` | M1, M4, M5 | Onset Level with preset and host migrations (default renders bit-identical, all 16 exciters); unique names; Output in dB, +40 dB kept (0 dB at 57.5 % of the travel, −20..+6 dB over 18.9 %). **BREAKING** for Output automation. Factory presets regenerated. |
| 6 ✅ | `block-voice-mix-dc` | (found by the diode stage) | The voices carry a static modal deflection under one-signed forces (bow, mallet). A 10 Hz second-order Butterworth high-pass per channel on the voice mix, before the master drive (`dsp::StereoDcBlocker`, `f64` state). The designed 5 Hz one-pole missed both DC bounds (maintainer's choice, held-bow bound relaxed to < 2 % of RMS). 30 Hz −0.05 dB; strike's 20 ms mean −16.6 dB; presets with ≥ 1 % DC power 21 → 1 (Asymmetry 0); CPU noise. `preset_levels_are_sane` fails (3 presets 13.6–15.3 dB under the median); no level pass, the presets are placeholders. |
| 7 ✅ | `add-asymmetric-diode-stage` | (maintainer request) | The clipper as a feature: tanh knee per polarity (`w = 0.8·softness`), new Diode Asymmetry (default 0.25, `L₋ = L·2^(−a)`, 2 Hz whole-signal DC blocker faded in by `a`), limit ceiling ÷ 1.3 in every mode (Eco too), 513-point tanh table, the brickwall panel's red dot as a diode meter (`DiodeMeter`). Alias Normal −67.0, Render −105.0 dB; CPU 1.030× / 1.003×. Older presets and projects migrate to Softness 0 / Asymmetry 0. **BREAKING** for Softness automation. After `block-voice-mix-dc` its blocker moves preset RMS ≤ 0.4 dB, so it keeps filtering the whole signal. `preset_levels_are_sane` still fails on 3 placeholder presets (no level pass). Its `output-clipper` delta modifies the spec m06 created (archived). Judge the knee by ear before archive. |
| 8 ✅ | `add-parameter-tooltips` | (maintainer request) | Done: help in one table keyed by label (`help_for`), not per-spec fields (As built, for speed); coverage, hover and per-scenario tests (run red against mutations), plus a guard on slot labels shared between models; no label shortened. Checked in REAPER at 75 %: badges legible, tooltips open on the badge. GUI only: ⓘ badge (painted 1 px circle and "i" in `MUTED_GREY`) right of each label, hover on the badge only, 1–2 sentences; selector help is a removable trial. After m01 and the diode stage so texts use the final names and controls. |
| 9 ✅ | `m12-per-note-expression` | M12 | Voice-ID addressing (`NoteAddress`; ID first, else key and channel; a reused ID picks the held note, then the newest), PolyTuning on top of the channel bend, Choke as a 2 ms linear fade. Plain-MIDI renders bit-identical (16 exciters); CPU within noise (0.99–1.03×). Plain-MIDI note-offs now also match the channel. Channel MPE out of scope. |
| 10 ✅ | `m10-m18-tidy-dead-code-and-docs` | M10, M11, M14, M15, M17, M18 | One constructor per parameter (136 generated in `params.rs`, shared with `Preset::into_params`; preset-built parameters display like the live ones); `exciter_force` removed (the bus stays bidirectional: displacement and velocity feed back); redundant `active = false` removed; rattle naming; exciter range 1–16 and the Hand Strike fallback documented and tested; quality-mode timings documented; `dsp` re-export dropped; old review archived. Render hashes unchanged. Also marks M2 and M19. |
| 11 ✅ | `add-editor-keyboard` | (maintainer request) | Done, archived. A piano strip (C3–C6) pinned under the panels' scroll view (`render_window_body`; window 810×630 at 75 %, panel layout unchanged via `BASE_LAYOUT_HEIGHT`): mouse with velocity by height, drag glissando; computer keys `A W S E D F T G Y H U J K` for C4–C5. **As built (maintainer's choices):**
- Keys match **by letter**, because egui-baseview reports no physical key.
- Keys play only while the window is focused **and the pointer is over the editor**, and not while the preset name is being typed. baseview reports focus loss only on macOS; the pointer leaving releases held notes and clears egui's `keys_down`.
- X11 auto-repeat key-up/key-down pairs are coalesced into one repeat (`key_actions`).

Notes go through a lock-free SPSC ring (`src/gui_notes.rs`) drained after `begin_block` into `handle_note_event` as channel-0 notes. A close is seen by the audio thread on `editor_state.is_open()`'s falling edge. The held-key mask is published per block. Checked in REAPER (Linux): the stuck note is fixed, held keys don't retrigger, and closing the window with a note held releases it. 18 + 5 + 16 tests plus no_alloc, each red against its mutation. |
| 12 ✅ | `reorganize-factory-presets` | (maintainer request) | Done, archived (2026-11-10).
- 204 presets: `bass`, `lead`, `chords`, `drones`, `percussion` (12 each, by hand) plus `experimental` (16 × 9, seeded, every parameter varied). Built in `src/presets/factory/`, written by `seed_presets`, stored levels in `levels.rs`.
- Levelled to `TARGET_RMS` 0.13 at velocity 100, capped for headroom at 127 (maintainer's choice). The floor also rejects presets more than 12 dB under the target at 127; one re-draw left (`stiff_point_scrape/coil_spring`, chaotic stick-slip).
- `preset_levels_are_sane` now renders the held note (≤ 1 % over the threshold) and passes. Releasing Bow, Stiff Point Scrape or Corrugated Drag snaps the object free, up to +30 dB on the default patch (+37 dB in the bank): a feature (maintainer; Release Snap bounds it since `add-release-snap`).
- Browser with submenus, arrows within the folder, Save into user subfolders (never factory), Open folder; checked in REAPER (Linux).
- Open: the chord flatness bound (< 0.1) never binds (max 0.031); keep or replace, maintainer's call.
- **Found here:** `fix-pneumatic-jet-saturation` (done, archived). The jet's `v² − chaos·v³` stalled to silence above `1/chaos`, so loud notes or high Air Pressure went silent. It now holds its peak above `2/(3·chaos)`; default velocity-100 notes are bit-identical. A full-range sweep (`print_velocity_sweep`) found no other parameter that silences full velocity; Env Amount 0 silences friction exciters (tooltip says "flattens"), in the backlog. |
| 13 ✅ | `per-key-kits` | (maintainer request) | Done, archived (2026-11-10).
- **BREAKING:** Kit mode is an AFX-style kit: each key plays its own pad (every voice parameter, plus tune ±48 st and a level), keys without a pad are silent, the slot mapping (`note_to_kit_object`) is gone. Old Kit presets and projects load as Tonal.
- `src/kit/`: `KitPad` (values by parameter ID) → `Pad` (`note_setup`); seqlock `KitTable`, rebuilt in `initialize` (nih-plug calls it after a state restore). The pad voice starts at `key + tune` into the bank (bit-identical to a live note there), skips live controls, and its level is a gain after the voice clamp (`pad_gain`, mono and stereo).
- Editor: strip 36–84, kit bar (Assign, Clear, Tune, Full keyboard), zone 36–59 greyed outside; computer keys 36–48 in Kit mode. Assign's tune keeps the last auditioned pitch (empty Kit keys don't count).
- 10 factory drum kits (`drums.rs`, 12 GM pads, role-tuned), each pad levelled alone (`PAD_LEVELS`, −40…+60 dB: one-shot hats need up to +56.7 dB to reach the 2 s floor). Tonal/Drone: all 204 presets bit-identical; pad note-on 0.89–0.97× a live one.
- Checked in REAPER (Linux, 75 %): load, select, play, Assign, preset and project round trips, old Kit project → Tonal. |

### Execution order for the backlog changes (proposed 2026-11-28)

Apply them one at a time, in this order, each closed out (tests, docs, review status, this file) before the next. Critical and input fixes first, then the post chain in the order its changes depend on each other, then the decide-by-ear sound changes (each starts with an A/B gate for the maintainer), and the mechanical refactors last so they move settled code. Each change's `design.md` names the changes it must follow.

| # | Change | Findings | Notes |
|---|---|---|---|
| 1 ✅ | `fix-specialty-adsr-release` | C1, N6 | Done (2026-11-30): Release ramps from the note-off level (`adsr_release_from`); held-in-Sustain notes bit-identical (16 render hashes); no preset level moved. Also fixed: kit hits shorter than Attack + Decay on the Junk Percussion Kit's Particle Rain snare rained forever. 4 Wiki clips re-encoded. Archive after the maintainer listens to the specialty releases. |
| 2 ✅ | `harden-preset-file-input` | R7, N9, N11 | Done (2026-11-30): pad level clamped to −60…+72 dB; a non-finite pad value loads at its default (maintainer's choice), a pad the loader rejects leaves its key empty and logs it, no panic; files over 4 MB refused unread. No sound change (120 factory pad gains identical). |
| 3 ✅ | `fix-test-and-ci-scripts` | Testing backlog | Done (2026-12-01): `render_presets` renders all 214 presets by default (`<folder>__<name>.wav`); `nightly` needs `[bundle, web, guide]`; `tests/daw/` placeholders deleted; `verify-local.sh` runs CI's Linux checks job (adds `no_alloc`, docs `-D warnings`, bench compile; 332 → 336 s warm) and names what it skips. |
| 4 ✅ | `fix-web-canvas-dpr` | Web canvas DPR | Done (2026-12-01): cause was eframe taking the buffer from `devicePixelContentBoxSize` and the scale from `devicePixelRatio`, which headless Chromium reports inconsistently; the editor now sets the buffer to CSS × ratio every frame and sizes the canvas in CSS px (maintainer's choice: defensive fix). `dpr.cjs` (ratios 1, 1.5, 2) in CI's `web` job. Real HiDPI screen and real Ctrl +/− not checked. |
| 5 ✅ | `rate-invariant-spread-and-ridge-wrap` | R4, R5 | Done (2026-12-02): spread proximity and Spring dispersion via `rate::smoother`, bit-identical at 48 kHz (top-band bounds relaxed by the maintainer); Corrugated Drag's wrapped ridge phase (the old position stopped after minutes). 9 drag presets re-levelled, 17 clips re-encoded. |
| 6 ✅ | `smooth-space-and-width` | R1, R2, R3 | Done (2026-12-02): 20 ms Space mode crossfade then a one-shot clear (+57 µs worst, Echo); Space Amount smoothed like BODY; first sets snap; Spread Width fades in over 0–0.05. Bank renders and all 511 clips bit-identical. |
| 7 ✅ | `glide-delay-length-controls` | O5 | Done (2026-12-02): Delay Time / sync, Factory Size and Tank Size glide (50 ms, ≤ 1 sample per sample, exact settle); glide chosen over crossfade by ear (maintainer). Static renders, bank and clips bit-identical. |
| 8 ✅ | `tidy-review-nits` | O8, N1–N5, N7, N8, N10 | Done (2026-12-02): enum `from_int`s, dead code and per-sample rate calls removed, MSEG `dt` cached, vendor `URL`/`EMAIL` set (maintainer's address), safety clamps documented. 49 render hashes identical. |
| 9 ✅ | `trim-post-chain-per-sample-work` | O1–O4 | Done (2026-12-02): rate-only reconfiguration (which also made #7's glides reach the plugin), body precompute and rest at BODY 0 (kept by ear), drift every 4 samples (maintainer), `f64` recurrence for moving weights. Post chain 0.89–0.93×. |
| 10 ✅ | `fix-internals-wiki-findings` | Internals-wiki bugs and stale docs | Done (2026-12-03): ripple in Hz (K·v), Wire Stiffness re-described as a level, Pos Wander rescaled (BREAKING for automation), web diode dot, limiter switch, empty kit, Drop Envelope Spread, stale docs, filter renamed. Decisions in its `design.md`. |
| 11 ✅ | `smooth-quality-switch-and-stereo-factory` | O9, O10 | Done (2026-12-03): 3 ms crossfade on a Quality change (switch steps ≤ 1.04×); stereo Factory room (option A, maintainer), left channel bit-identical. 51 Factory presets re-levelled, Boiler Room Kit's pads kept (maintainer), 27 clips re-encoded. Archive after the maintainer listens. |
| 12 ✅ | `m14-quality-reaches-held-notes` | M14 | Done (2026-12-04): B, kept documented (maintainer, after an A/B of a prototype: A cut a held drone's CPU 0.301 → 0.188 s but changed Chain's timbre). Pinned by `held_notes_keep_their_mode_count_on_a_quality_change`; no engine change. |
| 13 ✅ | `decide-lorenz-foldback` | R8 | Done (2026-12-04): A, the fold kept and documented (maintainer, by ear). No factory preset reaches the fold with a single note (206/214 bit-identical under the monotonic candidate). Pinned by `tube_curve_folds_back_as_documented`; no engine change. |
| 14 ✅ | `widen-hrtf-spread` | HRTF mono remix, Spread Width help | Done (2026-12-05): A, Spread widens (side ×(1 + w), no crossfeed, levelled mid); **BREAKING**. Bank re-levelled at committed tries, pads −3.7 dB, 511 clips regenerated. Archive after the maintainer listens. |
| 15 ✅ | `m17-decorrelate-damage-rattle` | M17 | Done (2026-12-05): A1, independent rattle noise per channel at the same gain; Damage 0 and the mono path bit-identical; 7 presets ≤ +0.23 dB; 6 clips re-encoded. Archive after the maintainer listens. |
| 16 ✅ | `decide-drone-loop-step` | R6 | Done (2026-12-05): A, every loop restart glides 2 ms (maintainer, by ear); 28 presets re-levelled, Beam Bow Chorale bow speed 0.7, 22 clips. Archive after the maintainer listens to the bowed chords. |
| 17 ✅ | `mseg-pingpong-loop` | MSEG PingPong | Done (2026-12-05): implement (maintainer); forward-then-backward between Start and End, no jump; Forward/Off bit-identical; 2 presets ≤ +0.10 dB, 1 clip. Archive after the maintainer listens. |
| 18 ✅ | `env-amount-flat-envelope` | Env Amount | Done (2026-12-06): blend (maintainer); Env Amount is the MSEG's depth, 0 a steady push (louder than 1 on the default patch); bit-identical at 1; 45 experimental presets re-levelled, 2 clips. Archive after the maintainer listens. |
| 19 ✅ | `scope-gesture-modifiers` | Gesture Modifiers | Done (2026-12-06): the modifiers act on AD and ADSR (maintainer); bit-identical at neutral values, old state migrated; Curve asymmetric, ADSR peak relative to Sustain; 132 presets and every kit pad re-levelled, Beam Anvil Damping 0.8, 511 clips. Archive after the maintainer listens. |
| 20 ✅ | `default-patch-decay` | Default-patch decay | Done (2026-12-06): the FEM body's ±1 clamp held the plateau; defaults BODY 0 and Output +20 dB (maintainer); no preset moved (bank base pins BODY 2.62), old state migrated, 511 clips. Archive after the maintainer listens. |
| 21 ✅ | `bow-stick-slip` | Real Bow stick-slip | Closed (2026-12-23): declined, the sliding bow stays (maintainer); the prototype slipped at a high mode's rate. No sound change; pinned by `the_default_bow_always_slides`. |
| 22 ✅ | `add-release-snap` | Release Snap | Done (2026-12-23): default 1 (maintainer); scales the spring left at note-off by `snap²`, bit-identical at 1; 5 presets at 0, Taut Cable exempt. Archive after the maintainer listens. |
| 23 ✅ | `merge-mono-stereo-render-paths` | O7 | Done (2026-12-23): one generic pipeline per layer; 224 render hashes identical, CPU 0.93–1.03×. |
| 24 ✅ | `split-largest-source-files` | O6 | Done (2026-12-23): tests in their own files; editor by panel, voice and params split; render hashes and test lists identical, CPU within noise. |
| 25 ✅ | `add-test-infrastructure` | DAW smoke, visual GUI tests, benchmark baselines | Done (2026-12-23): REAPER smoke test (local), four editor views compared in CI, per-machine benchmark baselines. |

### Execution order for the open bugs (proposed 2026-12-23)

One at a time, each closed out before the next. Numbers and options are in each change's `design.md`.

| # | Change | Fixes | Notes |
|---|---|---|---|
| 1 ✅ | `ease-felt-mallet-release` | Release jumps in three Felt Mallet presets | Done (2026-12-23): A (maintainer, after clips), Env Amount 1 on Tank, I-Beam and Taut Cable; no engine change, no clip moved. Pneumatic Jet had no jump. Found: below Env Amount 1 the mallet mutes its own held note (backlog). |
| 2 ✅ | `let-the-felt-mallet-leave` | A Felt Mallet mutes its held note below Env Amount 1 | Done (2026-12-23): A (maintainer, after clips), the mallet leaves after its hit; bit-identical at Env Amount 1; 3 presets re-levelled, no clip moved; old patches change. |
| 3 ✅ | `keep-fader-thumb-off-labels` | Thumb over the label and value | Done (2026-12-23): the thumb stays inside its track (`ThumbTravel`); no layout moved. |
| 4 ✅ | `show-loaded-preset-name` | The browser names a preset nobody loaded | Done (2026-12-23): "Init" / "Unsaved sound"; the name is saved with the project (`loaded-preset`). |
| 5 ✅ | `converge-drum-pad-levels` | The pad leveller stops short | Done (2026-12-23): bisects; each pad's target moves with its role (kick +2 dB, hats and ride −4, crash −2; maintainer, by ear). All ten kits re-levelled, 10 clips. |
| 6 ✅ | `make-preset-seeder-reproducible` | The seeder's result depends on the platform | Done (2026-12-23): keeps committed draws and levels that still hold (band 0.1 dB plus the preset's instability, ≤ 2 dB; maintainer); a no-op on gnu and musl; `--check`, `--redraw`. Windows not checked. |
| 7 ✅ | `patch-guide-css-dependencies` | `css-what` / `domutils` advisories | Done (2026-12-23): npm `overrides`, 0 vulnerabilities, site byte-identical. The alerts close once it reaches `main`. |

## OpenSpec workflow

Changes live in `openspec/changes/<name>/` with `proposal.md`, `design.md`, `specs/<capability>/spec.md` and `tasks.md`. Use the `/opsx:*` skills (`/opsx:apply <name>`, `/opsx:verify`, `/opsx:archive`). `openspec validate <name>` checks the artifacts.

How each change has been done, and what the maintainer expects:
1. **Tests first.** Write the spec scenarios as tests and verify they fail on the current code (or that a reference test passes), before implementing.
2. **Implement**, keeping changes scoped to the tasks. Mark each task `- [x]` as soon as it is done and verified.
3. **Record numbers in the change's `design.md`** (a `## Measurements` section): before/after values, benchmark tables, anything the proposal guessed wrong. When the implementation differs from a design decision, add an *As built* note rather than leaving the design stale.
4. **Docs:** update `docs/ARCHITECTURE.md`, every Internals wiki page that describes what changed (`docs/internals/`, see above), and the README when users see the change; and mark the finding FIXED in `FABLE-CODE-REVIEW-2026-11-14.md` (and remove its item from `docs/BACKLOG.md`) with date, change link and what proves it.
5. **Close out:** `cargo fmt --check`, clippy with `-D warnings`, the full test suite, then commit and push.
6. **Update "Current state" in this file** when a change is finished, without being asked: the date in its heading, the change's row (fixed or done), what is next, and the archive note. Don't record PR numbers, branches or merge status here: GitHub and git already hold them. Commit it with the change's close-out.

## Build and test

`.cargo/config.toml` defaults the target to `x86_64-pc-windows-gnu` (the maintainer's Windows host) and puts build output in `../corrosion-target`. On Linux, always set a host target:

```bash
export CARGO_BUILD_TARGET=x86_64-unknown-linux-gnu
```

CI (`.github/workflows/ci.yml`) uses `x86_64-unknown-linux-musl` with the latest stable Rust. The local toolchain must be **Rust 1.99 or newer**: `src/lib.rs` allows a lint (`semicolon_in_expressions_from_non_local_macros`) that older versions reject under `-D warnings` (`rustup update stable`).

| Check | Command |
|---|---|
| Format | `cargo fmt --check` |
| Lint (CI lane) | `cargo clippy --workspace --all-targets --no-default-features -- -D warnings` |
| Tests (CI lane) | `cargo test --workspace --no-default-features` (~340 tests) |
| GUI lane | `cargo test --lib` (~300 tests; needs the X11/GL dev packages from `ci.yml`: `apt-get install -y pkg-config libx11-dev libx11-xcb-dev libxau-dev libxcb1-dev libxcursor-dev libxext-dev libxfixes-dev libxft-dev libxi-dev libxinerama-dev libxkbcommon-dev libxrandr-dev libxrender-dev libxtst-dev libxxf86vm-dev libgl-dev`) |
| musl parity | `CARGO_BUILD_TARGET=x86_64-unknown-linux-musl cargo test --workspace --no-default-features` (`rustup target add x86_64-unknown-linux-musl`) |
| Real-time safety | `cargo test --no-default-features --test no_alloc` (debug only; the checking allocator doesn't exist in release) |
| Docs | `cargo doc --no-deps --no-default-features` (should add no warnings) |
| Internals wiki | `cargo test --no-default-features --test internals_wiki` (paths, coverage, links, sidebar of `docs/internals/`) |
| Third-party notices | `python3 scripts/third_party_notices.py --check` (after a dependency change, run it without `--check` and commit `THIRD-PARTY-NOTICES.md`) |
| Full local lane | `./scripts/verify-local.sh` (CI's Linux `checks` job, notices and a Linux bundle; not the validators, web, guide or other platforms) |

- `[profile.test]` uses `opt-level = 1`, so debug test runs aren't painfully slow.
- **Known noise:** clippy on the GUI lane (`cargo clippy --lib` with default features) reports 13 existing `falling back to f32` warnings in `src/gui/editor.rs`. CI doesn't run that lane; don't add new ones.
- **Ignored measurement tests** print tables, run with `-- --ignored --nocapture`: `preset_levels_are_sane`, `preset_levels_table`, `print_exciter_overdrive`, `print_48k_exciter_render_hashes`, `print_unsoundable_mode_counts`, `print_editor_content_height`, and others.
- **REAPER smoke test** (Linux): `REAPER=<path>/reaper tests/daw/reaper-smoke.sh` loads the release library, renders a note, saves, reopens and reads a parameter back in about 2 s. Exit 77 means skipped, not passed. Getting REAPER in a cloud session needs `www.reaper.fm` and `dlcf.reaper.fm` allowed.
- **Checking the editor in REAPER** (Linux, from a cloud session): `docs/REAPER_TESTING.md` has the recipe: Xorg dummy display, REAPER with a startup script that loads the CLAP plugin, a screenshot build with `srgb: false`, and `xdotool` with ImageMagick.
- **Golden mode-bank fixture** (`tests/fixtures/mode_bank_hashes.txt`): regenerate only for an intended sound change, with `CORROSION_UPDATE_GOLDEN=1 cargo test mode_banks_match_golden`, and add the reason to the doc comment above `mode_banks_match_golden_fixture` in `src/dsp/resonators/core_tests.rs`. It must match on gnu and musl.

## Benchmarks

```bash
cargo bench --no-default-features --bench performance -- voice_manager_sixteen_voices
python3 scripts/bench_ratios.py 5   # the H12 cost bounds, as medians of within-run ratios
python3 scripts/bench_baseline.py save      # this machine's medians, before a change…
python3 scripts/bench_baseline.py compare   # …and after it: exit 1 when one is slower than 1.25x
```

- **This container's run-to-run noise is ±10–15 % per benchmark.** Compare twins within one run, take the median of 5 runs (`scripts/bench_ratios.py`), and never conclude from one pair of numbers.
- **`cargo bench` compiles the working tree.** Editing `src/` while a benchmark builds mixes old and new code. For a "before" baseline, use a clean worktree with its own target dir:
  ```bash
  git worktree add --detach /tmp/base HEAD
  (cd /tmp/base && CARGO_TARGET_DIR=/tmp/base-target cargo bench --no-default-features --bench performance -- <filter>)
  ```
- **Code layout can swing the plain benchmarks by 30 % with bit-identical output.** H12 found the cause: a cold branch inlined into the per-sample mode loop. To tell code placement from real work, compare an output hash of the benchmark scenario between the two builds.

## Engine rules learned the hard way

- **Real-time safety.** `process()` and note-on never allocate. Every per-voice buffer is preallocated to `MAX_MODES` / `MAX_RAW_MODES` and rebuilt in place (`ModalResonator::rebuild_in_place`). The Space and HRTF buffers are sized in `new()` for 192 kHz (`space::MAX_SAMPLE_RATE`). `tests/no_alloc.rs` checks note-on, live controls and MIDI expression.
- **Keep the per-sample loop's data small.** `SecondOrderMode` is iterated for every mode of 16 voices every sample, and the working set sits near L1 size. Data a mode needs only occasionally goes in a parallel `Vec` on `ModalResonator`: `mode_weights` (H11) and `retune_cache` (H12). It doesn't go in `SecondOrderMode`.
- **Keep cold paths out of line in hot loops.** `SecondOrderMode::ensure_rate` inlines only the rate check; the rebuild is `#[cold] #[inline(never)]`. `ModalResonator::apply_dynamics` is `#[inline(never)]`. No float division by a constant in hot code: the compiler won't turn it into a multiplication.
- **Prove "defaults are unchanged".** When a change claims something stays bit-identical, prove it. Use a test-only switch on the struct (`Voice::global_controls_enabled`, `governor_enabled`, `drive_scale`; `ModalResonator::prune_enabled`, `retune_skip_enabled`) to compare the new and old paths, or a one-off render-hash comparison against a clean worktree. Hashes aren't portable across libm (gnu vs musl), so they can't be asserted in CI.
- **Sample-rate rule.** Per-sample constants are tuned at 48 kHz and converted with `crate::dsp::utils::rate`. Each must be exactly its 48 kHz value at 48 kHz.
- **Loudness.** Banks are normalized at note-on (`STRIKE_LEVEL_REF`), each exciter has a drive level (`EXCITER_DRIVE_LEVEL`), and a per-voice drive governor bounds the pre-clamp signal. Tests such as `default_notes_do_not_overdrive_the_voice` and `exciters_play_at_a_common_level` must keep passing.

## Migrations (user presets and DAW projects)

When a parameter's meaning changes, migrate both paths:
- **Preset files:** `src/presets/mod.rs::migrate_preset_json`, which runs on the raw JSON before typed parsing. The schema version stays at `"4"` for optional additive fields.
- **Saved DAW projects:** the host restores parameters by ID and never goes through the preset loader. Migrate them in `Plugin::filter_state` (`src/lib.rs`, `migrate_host_wander_rate`).
- Example (H9): Position Envelope used to set the wander rate. State without `position_wander_rate` gets `legacy_wander_rate(position_envelope)` and Position Envelope 0, on both paths.
- Host automation can't be migrated; call it out as BREAKING in the proposal.

## Git and PRs

- **Branch:** see "Branches" at the top: the maintainer's sessions use `dev` only; contributors' sessions use a branch in their fork and open the PR against `dev`. PR state lives on GitHub, not in this file.
- Commit messages: imperative subject naming the finding, e.g. "Skip redundant mode retunes (H12)", and a body saying what changed and why. Add measurements when relevant. Don't put model identifiers in commits, code or PRs.
- **Co-author trailer:** credit Claude with `Co-Authored-By: Claude <noreply@anthropic.com>`, with no model name or version, whatever attribution format the session suggests.
- Don't create a PR unless asked. Fill in `.github/pull_request_template.md`, delete what doesn't apply, and say plainly what wasn't tested (CI covers the Windows and macOS builds, pluginval and clap-validator; DAW smoke tests haven't been run in these sessions).
- **The site's deploy check only works on `main`** (maintainer, 2026-11-14): it fails or is skipped on `dev` and on PRs from `dev`. That is expected; don't report it as a failure. CI's `web` job runs the same build script.
- **AI assistance section of the PR template:** name the tool ("Claude Code"), not the model or its version.
- **Issues and Discussions:** confirmed, reproducible bugs go to the Bug report form, concrete features to the Feature proposal form, and questions, ideas, DSP review and any change that isn't small to Discussions (`CONTRIBUTING.md`).
- **Never mention the Claude session in a PR** (no session link or session ID in its title, description or comments; maintainer, 2026-11-14).
