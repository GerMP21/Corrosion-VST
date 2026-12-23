## ADDED Requirements

### Requirement: Levelling a drum pad converges and repeats
Levelling a factory drum pad SHALL reach the bank's target loudness within 0.2 dB, unless the full-velocity headroom or the pad level's range stops it first, and SHALL give the same level whatever level it starts from.

#### Scenario: A pad the chain compresses
- **WHEN** the leveller runs on the Rust Belt Kit's low tom, whose loudness rises less than 0.3 dB per dB of pad gain near the target
- **THEN** the pad, held alone, measures within 0.2 dB of the target

#### Scenario: The start doesn't matter
- **WHEN** the same pad is levelled from its committed level, from 0 dB and from +40 dB
- **THEN** the three results agree within 0.1 dB

#### Scenario: Levelling twice
- **WHEN** a kit is levelled and levelled again on the same engine
- **THEN** no pad's level changes
