## MODIFIED Requirements

### Requirement: Settings
The system SHALL let the user change, in a settings window, the fill hotkey, the vault client path, the sync interval, the http allowlist, the auto-submit sites, the apps to leave alone, locking on sleep, copying the one-time code after a fill, and the choice of the old dialog picker. It SHALL check every value on Save, name each problem by field, write nothing until all values are valid, keep settings the window doesn't show, and store no vault data.

#### Scenario: APP-020 Change hotkey
- **WHEN** the user sets a new hotkey that no other app has registered
- **THEN** the new hotkey opens the picker and the old one does nothing

#### Scenario: APP-021 Hotkey conflict
- **WHEN** the chosen hotkey can't be registered
- **THEN** the settings window says so and keeps the previous hotkey

#### Scenario: APP-022 Saving valid values
- **WHEN** the user enters valid values, in any of the accepted spellings, and saves
- **THEN** the settings are stored in a normal form, and the window shows them the same way next time

#### Scenario: APP-023 Invalid values
- **WHEN** a value is invalid (a hotkey without cmd, ctrl or alt, an empty client path, an interval outside 1 to 1440, a URL where a host belongs, a bundle id with spaces)
- **THEN** each problem is listed with its field's name and nothing is saved

#### Scenario: APP-024 Settings outside the window
- **WHEN** the user saves without changes
- **THEN** settings the window doesn't show (added apps, typing delay, client kind) are unchanged

#### Scenario: APP-025 Hotkey spellings
- **WHEN** the hotkey is typed as `shift+command+l`, `⌘ + ⇧ + 1` or `ctrl+alt+F5`
- **THEN** it is stored as `cmd+shift+L`, `cmd+shift+1` or `ctrl+alt+F5` and shown with symbols; one key with cmd, ctrl or alt is required

#### Scenario: APP-026 Settings window on a Mac
- **WHEN** the user opens Settings from the menu, makes a mistake, fixes it and saves
- **THEN** the window lists the problem, then saves, closes, and the new values apply without restarting (except the client path)

#### Scenario: APP-027 Editing keys in the settings window
- **WHEN** the user presses ⌘A, ⌘C, ⌘X or ⌘V in a text field of the settings window
- **THEN** the text in that field is selected, copied, cut or pasted, and nothing is stored before Save
