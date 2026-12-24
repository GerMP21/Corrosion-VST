# Spec Delta

## ADDED Requirements

### Requirement: The OUTPUT fader follows Output's taper
The header's OUTPUT fader SHALL sit at the same share of its travel as the host's position for Output, when drawn, dragged and clicked.

#### Scenario: Where levels sit
- **WHEN** Output is at 0 dB and at +20 dB
- **THEN** the fader is drawn at about 57 % and about 76 % of its travel

#### Scenario: Click
- **WHEN** the player clicks the fader at a share of its travel
- **THEN** Output is set to the level the host shows at that same position, and the ends give silence and +40 dB exactly

### Requirement: The CUTOFF knob follows Filter Cutoff's taper
The Filter Bank's CUTOFF knob SHALL sit at the same share of its turn as the host's position for Filter Cutoff, when drawn and when dragged.

#### Scenario: Where frequencies sit
- **WHEN** Filter Cutoff is at 1000 Hz and at 5015 Hz
- **THEN** the knob stands at about 22 % and at 50 % of its turn, and at the ends for 20 Hz and 20 kHz

#### Scenario: Drag
- **WHEN** the player drags the knob from its minimum by half its travel
- **THEN** Filter Cutoff is at the frequency the host shows at half its range

### Requirement: The header's faders show their value
OUTPUT, WIDTH and BODY SHALL show their current value under the fader, OUTPUT in decibels, without overlapping other text or making the header taller.

#### Scenario: Values on a new instance
- **WHEN** a new instance opens
- **THEN** OUTPUT reads +20 dB, and WIDTH and BODY read their defaults

#### Scenario: Every UI Scale
- **WHEN** the editor is drawn at the smallest, the default and the largest UI Scale
- **THEN** each value sits inside its own fader's cell and overlaps no label, badge or track

### Requirement: The header's faders can be moved finely
Dragging a header fader with Shift held SHALL move it by a tenth of the pointer's travel, starting from its current value.

#### Scenario: Fine drag
- **WHEN** the player holds Shift and drags OUTPUT by 10 points
- **THEN** the fader moves by the travel of 1 point

#### Scenario: Shift pressed mid-drag
- **WHEN** the player presses or releases Shift while dragging and doesn't move the pointer
- **THEN** the value doesn't change
