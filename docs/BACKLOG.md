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

- [ ] **[BUG] The header's OUTPUT fader ignores Output's taper**
  (`src/gui/editor/header.rs`): it is linear in gain, so 0 dB sits at 1 % of
  its travel instead of 57 %. Proposed in `output-meter-and-fader-taper`.
- [ ] **[VERIFY] The CUTOFF knob ignores Filter Cutoff's taper**
  (`src/gui/editor/widgets.rs`, `processing_column.rs`): it is linear in Hz, so
  20 Hz to 2 kHz takes the first tenth of its turn. Fixing it changes how the
  knob feels: the maintainer decides.
- [ ] **[VERIFY] Saving may store the host's modulation**
  (`Preset::from_params`, `KitPad::from_params`): they read the modulated
  value, so a preset saved or a pad assigned while a CLAP host modulates a
  parameter would keep that moment's value. Seen in the code, not reproduced.

## Factory bank and site tooling

Nothing open.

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
  a GUI test. Proposed in `output-meter-and-fader-taper` (peak only).

## Testing and release infrastructure

- [ ] **[MISSING] DAW smoke automation beyond REAPER** (Bitwig / Ardour /
  Live / FL). REAPER on Linux is scripted (`tests/daw/reaper-smoke.sh`).
