## ADDED Requirements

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
