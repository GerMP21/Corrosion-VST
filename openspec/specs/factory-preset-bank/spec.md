# factory-preset-bank Specification

## Purpose
Defines the factory preset bank: its folders and their contents, the experimental exciter × resonator grid, the quality every factory preset meets, and the character each curated folder promises.

## Requirements

### Requirement: Folders and counts
The factory bank SHALL consist of the folders `bass`, `lead`, `chords`, `drones` and `percussion` with exactly 12 presets each, the folder `drums` with exactly 10 kit presets, and the folder `experimental`. Every factory preset SHALL load, and preset names SHALL be unique within a folder.

#### Scenario: Curated folders hold twelve presets
- **WHEN** the factory bank is loaded
- **THEN** each of `bass`, `lead`, `chords`, `drones` and `percussion` holds exactly 12 presets, and every one parses as a valid preset

#### Scenario: Ten drum kits
- **WHEN** the `drums` folder is loaded
- **THEN** it holds exactly 10 presets, each in Kit mode with pads on at least keys 36 (kick), 38 (snare), 42 (closed hat) and 46 (open hat), and every pad meets the quality floor when played alone

### Requirement: Experimental grid
The `experimental` folder SHALL hold exactly one preset for every pair of the 16 exciters and the 9 resonator objects (144 presets), grouped by exciter. The seeder SHALL generate them deterministically, so regenerating produces identical files, and SHALL vary every parameter that the pair's exciter and object use, within ranges that keep the preset playable.

#### Scenario: Every pair appears once
- **WHEN** the experimental folder is loaded
- **THEN** each (exciter, object) pair from 1–16 × 0–8 appears in exactly one preset

#### Scenario: Regeneration is deterministic
- **WHEN** the seeder runs twice
- **THEN** both runs write byte-identical experimental presets

#### Scenario: The parameters vary
- **WHEN** the experimental presets are compared
- **THEN** each exciter-specific parameter of an exciter takes more than one value across its 9 presets, and each shared parameter (size, rust, damage, envelopes, post chain) takes more than one value across the folder

### Requirement: Quality floor
Every factory preset SHALL render a held middle-C note through the plugin's output path with finite samples, an RMS level within 6 dB of the bank's target loudness, and no more than 1 % of samples at the output ceiling. Played at full velocity, the same note SHALL keep no more than 1 % of its samples at the ceiling and sit no more than 12 dB below the target. A preset in Kit mode is silent on keys without a pad, so it SHALL instead meet the same bounds pad by pad: each pad played alone, held on its own key.

#### Scenario: No silent, broken or clipping preset
- **WHEN** each factory preset not in Kit mode renders a 2-second middle-C note offline at velocity 100
- **THEN** every sample is finite, the RMS is within ±6 dB of the target loudness, and at most 1 % of samples sit at the ceiling

#### Scenario: Headroom at full velocity
- **WHEN** each factory preset not in Kit mode renders the same held note at velocity 127
- **THEN** every sample is finite, at most 1 % of samples sit at the ceiling, and the RMS before the limiter is no more than 12 dB below the target loudness

#### Scenario: Kit presets meet the floor pad by pad
- **WHEN** each pad of a factory kit renders alone, a 2-second note held on its key, at velocity 100 and at velocity 127
- **THEN** both renders meet the bounds above: finite samples, RMS within ±6 dB of the target at 100 and no more than 12 dB below it before the limiter at 127, and at most 1 % of samples at the ceiling in each

### Requirement: Folder character
Curated presets SHALL match their folder, measured on offline renders:
- `bass`: at C2 most of the energy is below 500 Hz;
- `lead` and `chords`: the strongest partial at middle C is within 50 cents of the played pitch or an octave of it;
- `chords`: also harmonic, sustaining and clean (defined in the scenario below);
- `drones`: they sustain while held;
- `percussion`: they decay on their own.

#### Scenario: Basses sit low
- **WHEN** a bass preset renders a held C2
- **THEN** at least 70 % of its spectral energy is below 500 Hz

#### Scenario: Leads and chords are pitched
- **WHEN** a lead or chord preset renders a held middle C
- **THEN** its strongest spectral peak is within 50 cents of C4, C5 or C3

#### Scenario: Chord patches are harmonic, sustaining and clean
- **WHEN** a chord preset renders a held middle C for 3 seconds
- **THEN** its first six partials lie within 15 cents of integer multiples of the fundamental, its level 2 seconds in is no more than 20 dB below its peak, and its spectral flatness stays below 0.1

#### Scenario: Drones sustain
- **WHEN** a drone preset holds a note for 8 seconds
- **THEN** its RMS over the last second is within 6 dB of its RMS over the second second

#### Scenario: Percussion decays
- **WHEN** a percussion preset plays a held note
- **THEN** its level 1.5 seconds after the onset is at least 30 dB below its peak, without the key being released

### Requirement: Letting go of a note doesn't play it again
Every non-kit factory preset, held at middle C for 3 s and released, SHALL have an RMS in the 0.5 s after note-off no more than 6 dB above the RMS of its last held second, at velocities 100 and 127.

#### Scenario: Felt Mallet on I-Beam
- **WHEN** the experimental Felt Mallet · I-Beam preset is held for 3 s and released
- **THEN** the 0.5 s after note-off is at most 6 dB louder than the last held second

#### Scenario: The whole bank
- **WHEN** the bank test measures all 204 non-kit presets at both velocities
- **THEN** none exceeds 6 dB, and a failure names the preset, the velocity and the difference

### Requirement: Levelling a drum pad converges and repeats
Levelling a factory drum pad SHALL reach its role's target loudness within 0.2 dB (the bank's target, moved by +2 dB for the kick, −4 dB for the hats and the ride and −2 dB for the crash), unless the full-velocity headroom or the pad level's range stops it first, and SHALL give the same level whatever level it starts from.

#### Scenario: A pad the chain compresses
- **WHEN** the leveller runs on the Rust Belt Kit's low tom, whose loudness rises less than 0.3 dB per dB of pad gain near the target
- **THEN** the pad, held alone, measures within 0.2 dB of its role's target

#### Scenario: The start doesn't matter
- **WHEN** the same pad is levelled from its committed level, from 0 dB and from +40 dB
- **THEN** the three results agree within 0.1 dB

#### Scenario: Levelling twice
- **WHEN** a kit is levelled and levelled again on the same engine
- **THEN** no pad's level changes

#### Scenario: The committed kits
- **WHEN** each of the 120 pads of the factory kits is held alone
- **THEN** it measures within 0.2 dB of its role's target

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
