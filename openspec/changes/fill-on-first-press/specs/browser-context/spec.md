## ADDED Requirements

### Requirement: A browser that just started
The system SHALL give a browser up to 1.5 seconds to show the focused login field before it refuses, and SHALL apply every other check to the field it then finds.

#### Scenario: CTX-015 Field shows up late
- **WHEN** the user presses the hotkey in a login field and the browser shows that field only a moment after the first question
- **THEN** the fill proceeds from that one press, without a notice

#### Scenario: CTX-016 Field never shows up
- **WHEN** the browser still shows no login field after 1.5 seconds
- **THEN** nothing is typed and the notice asks the user to click into the login field

### Requirement: Page kept from wardenfill by macOS
The system SHALL say so when macOS refuses to let it read the focused field, and SHALL NOT ask the user to click into the field in that case.

#### Scenario: CTX-017 Access to the browser but not to its pages
- **WHEN** wardenfill has permission and macOS refuses the read of the focused field
- **THEN** nothing is typed and the notice names the browser and the setting that gives wardenfill full access
