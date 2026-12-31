## ADDED Requirements

### Requirement: Supported browsers
The system SHALL fill only when the frontmost app is a supported browser identified by bundle ID: Orion in the first milestone; Safari, Chrome, Brave, Arc and Edge in the same release.

#### Scenario: CTX-001 Unsupported app
- **WHEN** the user presses the hotkey while a non-browser app is frontmost
- **THEN** nothing is typed and a small notice says this app isn't supported yet

### Requirement: Page URL from the focused field
The system SHALL determine the page URL from the web area that contains the focused element using Accessibility, and SHALL cross-check it against the browser's current-tab URL from AppleScript.

#### Scenario: CTX-010 Both sources agree
- **WHEN** the focused field is in an Orion tab on `https://login.example.com` and AppleScript reports the same host
- **THEN** the context host is `login.example.com`

#### Scenario: CTX-011 Sources disagree
- **WHEN** the Accessibility URL host and the AppleScript host differ
- **THEN** nothing is typed and the picker says the page couldn't be confirmed

#### Scenario: CTX-012 URL can't be read
- **WHEN** neither source returns a URL, or Automation permission for the browser is denied
- **THEN** nothing is typed and the notice says which permission or source is missing

#### Scenario: CTX-013 Single source only
- **WHEN** only AppleScript returns a URL and the focused element is inside the front window's web content
- **THEN** the picker marks the site as unconfirmed and requires an extra confirm before filling

#### Scenario: CTX-014 Focus not in web content
- **WHEN** the focused element is the browser's address bar or another browser control
- **THEN** nothing is typed and the notice asks the user to click into the login field

### Requirement: Cross-origin frames
The system SHALL refuse to fill by default when the focused field's document host differs from the top-level tab host.

#### Scenario: CTX-020 Login in a cross-origin iframe
- **WHEN** the focused password field is inside an iframe from `auth.vendor.com` on a page from `shop.example.com`
- **THEN** nothing is typed and the picker shows both hosts and why it stopped

#### Scenario: CTX-021 Login in a same-origin iframe
- **WHEN** the focused field is inside an iframe from the same host as the tab
- **THEN** the fill proceeds as normal

### Requirement: Secure pages only
The system SHALL fill only on `https` pages, except `localhost`, loopback addresses and hosts the user added to an allowlist.

#### Scenario: CTX-030 Allowlisted LAN host
- **WHEN** the user has allowlisted `http://router.lan` and fills there
- **THEN** the fill proceeds and the picker shows a "not encrypted" marker
