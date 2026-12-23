# Corrosion — Work Backlog

What is still open. Finished items are removed: their history is in the
OpenSpec archive (`openspec/changes/archive/`), the archived code reviews
(`docs/archive/CODE-REVIEW-2026-05-27.md`,
`docs/archive/FABLE-CODE-REVIEW-2026-07-07.md`) and git. The open findings of
the current review, `FABLE-CODE-REVIEW-2026-11-14.md`, are listed below with
their IDs; the review has the measurements and suggested fixes.

Status key: **[BUG]** broken behavior · **[PARTIAL]** wired but incomplete ·
**[MISSING]** specced but absent · **[CHORE]** cleanup/quality · **[VERIFY]**
needs a decision or a check before acting.

Each item notes the relevant file(s) and an acceptance check.

---

## Sound and behaviour

- [ ] **[BUG] A Felt Mallet below Env Amount 1 mutes its own note** (change
  `let-the-felt-mallet-leave`). The resting push keeps the mallet on the
  object: on the default patch the note is 19 to 58 dB lower in the second
  second than at Env Amount 1, already at 0.99 (Tank at 0 is the exception),
  and it rings when the key is released (Tank, Env Amount 0.9, Release 0.05 s:
  −12 dBFS against a −6 dBFS strike). The factory presets avoid the ring
  (`ease-felt-mallet-release`) and the Wiki documents it. A prototype that
  fades the push after the hit fixes both; three experimental presets lose a
  sustained sound with it. *Accept:* the held note rings on at every Env
  Amount, or the maintainer keeps today's behaviour on purpose.
- [ ] **[BUG] The preset browser names a preset nobody loaded** (change
  `show-loaded-preset-name`). At startup the header shows "Bass / Bowed Cable
  Sub" (`selected_preset: 0`, `src/gui/editor.rs`) while the default patch
  plays. *Accept:* "Init" until a preset is loaded; a restored project shows
  its preset's name, or none.
- [ ] **[BUG] A vertical fader's thumb covers its label at the maximum**, and
  its value at the minimum (change `keep-fader-thumb-off-labels`;
  `industrial_vfader`, `src/gui/editor/widgets.rs`). Release Snap defaults to
  its maximum, so its "SNAP" label is hidden. *Accept:* label and value
  readable over the whole range.

## Factory bank and site tooling

- [ ] **[BUG] The drum pad leveller doesn't converge** (change
  `converge-drum-pad-levels`; `level_pad`, `src/presets/factory/mod.rs`). It
  assumes 1 dB of pad gain is 1 dB of loudness, but the post chain compresses:
  on an unchanged engine it moves 117 of 120 pads by up to 8.2 dB of gain.
  *Accept:* the same level from any start, within 0.2 dB of the target.
- [ ] **[BUG] The preset seeder's result depends on the platform** (change
  `make-preset-seeder-reproducible`, after the leveller). On an unchanged tree
  gnu rewrites 20 non-kit presets and musl 3, and up to five are re-drawn into
  other sounds. *Accept:* a reseed on an unchanged tree leaves git clean on
  both.
- [ ] **[CHORE] Known advisories in the guide's build dependencies** (change
  `patch-guide-css-dependencies`): `css-what` and `domutils` through `svgo`,
  which Dependabot can't update. Build-time only; nothing ships. *Accept:*
  `npm audit` in `web/guide` finds nothing and the built site is unchanged.

## From the 2026-11-14 code review

IDs are the review's (`FABLE-CODE-REVIEW-2026-11-14.md`). When one is fixed,
mark it FIXED there and remove it here.

All of its findings are fixed or decided.

## Found while writing the Internals wiki (2026-11-19)

The writers of `docs/internals/` (`add-internals-wiki`) read every module
against the docs. These issues are new; the ones the 2026-11-14 review already
lists aren't repeated. The
pages describe the code as it is today, so each fix also updates its page.

The items found here were fixed by `fix-internals-wiki-findings`
(2026-12-03) and `widen-hrtf-spread` (2026-12-05).

## Features (deferred)

- [ ] **[MISSING] MSEG as a routable modulation source** (PRD §12). Today the
  MSEG only drives the force envelope of the friction voices. Needs
  per-destination depths, a routing GUI and per-voice MSEGs on every family;
  to be done as one mod-matrix change, not piecemeal.
- [ ] **[MISSING] Sequencer with per-step locks** (PRD §18): step storage,
  per-step parameter snapshots, host-transport sync, a GUI panel, preset
  persistence. A dedicated feature change.
- [ ] **[MISSING] Full MIDI CC implementation.** Only CC1 (mod wheel), CC64
  (sustain), CC120, CC121 and CC123 act today (`src/lib.rs`); every other CC
  is ignored. Needs CC-to-parameter mapping with MIDI learn, the mapping saved
  in presets and projects, and real-time-safe dispatch. *Accept:* any CC can
  be learned onto any automatable parameter, moves it on held notes, survives
  a preset and a project round trip, with tests and `no_alloc` coverage.
- [ ] **[MISSING] Effect mode** (PRD §9.4): audio input excites the resonator.
  Needs a stereo input in `AUDIO_IO_LAYOUTS` (today instrument-only), the
  input threaded into the exciter dispatch, the MIDI exciters gated, and
  feedback stabilised (resonator plus audio-in is a closed loop).
- [ ] **[MISSING] Output level meter** (PRD §20.3). The header has the Output
  fader and the diode stage's clip indicator (`DiodeMeter`), but no level
  meter. *Accept:* a peak/RMS meter fed lock-free from the audio thread, with
  a GUI test.

## Testing and release infrastructure

- [ ] **[MISSING] DAW smoke automation beyond REAPER** (Bitwig / Ardour /
  Live / FL). REAPER on Linux is scripted (`tests/daw/reaper-smoke.sh`).
