## ADDED Requirements

### Requirement: Spread Width widens the image while keeping the mono level
Raising Spread Width SHALL never narrow the stereo image: the ratio of side to mid energy in the output SHALL not decrease as Spread Width rises, and at Spread Width 1 the side SHALL be at least 3 dB above the dry input's side. A mono input SHALL stay mono, and its low-frequency level SHALL stay within 1 dB across the whole range at the default Listener Proximity (Proximity may still tilt the tone above that).

#### Scenario: Side energy rises with Spread Width
- **WHEN** a stereo noise signal with a side-to-mid ratio of −6 dB passes through the post chain (BODY 0, Space off) at Spread Width 0, 0.25, 0.5, 0.75 and 1
- **THEN** the output's side-to-mid energy ratio does not decrease from one setting to the next, and at 1 it is at least 3 dB above its value at 0

#### Scenario: Mono stays mono
- **WHEN** a mono signal (left equal to right) passes through the post chain at any Spread Width
- **THEN** the left and right outputs are equal within 1e-6 per sample

#### Scenario: Spread doesn't change the mono level
- **WHEN** a 100 Hz mono sine passes through the post chain at Listener Proximity 0.5 and Spread Width 0, 0.25, 0.5, 0.75 and 1
- **THEN** its output RMS at every Spread Width is within 1 dB of its RMS at Spread Width 0

## MODIFIED Requirements

### Requirement: Spread Width is continuous from 0
The spread stage's output SHALL change continuously as Spread Width moves away from 0: at Width 0 it passes the input unchanged, between 0 and 0.05 it fades from the input to the processed spread, and from 0.05 up it is the processed spread. The spread's delay and filters SHALL keep running at Width 0, so leaving 0 never starts from stale state.

#### Scenario: Low tone across the bottom of the range
- **WHEN** a 100 Hz mono sine at 0.5 peak passes the spread stage at proximity 0.5 with Width 0, 0.001, 0.01, 0.025 and 0.05
- **THEN** the output RMS moves monotonically from the Width 0 value to the Width 0.05 value, and Width 0.001 is within 0.1 dB of Width 0

#### Scenario: Leaving Width 0 after a long time
- **WHEN** a 200 Hz sine has played at Width 0.5, then at Width 0 for 2 s while its level changed, and Width then moves back to 0.5
- **THEN** the output peak over the first 10 ms after the move is within 0.5 dB of the steady-state peak at Width 0.5 for the current input (no burst of stale delay or filter state)

#### Scenario: Above the fade range nothing changes
- **WHEN** a pure side signal (left equal to minus right) passes the spread stage at Width 0.05, 0.5 and 1
- **THEN** the output is the processed spread alone, with no dry input faded in: each channel equals the input times `1 + Width` within 1e-6 per sample
