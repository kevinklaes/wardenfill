## ADDED Requirements

### Requirement: Touch ID state in the app
The system SHALL show whether Touch ID unlock is on in the menu and in `wardenfill doctor`, and SHALL offer the Touch ID setup from both the menu and the command line (`wardenfill touchid`).

#### Scenario: APP-040 Menu item
- **WHEN** Touch ID unlock is off and the user opens the menu
- **THEN** the menu has "Set up Touch ID unlock..." which runs the setup, and after it the item reads "Touch ID unlock: on"

#### Scenario: APP-041 Command and doctor
- **WHEN** the user runs `wardenfill doctor`, then `wardenfill touchid`, then `wardenfill doctor`
- **THEN** doctor first says Touch ID unlock is off with the command to run, the setup reports each change, and doctor then says it is on; running the setup again says it was already on
