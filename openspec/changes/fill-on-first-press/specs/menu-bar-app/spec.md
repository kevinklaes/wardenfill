## ADDED Requirements

### Requirement: Permission page of the macOS version
The system SHALL name the System Settings page that holds its permission on the macOS version it runs on.

#### Scenario: APP-012 Before and from macOS 27.3
- **WHEN** the permission is missing
- **THEN** the notice names System & App Protection Override on macOS 27.3 and later, and Accessibility on earlier versions

### Requirement: Notices from the app itself
The system SHALL send its notices as wardenfill when it runs from its app bundle, and SHALL send none when the user has turned them off.

#### Scenario: APP-050 Click on a notice
- **WHEN** wardenfill.app shows a notice and the user clicks it
- **THEN** no other app opens
