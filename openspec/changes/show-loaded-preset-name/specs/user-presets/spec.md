## ADDED Requirements

### Requirement: The browser names only a preset that was loaded
The preset browser SHALL show a preset's name only when that preset was loaded, saved or imported in this instance or in the project it was restored from. Otherwise it SHALL show "Init" when every parameter is at its default and "Unsaved sound" when one isn't. The name SHALL be saved with the host's project state.

#### Scenario: A new instance
- **WHEN** the editor opens on a new instance
- **THEN** the browser shows "Init" and no menu entry is highlighted

#### Scenario: A project keeps the name
- **WHEN** a preset is loaded, the project is saved and reopened, and the editor opens
- **THEN** the browser shows that preset's folder and name

#### Scenario: A project from before the name was saved
- **WHEN** a project without a saved name and with a non-default sound is reopened
- **THEN** the browser shows "Unsaved sound"

#### Scenario: The preset no longer exists
- **WHEN** a project names a user preset that isn't in the user folder any more
- **THEN** the browser shows the saved name, with no menu entry highlighted

#### Scenario: Arrows with nothing loaded
- **WHEN** no preset is loaded and the player clicks ›
- **THEN** the bank's first preset loads and the browser shows its name
