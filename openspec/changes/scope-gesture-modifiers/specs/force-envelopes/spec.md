# Spec Delta

## ADDED Requirements

### Requirement: Gesture Modifiers shape every family's force envelope
The six Gesture Modifiers SHALL act on the Hit (AD) and Specialty (ADSR) force envelopes as they act on the friction envelope: Vel To Peak SHALL set the level the Attack reaches (half to full on the AD, Sustain to full on the ADSR), Curve SHALL bend the falls and, above 0, the Attack, Global Time and Vel To Time SHALL scale the stage times, Vel To Level SHALL scale the level with velocity, and Env Amount SHALL blend the envelope with a flat push.

#### Scenario: Vel To Peak on a hit
- **WHEN** a Hand Strike note plays with Vel To Peak 0 and then 1, everything else neutral
- **THEN** the envelope's highest level is 0.5 and then 1.0

#### Scenario: Vel To Peak on an ADSR
- **WHEN** a Pneumatic Jet note plays with Sustain 0.7 and Vel To Peak 0, 0.5 and 1, everything else neutral
- **THEN** the envelope's highest level is 0.7, 0.85 and 1.0

#### Scenario: Curve below 0 keeps a strike's force
- **WHEN** a Hand Strike note plays with Curve −1, everything else neutral
- **THEN** its Attack is the straight ramp of Curve 0 and its Fall is bent

#### Scenario: Global Time on an ADSR
- **WHEN** a Pneumatic Jet note plays with Global Time 2, everything else neutral
- **THEN** its Attack and Decay take half their set times

#### Scenario: Env Amount 0 on a hit
- **WHEN** a Hand Strike note is held 2 s with Env Amount 0
- **THEN** the envelope stays at full level while the key is held, and falls to 0 within Release after note-off

#### Scenario: Every modifier is audible
- **WHEN** each Gesture Modifier is moved from its minimum to its maximum on a Hand Strike note and on a Pneumatic Jet note on Plate
- **THEN** the note changes by at least the `control-response` floor (Vel To Peak on the Pneumatic Jet note measured with Sustain 0.3, since at a high Sustain the peak only shapes the note's start)

### Requirement: Neutral modifiers leave the AD and ADSR unchanged
With Env Amount 1, Vel To Peak 1, Global Time 1, Vel To Level 0, Vel To Time 0 and Curve 0, the Hit and Specialty envelopes SHALL be bit-identical to the envelopes before this change, at every velocity and for note-offs in every stage.

#### Scenario: Neutral hit and ADSR
- **WHEN** Hit and Specialty envelopes run with the neutral values, released in Attack, Decay, Sustain or after the Fall
- **THEN** every sample equals the previous envelopes' sample

### Requirement: Older state keeps its sound
A preset or saved project from before this change whose exciter (or kit pad's exciter) is a Hit or Specialty model SHALL load with the six Gesture Modifiers at the neutral values. Friction state SHALL load unchanged.

#### Scenario: Old Hit preset
- **WHEN** a preset without the marker, with Hand Strike and Vel To Level 1, is loaded
- **THEN** its Vel To Level is 0, its Vel To Peak 1, and its note renders as before this change

#### Scenario: Old friction preset
- **WHEN** a preset without the marker, with Bow and Vel To Level 1, is loaded
- **THEN** its Vel To Level stays 1

#### Scenario: Old project restored by the host
- **WHEN** host state without the marker, with Pneumatic Jet and Curve 0.6, is restored
- **THEN** Curve is 0 and the note renders as before this change
