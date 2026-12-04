# post-chain-routing Specification

## Purpose
Defines how the post chain routes the voice engine's stereo output through filter, drive, body, spread and space, what the body controls do, and what the quality modes are allowed to change.

## Requirements

### Requirement: Filtered signal reaches the output directly
The filtered and driven signal SHALL reach the post-chain output without passing through the body resonator. The body resonance is added in parallel.

#### Scenario: Body amount zero
- **WHEN** BODY is 0 and a broadband stereo signal passes through the post chain with space off
- **THEN** the output matches the same chain with the body stage removed, within 1e-6 per sample

#### Scenario: Cutoff shapes the broadband output
- **WHEN** white noise is processed with BODY at its factory value and the filter cutoff is moved from 20 kHz to 1 kHz
- **THEN** the output energy above 4 kHz drops by at least 20 dB

### Requirement: Stereo image survives the post chain
Filter and drive SHALL process left and right independently, so a signal present on only one input channel stays predominantly on that channel.

#### Scenario: Hard-left input
- **WHEN** a tone is fed to the left input only, with BODY 0, spread width 0 (spread bypassed) and space off
- **THEN** the right output's RMS is at least 20 dB below the left output's RMS

### Requirement: BODY sets the body wet amount
BODY (0–5) SHALL set the body resonance's mix level linearly from 0 % to 100 %, with no dependence on Chassis Volume.

#### Scenario: Body level tracks BODY
- **WHEN** BODY is raised from 1.0 to 4.0 with all else fixed
- **THEN** the body resonance's contribution to the output rises by a factor of 4 (±5 %)

#### Scenario: Chassis Volume does not override BODY
- **WHEN** Chassis Volume is swept from 0 to 1 with BODY at 0
- **THEN** the output is unchanged (no body resonance at any Chassis Volume)

### Requirement: Chassis Volume sets body size only
Chassis Volume SHALL change the body's resonant frequencies, and SHALL NOT apply any output gain of its own to the body. (Lower modes ring with more resonant gain, so at the same BODY a larger chassis can sound somewhat louder; that is the resonator's response, not a gain stage.)

#### Scenario: Larger chassis resonates lower
- **WHEN** Chassis Volume is raised from 0.2 to 0.8 with BODY above 0
- **THEN** the strongest body peak in the chain's output (100–400 Hz, impulse input) moves to a lower frequency

#### Scenario: No volume-dependent gain stage
- **WHEN** the body resonator is driven by the same input at Chassis Volume 0.2 and 0.8, and each output is compared with a resonator retuned to the same frequencies but with no volume gain
- **THEN** each output matches its retuned-only counterpart within 1e-6 per sample

### Requirement: Quality modes trade fidelity, not effects
Every quality mode SHALL run the same stages (filter, drive, body, spread, space, clipper). Modes MAY differ only in oversampling and modal density.

#### Scenario: Eco keeps the reverb
- **WHEN** a preset with Space = Factory reverb is rendered at Eco and at Normal quality
- **THEN** both renders contain a reverb tail; the Eco render's tail energy (after the dry signal stops) is within 3 dB of Normal's

#### Scenario: Eco keeps the body
- **WHEN** BODY is above 0 and the same input is processed at Eco and at Normal
- **THEN** both outputs contain the body resonance; their difference is limited to clipper oversampling effects

### Requirement: Spread Width is continuous from 0
The spread stage's output SHALL change continuously as Spread Width moves away from 0: at Width 0 it passes the input unchanged, between 0 and 0.05 it fades from the input to the processed spread, and from 0.05 up it is the processed spread. The spread's delay and filters SHALL keep running at Width 0, so leaving 0 never starts from stale state.

#### Scenario: Low tone across the bottom of the range
- **WHEN** a 100 Hz mono sine at 0.5 peak passes the spread stage at proximity 0.5 with Width 0, 0.001, 0.01, 0.025 and 0.05
- **THEN** the output RMS moves monotonically from the Width 0 value to the Width 0.05 value, and Width 0.001 is within 0.1 dB of Width 0

#### Scenario: Leaving Width 0 after a long time
- **WHEN** a 200 Hz sine has played at Width 0.5, then at Width 0 for 2 s while its level changed, and Width then moves back to 0.5
- **THEN** the output peak over the first 10 ms after the move is within 0.5 dB of the steady-state peak at Width 0.5 for the current input (no burst of stale delay or filter state)

#### Scenario: Above the fade range nothing changes
- **WHEN** a preset whose Spread Width is 0.05 or more is rendered
- **THEN** the output is bit-identical to the same render before this change

### Requirement: The body rests while BODY is 0
While BODY and its smoothed value are both 0, the body resonance SHALL do no processing and hold no ringing state. When BODY is raised from 0, the body SHALL start from rest: its contribution SHALL be that of a freshly reset body fed the post chain's input from that moment on. While BODY is above 0, the body's output SHALL be bit-identical to the body before this requirement.

#### Scenario: Raising BODY starts from rest
- **WHEN** a 200 Hz tone plays through the post chain with BODY 0 for one second, and BODY is then set to 1 (0.2 on the 0–1 internal scale) with space off
- **THEN** the body's contribution in the 50 ms after the change equals, within 1e-6 per sample, that of a reset body fed the same input from the change on and mixed through the same BODY smoother

#### Scenario: BODY above 0 is unchanged
- **WHEN** a broadband signal passes through the post chain with BODY 2, before and after this change
- **THEN** the outputs are bit-identical

#### Scenario: BODY 0 matches no body
- **WHEN** BODY is 0 and a broadband stereo signal passes through the post chain with space off
- **THEN** the output equals the same chain with the body stage removed, sample for sample
