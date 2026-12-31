## ADDED Requirements

### Requirement: TOTP after a fill
The system SHALL, after filling a login that has a TOTP secret, put the current code on the clipboard with the concealed type, clear it after 30 seconds unless the clipboard changed, and show a notice that the code is ready (Q6 covers turning this off).

#### Scenario: TOTP-001 Code ready after login fill
- **WHEN** the user fills a login that has TOTP
- **THEN** the current code is on the clipboard and the fixture OTP page accepts it when pasted

#### Scenario: TOTP-002 Clipboard cleared
- **WHEN** 30 seconds pass without the clipboard changing
- **THEN** the code is no longer on the clipboard

### Requirement: Fill code into a one-time-code field
The system SHALL type the TOTP code when the hotkey is pressed in a field identified as a one-time-code field, for the login filled on the same site within the last 2 minutes, or offer a "Fill code" action in the picker otherwise.

#### Scenario: TOTP-010 Hotkey on OTP field
- **WHEN** the user filled a login on `example.com` less than 2 minutes ago and presses the hotkey in the OTP field on `example.com`
- **THEN** the current code is typed into the field without opening the picker

#### Scenario: TOTP-011 Code about to expire
- **WHEN** fewer than 3 seconds remain in the current TOTP period
- **THEN** the helper waits for the next period and types the new code

#### Scenario: TOTP-012 Different site
- **WHEN** the last fill was on another site
- **THEN** the picker opens with matches for the current site and a Fill code action for those that have TOTP
