## ADDED Requirements

### Requirement: Letting go of a note doesn't play it again
Every non-kit factory preset, held at middle C for 3 s and released, SHALL have an RMS in the 0.5 s after note-off no more than 6 dB above the RMS of its last held second, at velocities 100 and 127.

#### Scenario: Felt Mallet on I-Beam
- **WHEN** the experimental Felt Mallet · I-Beam preset is held for 3 s and released
- **THEN** the 0.5 s after note-off is at most 6 dB louder than the last held second

#### Scenario: The whole bank
- **WHEN** the bank test measures all 204 non-kit presets at both velocities
- **THEN** none exceeds 6 dB, and a failure names the preset, the velocity and the difference
