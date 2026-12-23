# Design


## Context

Measured 2026-12-23 on an unchanged tree (`seed_presets`, release), against the committed `levels.rs`:

| Run | Output differs | Over 0.01 dB | Re-drawn |
|---|---|---|---|
| gnu | 20 | 10 | Stiff Point · Coil Spring, Stiff Point · Sheet Metal, Felt Mallet · Pipe, Felt Mallet · Tank, Bow · Taut Cable |
| musl | 3 | 3 | Stiff Point · Coil Spring, Stiff Point · Sheet Metal, Bow · Taut Cable |
| gnu against musl | 18 | 7 | Felt Mallet · Pipe, Felt Mallet · Tank |

(Both also move 117 pads the same way: `converge-drum-pad-levels`.) An earlier note of 141 rewritten files is out of date.

- **Third decimals:** each libm rounds `sin`, `exp` and `tanh` differently, so a level moves by thousandths of a dB and its fourth digit flips.
- **Chaotic presets:** friction and contact models amplify the last bit. A preset near the knife-edge limit (`MAX_LEVEL_INSTABILITY_DB`, 2 dB) passes on one platform and fails on the other, and the seeder takes the next draw: another sound.
- The seeder starts from draw 0 every time and never looks at what is committed.

## Goals / Non-Goals

**Goals:** a no-op reseed on an unchanged engine, on gnu, musl and Windows; a reseed after a real change that touches only what moved.

**Non-Goals:** identical floating point across platforms (it would mean replacing libm in the engine); changing today's presets; re-drawing chaotic presets for stability.

## Decisions

1. **Start from the committed draw.** Re-draw only when it fails the floor, or with `--redraw <path>`. Failing only the knife-edge check is a warning for a committed draw: it already ships, and the check gives different answers on different platforms.
2. **Keep the committed Output while the preset still measures within 0.1 dB of what the leveller would set**; otherwise write the new one. 0.1 dB can't be heard and is over the thousandths that rounding causes.
3. **Some chaotic presets differ by more than 0.1 dB between platforms** (Particle Rain · Sheet Metal 0.64 dB, Felt Mallet · Sheet Metal 0.63 dB). For those the dead band widens to the preset's own measured instability, up to the 2 dB limit. Rejected: naming musl the only platform that may seed. The maintainer works on Windows.
4. **The same dead band for pads**, 0.1 dB of loudness, once `converge-drum-pad-levels` has settled them.
5. **`--check`** prints what would change and exits 1 if anything would. Not in CI: the run takes over a minute on four cores, and the bank tests already hold the floor.

## Risks / Trade-offs

- [The dead band hides a slow drift over many changes] → it compares with the target, not with the previous level, so the error can't add up past the band.
- [A change that makes a preset chaotic only gets a warning] → the warning names it, and the close-out rule is to say what moved.
- **Order:** after `converge-drum-pad-levels`; until then the pads can't be a no-op.

## Measurements

Before the change: see Context. After: filled in during apply.
