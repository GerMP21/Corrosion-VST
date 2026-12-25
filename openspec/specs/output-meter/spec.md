# output-meter Specification

## Purpose

Defines the editor's output level meter: the level it shows, how it falls, how it marks the output limiter working, and what it must not change.

## Requirements

### Requirement: The meter shows the level leaving the plugin
The editor SHALL show the left and right peak levels of the plugin's final output, after the output limiter, on a decibel scale from −60 to 0 dBFS, next to the OUTPUT fader.

#### Scenario: Known level
- **WHEN** the final output peaks at −12 dBFS on the left and −24 dBFS on the right
- **THEN** the left bar stands at −12 dB and the right bar at −24 dB, each within 0.5 dB

#### Scenario: Silence
- **WHEN** the output has been silent for five seconds
- **THEN** both bars are empty, their place still visible, and the meter asks for no more redraws

### Requirement: The meter shows the output limiter working
The meter SHALL turn red while the signal entering the output limiter exceeds the Analog Ceiling by more than 0.1 dB, in both limiter modes, reaching full red at 6 dB over.

#### Scenario: Output pushed into the limiter
- **WHEN** OUTPUT is raised until the signal entering the limiter is 6 dB over the ceiling, in Hard and in Lookahead mode
- **THEN** the next editor frame draws the bars at full red

#### Scenario: Under the ceiling
- **WHEN** the signal entering the limiter stays under the ceiling
- **THEN** the bars show no red, even if the diode stage is clipping

### Requirement: The meter rises at once and falls steadily
The bars and their red SHALL rise to a new peak in the next editor frame and fall at 20 dB per second.

#### Scenario: Short peak
- **WHEN** a single loud sample reaches 0 dBFS and silence follows
- **THEN** the next frame shows it, and one second later the bar stands at −20 dB within 1 dB

#### Scenario: Window opened after a loud passage
- **WHEN** a loud passage plays with the editor closed, stops, and the editor opens
- **THEN** the meter starts empty

### Requirement: Metering never changes or interrupts the audio
Metering SHALL leave every output sample unchanged and SHALL NOT allocate or lock on the audio thread, whether the editor is open or closed.

#### Scenario: Same samples
- **WHEN** the same notes are rendered before and after this change
- **THEN** the outputs are bit-identical

#### Scenario: No allocation
- **WHEN** a block with notes sounding is processed under the allocation checker
- **THEN** no allocation is reported

### Requirement: The web app has the same meter
The web app's editor SHALL show the output level and the limiter's work from its own engine as the plugin does.

#### Scenario: Loud chord in the web app
- **WHEN** a chord drives the web engine's output limiter
- **THEN** its next report carries both peaks and the amount over the ceiling, and the editor draws the bars red
