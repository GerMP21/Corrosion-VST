## ADDED Requirements

### Requirement: A held note keeps its mode count until it ends
The quality mode's mode count SHALL be applied at note-on only. A sounding note, held or releasing, SHALL keep the bank it started with when the quality mode changes, in either direction; notes started after the change SHALL use the new quality's count.

#### Scenario: Lowering quality leaves a held note's bank
- **WHEN** a note is held at Render quality and the quality is switched to Eco
- **THEN** the held note computes the same modes as before the switch, and a note started after the switch has the Eco mode count

#### Scenario: Raising quality leaves a held note's bank
- **WHEN** a note is held at Eco and the quality is switched to Render
- **THEN** the held note computes the same modes as before the switch, and a note started after the switch has the Render mode count
