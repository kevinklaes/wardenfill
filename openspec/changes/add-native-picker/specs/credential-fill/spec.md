## ADDED Requirements

### Requirement: Picker panel
The system SHALL show the picker as a non-activating panel that lists the logins for the page, lets the user search every login by name or username, and offers fill, copy username, copy password and fill one-time code from the keyboard.

#### Scenario: PICK-001 Return fills the preselected login
- **WHEN** the picker opens on a page with one saved login and the user presses Return
- **THEN** that login is filled

#### Scenario: PICK-002 Arrow keys
- **WHEN** two logins are saved for the page and the user presses Down, then Return
- **THEN** the second login is filled; Up at the top and Down at the bottom stay put

#### Scenario: PICK-003 Escape
- **WHEN** the user presses Escape
- **THEN** the picker closes and nothing is typed

#### Scenario: PICK-010 Search finds a login saved elsewhere
- **WHEN** the user types part of the name of a login saved for another site and presses Return
- **THEN** filling it needs the "isn't saved for this site" confirm, and declining types nothing

#### Scenario: PICK-011 Search words
- **WHEN** the user types words
- **THEN** only logins whose name or username contains every word are listed, the first is selected, and with no match Return does nothing and the hint says no login matches

#### Scenario: PICK-012 Clearing the search
- **WHEN** the user deletes the search text
- **THEN** the original list and preselection come back

#### Scenario: PICK-013 Editing keys in the search box
- **WHEN** the user presses ⌘A, ⌘C, ⌘X or ⌘V in the search box, with Caps Lock on or off
- **THEN** the text is selected, copied, cut or pasted, and the list follows a cut, a paste or typing over the selection as with any other typing; with Shift, Option or Control as well, none of this happens

#### Scenario: PICK-020 Copy username or password
- **WHEN** the user presses ⌘1 or ⌘2
- **THEN** the username or password is copied as concealed, the password is cleared after 15 seconds, and nothing is typed

#### Scenario: PICK-021 Fill one-time code
- **WHEN** the user presses ⌘3 on a login with a code in a code field
- **THEN** the current code is typed; on a login without one, nothing is typed and the notice says it has no code

#### Scenario: PICK-030 Click a row
- **WHEN** the user clicks a row once, even before the panel has keyboard focus
- **THEN** that login is filled

#### Scenario: PICK-031 Long lists
- **WHEN** more than 8 rows are listed and the user moves down past the eighth
- **THEN** the list scrolls to keep the selection visible, and a click fills the row under the pointer

#### Scenario: PICK-040 No secrets in the picker
- **WHEN** the picker opens
- **THEN** it holds names and usernames only, never a password or code secret

#### Scenario: PICK-041 Rows not saved for the site
- **WHEN** a listed or found login isn't saved for the page
- **THEN** its row says "not saved for this site"

#### Scenario: PICK-050 Panel on a Mac
- **WHEN** the user presses the hotkey in a login field in a browser
- **THEN** the panel opens over the browser, typing goes to its search box (if macOS won't give the panel keyboard focus without activating wardenfill, wardenfill activates; the browser is activated again before typing), and Escape or a click elsewhere closes it with focus back in the field
