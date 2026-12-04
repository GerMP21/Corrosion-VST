## ADDED Requirements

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
