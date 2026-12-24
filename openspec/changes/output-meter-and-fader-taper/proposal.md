# Proposal

## Why

The header's OUTPUT fader ignores Output's taper: it is linear in gain, so 0 dB sits at 1 % of its travel and everything from −20 to +6 dB in the first 2 %. The `host-parameters` spec and the Wiki both promise 0 dB a little above the middle. The fader doesn't show its value either.

Nothing in the editor shows the output level, or that the output limiter is working. The limiter panel's red dot measures the diode stage, which comes before Output, so turning OUTPUT up (to +40 dB) into the limiter leaves no trace on screen.

## What Changes

- **The OUTPUT fader follows Output's taper**, the one host automation already uses. New instances (+20 dB) draw it at about 76 % of the travel instead of 10 %.
- **The CUTOFF knob follows Filter Cutoff's taper** too (added by the maintainer when applying the change). It was linear in Hz, with everything under 2 kHz in the first tenth of its turn; now 1 kHz sits at 22 % and 5 kHz at half.
- **OUTPUT, WIDTH and BODY show their value** under the fader, and Shift-drag moves them ten times finer.
- **A stereo peak meter** beside the OUTPUT fader shows what leaves the plugin, and turns red while the output limiter is cutting.
- The web app gets the same meter.
- **The Wiki is corrected** where it says OUTPUT drives the diode stage and that the red dot shows it.

No sound, parameter, range, default, automation or saved state changes.

## Capabilities

### New Capabilities

- `output-meter`: the editor's output level meter: what it measures, how it moves, and how it shows the output limiter working.

### Modified Capabilities

- `editor-controls`: new requirements that the OUTPUT fader and the CUTOFF knob follow their parameters' tapers, that the header's faders show their value, and that they can be moved finely.

## Impact

- **Code:** `src/gui/editor/header.rs`, `src/gui/editor/widgets.rs` (knobs), `src/gui/editor.rs`, `process_block` in `src/lib.rs`, a shared peak meter in `src/dsp/`, and `src/web/` (the engine's report grows).
- **Images:** `tests/fixtures/visual/` and the Wiki screenshots that show the header.
- **Docs:** the Wiki's Output and Width, Output chain, Filter Bank, Diode and limiter, Macros, Recipes, Editor and Troubleshooting pages (EN + ES), the Internals wiki, ARCHITECTURE, README, `docs/BACKLOG.md`.
- **Dependencies:** none.
