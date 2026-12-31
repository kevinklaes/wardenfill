## MODIFIED Requirements

### Requirement: Supported browsers
The system SHALL fill only when the frontmost app is a supported browser or a supported native app (see native-apps), identified by bundle ID. Supported browsers: Orion, Safari, Google Chrome (Beta, Dev, Canary), Chromium, Brave (Beta, Nightly), Microsoft Edge (Beta, Dev), Arc, Vivaldi, Opera, DuckDuckGo, Firefox (Developer Edition, Nightly), Zen, LibreWolf and Floorp.

#### Scenario: CTX-001 Unsupported app
- **WHEN** the user presses the hotkey while an app that is neither a supported browser nor a supported app is frontmost
- **THEN** nothing is typed and a small notice says this app isn't supported yet

## ADDED Requirements

### Requirement: Browsers without an AppleScript tab URL
For a supported browser that has no AppleScript tab URL (the Firefox family, Opera, DuckDuckGo), the system SHALL use the Accessibility URL of the web area around the focused field as the page URL, SHALL NOT ask the browser over AppleScript, and SHALL apply the frame, https and match checks as for other browsers.

#### Scenario: CTX-040 Accessibility URL alone
- **WHEN** the focused field is in Firefox on `https://accounts.google.com` and Firefox's accessibility tree reports that URL for the field's web area
- **THEN** the context host is `accounts.google.com` and the fill needs no extra confirm

#### Scenario: CTX-041 No Accessibility URL
- **WHEN** the focused field is in Firefox and no web area URL can be read
- **THEN** nothing is typed and the notice says the page address couldn't be read from Firefox

### Requirement: The same checks in every browser
The system SHALL apply the same page checks in every supported browser.

#### Scenario: CTX-042 Every browser
- **WHEN** the same login page, and the same page with the login in another site's iframe, are opened in each supported browser
- **THEN** the first fills and the second is refused naming the frame's host, in every browser

### Requirement: Turning a browser or app off
The system SHALL let the user turn off a built-in browser or app by bundle ID in settings (`disabled_apps`).

#### Scenario: CTX-043 Disabled browser
- **WHEN** `disabled_apps` contains `com.google.Chrome` and the user presses the hotkey in Chrome
- **THEN** nothing is typed and the notice says Chrome isn't supported
