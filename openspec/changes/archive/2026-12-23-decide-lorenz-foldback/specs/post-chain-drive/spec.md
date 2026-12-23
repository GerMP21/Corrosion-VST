## ADDED Requirements

### Requirement: Hot inputs fold back
The post-chain drive's saturation curve SHALL be linear for input magnitudes below 0.5, and above that SHALL follow `0.5 + u/(1 + u²)` with `u = |x| − 0.5`: it rises to an output magnitude of 1.0 at an input magnitude of 1.5 and then folds back, so hotter inputs come out quieter, up to the ±5 input clamp. The fold is intended (a grittier edge on hot peaks) and runs at the host rate, so its extra harmonics alias.

#### Scenario: Linear below the knee
- **WHEN** the curve is evaluated at inputs between −0.5 and 0.5
- **THEN** each output equals its input exactly

#### Scenario: Peak at 1.5
- **WHEN** the curve is evaluated at an input magnitude of 1.5
- **THEN** the output magnitude is 1.0, and no input from 0 to 5 gives a larger one

#### Scenario: Hot inputs fold back
- **WHEN** the curve is evaluated at input magnitudes 3 and 5
- **THEN** the outputs are 0.845 ± 0.001 and 0.712 ± 0.001

#### Scenario: Odd symmetry
- **WHEN** the curve is evaluated at an input and at its negation
- **THEN** the two outputs are negatives of each other
