# strike-position Specification

## Purpose
Defines where an exciter strikes the resonator: the base strike position, how wander moves it, and how the note's force envelope moves it during the note.

## Requirements

### Requirement: The force envelope moves the strike position
With Position Envelope above 0, the effective strike position SHALL be `strike position + Position Envelope × force envelope × 0.5`, clamped to 0..1, so it moves with the note's force envelope.

#### Scenario: Envelope moves the position
- **WHEN** a Bow note is played with Strike Position 0.2, Position Envelope 1 and Wander 0, and the force envelope rises from 0 to 1
- **THEN** the effective strike position rises from 0.2 to 0.7

#### Scenario: Audible effect without wander
- **WHEN** the same note is rendered with Wander 0 at Position Envelope 0 and at Position Envelope 1
- **THEN** the two outputs differ

#### Scenario: Zero is neutral
- **WHEN** a note is rendered at Position Envelope 0
- **THEN** its output is identical to the output before this requirement existed, at the same Wander and Wander Rate

### Requirement: Wander has its own rate
The position wander's rate SHALL be set by Wander Rate (0.1–5 Hz), independent of Position Envelope.

#### Scenario: Rate follows Wander Rate only
- **WHEN** Wander is 0.3 and Wander Rate is 2 Hz, with Position Envelope at 0 and then at 1
- **THEN** the wander component of the strike position has a 2 Hz period in both cases

### Requirement: Older presets keep their wander
Loading a preset, or host state saved in a DAW project, that predates Wander Rate SHALL give a wander rate equal to the one it produced before.

#### Scenario: Migrated rate
- **WHEN** a preset without Wander Rate, storing Position Envelope 0.5, is loaded
- **THEN** Wander Rate is 2.55 Hz (0.1 + 0.5 × 4.9) and Position Envelope is 0

#### Scenario: Migrated host state
- **WHEN** a DAW project saved before Wander Rate existed, storing Position Envelope 0.5, is reopened
- **THEN** Wander Rate is 2.55 Hz and Position Envelope is 0

### Requirement: A moving strike position weights the modes accurately
While the effective strike position moves (wander or Position Envelope above 0), each mode's position weight SHALL be within 1e-5 of `sin(n·π·p)` for mode number `n` and effective position `p` at that sample, for every mode the resonator holds. With the position still, the weights SHALL be bit-identical to the weights before this requirement.

#### Scenario: Wandering weights stay accurate
- **WHEN** a Pipe note with the largest mode count (Render quality) plays with Wander 0.5 and Wander Rate 5 Hz for two seconds at 48 kHz
- **THEN** at every sample every mode's position weight is within 1e-5 of `sin(n·π·p)` computed in double precision

#### Scenario: Still position is unchanged
- **WHEN** a note plays with Wander 0 and Position Envelope 0
- **THEN** its output is bit-identical to the output before this requirement

#### Scenario: Wandering output barely moves
- **WHEN** the same wandering note is rendered before and after this requirement
- **THEN** the difference between the two outputs is at least 80 dB below the note's RMS

### Requirement: Position Wander's whole range acts
Every value of Position Wander the host offers SHALL set a different wander depth: the parameter keeps its 0–1 range and the strike-position bus SHALL apply half of it as the depth (0 to 0.5). Presets, kit pads and DAW projects saved before this change SHALL keep the depth they had: their stored value `v` acted as `min(v, 0.5)`, so it SHALL load as `min(2·v, 1)`. Presets and projects saved after this change SHALL carry a marker so their values are not doubled again.

#### Scenario: The top of the range acts
- **WHEN** a held Bow note on Plate is rendered with Position Wander at 90 % and at 100 % of its range
- **THEN** the two outputs differ

#### Scenario: An old preset keeps its sound
- **WHEN** a preset saved before this change (no marker) storing Position Wander 0.3, or 0.8, is loaded
- **THEN** Position Wander is 0.6, or 1.0, and the note is bit-identical to the same preset rendered before this change

#### Scenario: An old project keeps its sound
- **WHEN** host state saved before this change (no marker) storing Position Wander 0.3, and a kit pad storing 0.8, is restored
- **THEN** Position Wander is 0.6, the pad's value is 1.0, and both play bit-identically to before this change

#### Scenario: New presets round-trip
- **WHEN** a preset or a project saved after this change is loaded
- **THEN** its Position Wander and its pads' values are unchanged
