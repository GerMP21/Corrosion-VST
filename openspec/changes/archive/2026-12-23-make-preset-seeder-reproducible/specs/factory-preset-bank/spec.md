## ADDED Requirements

### Requirement: Reseeding an unchanged engine changes nothing
Running the preset seeder on a tree whose engine and preset definitions haven't changed SHALL leave every preset file and stored level as committed, on every platform the project builds on. When something did change, the seeder SHALL rewrite only the presets whose level left its tolerance or that fail the quality floor, and SHALL list each one with the reason.

#### Scenario: A no-op reseed
- **WHEN** `seed_presets` runs on an unchanged tree on Linux gnu and on Linux musl
- **THEN** neither run changes a file

#### Scenario: A committed draw is kept
- **WHEN** an experimental preset's committed draw meets the quality floor but fails the knife-edge check on this platform
- **THEN** the seeder keeps the draw and prints a warning naming the preset

#### Scenario: A real change
- **WHEN** one exciter becomes 1 dB louder and the seeder runs
- **THEN** that exciter's presets are re-levelled and listed, and presets of other exciters keep their files

#### Scenario: Checking without writing
- **WHEN** `seed_presets --check` runs and a preset would change
- **THEN** it names the preset, writes nothing and exits non-zero
