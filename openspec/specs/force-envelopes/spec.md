# force-envelopes Specification

## Purpose

Defines how the envelopes that shape an exciter's force over a note behave, from the strike or push to the release, so a held or released note sounds as the exciter it models would play it.

## Requirements

### Requirement: A Felt Mallet leaves the object after its hit
At every Env Amount, a Felt Mallet's force envelope SHALL fall to 0 over Release once its hit is over, whether or not the key is held, so that the mallet neither mutes the held note nor makes the object ring when the key is released. At Env Amount 1 the note SHALL be bit-identical to the note before this change.

#### Scenario: The held note keeps ringing
- **WHEN** the default patch plays a Felt Mallet on Pipe, Tank, I-Beam and Plate, held 3 s, at Env Amount 0.99, 0.9 and 0.5
- **THEN** the level of each held second after the first is no more than 6 dB below the same second at Env Amount 1

#### Scenario: No second ring at note-off
- **WHEN** those notes, and the same notes at Env Amount 0, are released after 3 s
- **THEN** the 0.5 s after note-off is no louder than the last held second

#### Scenario: Note-off during the fade
- **WHEN** a Felt Mallet note at Env Amount 0.5 is released while its push is already fading
- **THEN** the envelope continues from its current level without a jump and reaches 0 no later than if the key had stayed down

#### Scenario: Env Amount 1 is unchanged
- **WHEN** a Felt Mallet note plays at Env Amount 1
- **THEN** every sample equals the sample before this change

#### Scenario: Other struck exciters keep their push
- **WHEN** a Hand Strike note is held 2 s with Env Amount 0
- **THEN** its envelope stays at full level until note-off
