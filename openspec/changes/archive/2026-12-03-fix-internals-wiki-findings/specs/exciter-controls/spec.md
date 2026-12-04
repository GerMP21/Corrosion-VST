## ADDED Requirements

### Requirement: Brush Wire Stiffness is described as the brush's force
Brush Wire Stiffness SHALL act as the force of each wire's strike: raising it SHALL make a Wire Brush note louder at every step and no darker, and its help text and the Wiki SHALL describe it that way (not as a tone control).

#### Scenario: Stiffer wires strike harder
- **WHEN** a Wire Brush note on Plate, C3 at velocity 100, is rendered at Brush Wire Stiffness 0, 0.3, 0.6 and 1
- **THEN** each step is louder than the one before and no darker, and the level spans more than 10 dB

### Requirement: Drop Envelope Spread acts over its whole range
Every value of Drop Envelope Spread the host offers SHALL set the Metal Chain's drop spread to that value: no part of the range is clamped to a neighbouring value.

#### Scenario: The bottom of the range acts
- **WHEN** a Metal Chain note is rendered with Drop Envelope Spread 40 ms and 50 ms
- **THEN** the two outputs differ, and the link impacts of the 40 ms note all land within 40 ms of the first one (before random offsets)
