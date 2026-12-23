# modal-bank Specification

## Purpose
Defines which modes a resonator bank may contain, so that every mode the engine spends time on can contribute to the sound.

## Requirements

### Requirement: Banks contain only modes that can sound
After note-on, a resonator bank SHALL contain no mode whose frequency is at or above 80 kHz (the top of the audible band at the lowest pitch a note can be tuned to), and no mode whose decay time constant is under 0.1 ms.

#### Scenario: Small, high Pipe
- **WHEN** a Pipe note at C6 with Size at its minimum is started at Render quality
- **THEN** every mode in the bank is below 80 kHz and has a decay time constant of at least 0.1 ms

#### Scenario: Every object and quality
- **WHEN** each object plays C2, C4 and C6 at every quality mode and damage 0 and 1
- **THEN** no bank contains a mode at or above 80 kHz or with a decay time constant under 0.1 ms

### Requirement: Pruning does not change how loud notes are
Removing unsoundable modes SHALL keep each note's level within 0.5 dB of its level with the full bank.

#### Scenario: Struck notes across objects
- **WHEN** each object plays C2, C4 and C6 with a HandStrike at velocity 100, once with the pruned bank and once with the unpruned bank
- **THEN** the RMS levels of each pair are within 0.5 dB

### Requirement: Retuned notes keep every mode they can reach
A mode kept by the bank SHALL stay in the bank for the whole note, so bending or retuning a note down never removes modes that come into the audible band.

#### Scenario: Bend down two octaves
- **WHEN** a held note is retuned down 24 semitones
- **THEN** the bank holds the same modes as at note-on

### Requirement: A held note keeps its mode count until it ends
The quality mode's mode count SHALL be applied at note-on only. A sounding note, held or releasing, SHALL keep the bank it started with when the quality mode changes, in either direction; notes started after the change SHALL use the new quality's count.

#### Scenario: Lowering quality leaves a held note's bank
- **WHEN** a note is held at Render quality and the quality is switched to Eco
- **THEN** the held note computes the same modes as before the switch, and a note started after the switch has the Eco mode count

#### Scenario: Raising quality leaves a held note's bank
- **WHEN** a note is held at Eco and the quality is switched to Render
- **THEN** the held note computes the same modes as before the switch, and a note started after the switch has the Render mode count
