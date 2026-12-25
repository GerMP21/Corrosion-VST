# editor-controls Specification

## Purpose
Defines which plugin parameters the editor must let the user see and change, so no parameter that changes the sound is reachable only through host automation.

## Requirements

### Requirement: Sound-shaping parameters have editor controls
The editor SHALL show a control for each of: resonator Brightness, Thickness, Sync, Note Mode, Limiter Mode, and the Mass, Corrosion, Violence and Brightness macros. Changing a control SHALL change its parameter, and automating the parameter SHALL move the control.

#### Scenario: Control changes the parameter
- **WHEN** the user drags or selects each of these controls in the editor
- **THEN** the corresponding plugin parameter takes the new value

#### Scenario: Automation moves the control
- **WHEN** the host automates each of these parameters
- **THEN** the editor's control shows the automated value

### Requirement: Every audible parameter is reachable
Every plugin parameter that affects the sound SHALL either have an editor control or be listed, with a reason, as intentionally host-only.

#### Scenario: Coverage check
- **WHEN** the editor's controls are compared with the plugin's parameter list
- **THEN** every parameter is either shown in the editor or on the documented host-only list

### Requirement: Parameter controls explain themselves on hover
Each parameter control the editor draws (knob, fader or slider) SHALL show a small information badge (a circled "i") immediately to the right of its label. The badge SHALL be drawn in the same muted colour as the label text, and it SHALL scale with the editor's UI scale. Hovering the badge SHALL show a tooltip of one or two sentences that says what the parameter does and how the sound changes as it goes up. Hovering or dragging the control itself SHALL NOT show the tooltip.

#### Scenario: Hovering the badge shows help
- **WHEN** the pointer rests on the information badge next to a control's label
- **THEN** a tooltip with that parameter's help text appears

#### Scenario: Hovering the control does not show help
- **WHEN** the pointer rests on, or drags, the knob, fader or slider itself, outside the badge
- **THEN** no help tooltip appears

#### Scenario: Badge scales with the UI
- **WHEN** the UI scale changes
- **THEN** the badge's size changes in proportion, and the editor content still fits the window width

### Requirement: Slot help follows the selected model
For exciter and object slot controls, whose meaning depends on the selected exciter or object, the help text SHALL describe the slot's meaning for the model that is currently selected.

#### Scenario: Help changes with the exciter
- **WHEN** the user switches the exciter from one model to another
- **THEN** each exciter slot's tooltip describes that slot as the new model uses it

#### Scenario: Help changes with the object
- **WHEN** the user switches the object
- **THEN** each object slot's tooltip describes that slot as the new object uses it

### Requirement: Selectors show trial help for the selected option
As a trial feature that may be removed later, each selector (combo box) SHALL show the same information badge to the right of its label. Its tooltip SHALL describe the currently selected option in one or two sentences.

#### Scenario: Selector help describes the selection
- **WHEN** the pointer rests on a selector's information badge
- **THEN** the tooltip describes the option that is currently selected

### Requirement: Every drawn control has help text
Every parameter control and selector that the editor draws, for every exciter, object and Space mode, SHALL have non-empty help text.

#### Scenario: Help coverage check
- **WHEN** the editor is rendered for every exciter, object and Space mode, and the drawn controls are collected
- **THEN** every drawn control has non-empty help text of at most two sentences

### Requirement: A fader's label and value are readable at every value
A vertical fader's thumb SHALL stay inside its track at every value, so it never covers the control's label or its value text. Dragging or clicking SHALL place the thumb's centre at the pointer within the thumb's travel, and past either end SHALL set the exact minimum or maximum.

#### Scenario: Release Snap at its default
- **WHEN** a friction exciter's panel is open and Release Snap is at its maximum
- **THEN** its label is drawn clear of the thumb

#### Scenario: At the minimum
- **WHEN** a vertical fader is at its minimum
- **THEN** its value text is drawn clear of the thumb

#### Scenario: Dragging past the end
- **WHEN** the player drags a vertical fader above its track
- **THEN** the parameter is at exactly its maximum

### Requirement: The OUTPUT fader follows Output's taper
The header's OUTPUT fader SHALL sit at the same share of its travel as the host's position for Output, when drawn, dragged and clicked.

#### Scenario: Where levels sit
- **WHEN** Output is at 0 dB and at +20 dB
- **THEN** the fader is drawn at about 57 % and about 76 % of its travel

#### Scenario: Click
- **WHEN** the player clicks the fader at a share of its travel
- **THEN** Output is set to the level the host shows at that same position, and the ends give silence and +40 dB exactly

### Requirement: The CUTOFF knob follows Filter Cutoff's taper
The Filter Bank's CUTOFF knob SHALL sit at the same share of its turn as the host's position for Filter Cutoff, when drawn and when dragged.

#### Scenario: Where frequencies sit
- **WHEN** Filter Cutoff is at 1000 Hz and at 5015 Hz
- **THEN** the knob stands at about 22 % and at 50 % of its turn, and at the ends for 20 Hz and 20 kHz

#### Scenario: Drag
- **WHEN** the player drags the knob from its minimum by half its travel
- **THEN** Filter Cutoff is at the frequency the host shows at half its range

### Requirement: The header's faders show their value
OUTPUT, WIDTH and BODY SHALL show their current value under the fader, OUTPUT in decibels, without overlapping other text or making the header taller.

#### Scenario: Values on a new instance
- **WHEN** a new instance opens
- **THEN** OUTPUT reads +20 dB, and WIDTH and BODY read their defaults

#### Scenario: Every UI Scale
- **WHEN** the editor is drawn at the smallest, the default and the largest UI Scale
- **THEN** each value sits inside its own fader's cell and overlaps no label, badge or track

### Requirement: The header's faders can be moved finely
Dragging a header fader with Shift held SHALL move it by a tenth of the pointer's travel, starting from its current value.

#### Scenario: Fine drag
- **WHEN** the player holds Shift and drags OUTPUT by 10 points
- **THEN** the fader moves by the travel of 1 point

#### Scenario: Shift pressed mid-drag
- **WHEN** the player presses or releases Shift while dragging and doesn't move the pointer
- **THEN** the value doesn't change
