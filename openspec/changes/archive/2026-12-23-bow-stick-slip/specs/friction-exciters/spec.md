## ADDED Requirements

### Requirement: The Bow slides on held notes
The Bow SHALL drive the object as a sliding bow: at its default controls the contact never sticks to the surface, and the force is the sliding friction, shaped by the MSEG, with the roughness ripple on top. It is not a stick-slip (Helmholtz) model, and the documentation SHALL say so.

#### Scenario: Default bow across objects and keys
- **WHEN** a Bow note with default controls is held 2 s at 48 kHz on Taut Cable, Pipe, I-Beam and Plate at C2, C3 and C4, velocity 100
- **THEN** each note sounds, and the contact's relative speed never falls to the sticking part of the friction curve
