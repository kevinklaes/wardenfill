## ADDED Requirements

### Requirement: Global hotkey and picker
The system SHALL register a configurable global hotkey (default ⌘⇧L, Q1) that opens a non-activating picker near the focused field, listing matching logins by name and username, with the best match preselected.

#### Scenario: FILL-001 Single match
- **WHEN** the user presses the hotkey in a login field on a page with exactly one matching login
- **THEN** the picker opens with that login preselected, and pressing Return fills it

#### Scenario: FILL-002 Picker latency
- **WHEN** the vault is unlocked and the index is built
- **THEN** the picker appears within 300 ms of the hotkey in 95% of Tier B runs

#### Scenario: FILL-003 Dismiss
- **WHEN** the user presses Escape in the picker
- **THEN** the picker closes, nothing is typed, and keyboard focus is back in the same field

### Requirement: Field-aware fill plan
The system SHALL type the password alone when the focused field is a password field, and SHALL type the username, press Tab and then type the password when the focused field is a text field followed by a password field in the same document.

#### Scenario: FILL-010 Focus in username field
- **WHEN** the focused field is the username field of a simple login form
- **THEN** the fixture server receives the chosen username and password after the user submits

#### Scenario: FILL-011 Focus in password field
- **WHEN** the focused field is the password field
- **THEN** only the password is typed

#### Scenario: FILL-012 Two-step login
- **WHEN** the focused field is a username field and the next focusable field is not a password field
- **THEN** only the username is typed, and the next hotkey press on the following page's password field types the password of the same login without asking again, if within 2 minutes

#### Scenario: FILL-013 JavaScript-controlled inputs
- **WHEN** the login form uses framework-controlled inputs that ignore programmatic value changes
- **THEN** the typed values are accepted and submitted as if a person typed them

#### Scenario: FILL-014 No auto-submit by default
- **WHEN** a fill completes
- **THEN** the helper does not press Return or click submit unless the user has turned on auto-submit for that login or site

### Requirement: Focus guard
The system SHALL verify before typing, before each Tab and after every 8 typed characters that the frontmost app, window, focused element and document host are the ones the fill started with, and SHALL stop typing at once on any change.

#### Scenario: FILL-020 Focus stolen mid-fill
- **WHEN** a script on the page moves focus to another field 300 ms into the fill
- **THEN** typing stops within one chunk, the remaining characters are not typed, and a notice says the fill stopped because focus changed

#### Scenario: FILL-021 User switches app mid-fill
- **WHEN** the user switches to another app while the fill is typing
- **THEN** no further characters are typed into any app

#### Scenario: FILL-022 Field is not a text field
- **WHEN** the focused element is not an editable text or password field
- **THEN** nothing is typed

### Requirement: Keystroke typing independent of keyboard layout
The system SHALL type values as Unicode characters so that the result does not depend on the active keyboard layout or input method.

#### Scenario: FILL-030 Non-US layout
- **WHEN** the active layout is German and the password contains `y`, `z`, `@` and `ü`
- **THEN** the fixture server receives the password exactly

#### Scenario: FILL-031 Input method active
- **WHEN** a Japanese input method is active
- **THEN** the fixture server receives the username and password exactly

### Requirement: Explicit alternative fill actions
The system SHALL offer, as explicit picker actions only, copying the username, copying the password and pasting the password, and SHALL mark copied secrets as concealed and clear them from the clipboard after 15 seconds unless the clipboard changed.

#### Scenario: FILL-040 Copy password
- **WHEN** the user chooses Copy password
- **THEN** the password is on the clipboard with the concealed type and is gone 15 seconds later
