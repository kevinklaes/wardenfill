## ADDED Requirements

### Requirement: Menu bar status and controls
The system SHALL run as a menu bar app with no Dock icon, showing the vault state (locked, unlocked, error), the last sync time, and the actions Unlock, Lock, Sync now, Settings and Quit.

#### Scenario: APP-001 Status reflects vault
- **WHEN** the vault locks for any reason
- **THEN** the menu bar icon switches to the locked state within 2 seconds

### Requirement: Permission onboarding
The system SHALL check Accessibility and per-browser Automation permissions at launch and before a fill, and SHALL guide the user to the right System Settings pane when one is missing.

#### Scenario: APP-010 Accessibility missing
- **WHEN** the helper lacks Accessibility permission and the user presses the hotkey
- **THEN** nothing is typed and a window explains the permission and opens the Accessibility pane

#### Scenario: APP-011 Automation denied for Orion
- **WHEN** the user has denied Automation for Orion
- **THEN** the notice names Orion and the pane where it can be turned on

### Requirement: Settings
The system SHALL let the user change the hotkey, the lock-on-sleep behavior, the sync interval, the HTTP allowlist, per-site auto-submit, per-site fill method, and the path to `bwx`, and SHALL store settings without any vault data.

#### Scenario: APP-020 Change hotkey
- **WHEN** the user sets a new hotkey that no other app has registered
- **THEN** the new hotkey opens the picker and the old one does nothing

#### Scenario: APP-021 Hotkey conflict
- **WHEN** the chosen hotkey can't be registered
- **THEN** the settings window says so and keeps the previous hotkey

### Requirement: Launch at login
The system SHALL offer launching at login and SHALL start locked.

#### Scenario: APP-030 Start after login
- **WHEN** launch at login is on and the user logs in
- **THEN** the helper is running with the vault locked and no index built
