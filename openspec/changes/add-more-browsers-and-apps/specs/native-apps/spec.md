## ADDED Requirements

### Requirement: Supported apps
The system SHALL support a built-in list of common Mac apps with sign-in fields, identified by bundle ID, and SHALL let the user add apps (`extra_apps`: name, bundle IDs, website domains). Terminals, system password prompts and password managers SHALL NOT be in the built-in list.

#### Scenario: NATIVE-003 App not in the list
- **WHEN** the user presses the hotkey in a native app that isn't in the list or in `extra_apps`
- **THEN** nothing is typed, no picker is shown, and the notice says the app isn't supported

#### Scenario: NATIVE-004 App added by the user
- **WHEN** the user adds an app to `extra_apps` with the domain `discord.com` and presses the hotkey in its sign-in field
- **THEN** logins for `discord.com` are offered, and the chosen one fills after a confirm

### Requirement: Matching apps by bundle ID
The system SHALL match logins to a native app through app URIs on the item: `macapp://<bundle id>` or `iosapp://<bundle id>`, compared without regard to case. App URIs SHALL NOT match web pages and web URIs SHALL NOT match apps.

#### Scenario: NATIVE-001 Login saved for the app
- **WHEN** a login has `macapp://com.tinyspeck.slackmacgap` and the user presses the hotkey in Slack's sign-in field
- **THEN** that login is preselected and fills without an extra confirm, and the picker names "the Slack app"

#### Scenario: NATIVE-002 Login saved by a Bitwarden mobile app
- **WHEN** a login has `iosapp://us.zoom.xos` and the user presses the hotkey in Zoom on the Mac (same bundle ID)
- **THEN** that login is preselected and fills without an extra confirm

#### Scenario: NATIVE-012 Never rule on an app URI
- **WHEN** a login's only URI is a `macapp://` URI with the match rule Never, and the user picks it in that app
- **THEN** the real rule is checked before typing and the fill needs a confirm; declining types nothing

### Requirement: Website logins in apps
When no login is saved for the app, the system SHALL offer logins for the app's website domains as unmatched suggestions, not preselected, and SHALL ask for a confirm naming the app before filling one. When nothing matches either, the picker SHALL offer a search of all logins.

#### Scenario: NATIVE-010 Website login offered
- **WHEN** the only Discord login is saved for `https://discord.com` and the user presses the hotkey in the Discord app
- **THEN** the picker says no login is saved for the Discord app and lists the `discord.com` login, and filling it needs a confirm

#### Scenario: NATIVE-011 Nothing saved for the app or its sites
- **WHEN** no login matches the app or its domains
- **THEN** the picker preselects nothing and offers a search of all logins

### Requirement: App signer check
Before filling into a browser or app, the system SHALL check its code signature. It SHALL refuse unsigned and ad hoc signed apps, SHALL ask the user once before the first fill into each bundle ID and remember the signer (team ID, or Apple), and SHALL refuse when a later fill finds another signer for that bundle ID.

#### Scenario: NATIVE-020 First fill into an app
- **WHEN** the user presses the hotkey in Slack for the first time
- **THEN** a confirm names Slack and its signer; declining types nothing and remembers nothing; accepting fills and later fills don't ask

#### Scenario: NATIVE-021 Signer changed
- **WHEN** an app with Slack's bundle ID is signed by a different team than the one remembered
- **THEN** nothing is typed, no picker is shown, and the notice names both signers and where allowed apps are stored

#### Scenario: NATIVE-022 Unsigned or ad hoc app
- **WHEN** the frontmost app is unsigned, ad hoc signed, or its signature can't be verified
- **THEN** nothing is typed and nothing is remembered

### Requirement: Sign-in pages inside apps
When the focused field is inside web content in a native app, the system SHALL use that content's Accessibility URL, apply the frame and https checks, match it as a web page, and require a confirm because no second source confirms the URL.

#### Scenario: NATIVE-030 Web sign-in inside an app
- **WHEN** Discord shows `https://discord.com/login` in its window and the user presses the hotkey in its password field
- **THEN** the `discord.com` login is matched, and filling needs a confirm saying the page couldn't be confirmed

#### Scenario: NATIVE-031 Other site's frame inside an app
- **WHEN** the focused field is in a frame from another site inside the app's web content
- **THEN** nothing is typed and the notice names the frame's host

#### Scenario: NATIVE-032 Plain http inside an app
- **WHEN** the app's web content is a plain http page
- **THEN** nothing is typed and the notice says the page isn't secure

### Requirement: Filling native fields
The system SHALL fill native text and secure text fields with the same fill plan and focus guard as browser fields.

#### Scenario: NATIVE-040 Password field focused
- **WHEN** the focused field in the app is the password field
- **THEN** only the password is typed

#### Scenario: NATIVE-041 Focus moves during the fill
- **WHEN** focus moves to another field while the app fill is typing
- **THEN** typing stops and the notice says focus changed
