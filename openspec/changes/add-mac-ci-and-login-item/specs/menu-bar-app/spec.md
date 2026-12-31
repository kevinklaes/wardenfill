## MODIFIED Requirements

### Requirement: Launch at login
The system SHALL offer starting at login when it runs from its app bundle, SHALL say why it is unavailable otherwise, and SHALL start locked.

#### Scenario: APP-030 Start after login
- **WHEN** launch at login is on and the user logs in
- **THEN** the helper is running with the vault locked and no index built

#### Scenario: APP-031 Turning it on and off
- **WHEN** the user turns start at login on, then off, from wardenfill.app
- **THEN** macOS reports it on (or waiting for approval in Login Items), then off; run as a bare binary, it says start at login needs wardenfill.app
