## ADDED Requirements

### Requirement: App URIs
The system SHALL treat `macapp://<id>` and `iosapp://<id>` as app URIs. For an app context: base domain, host and exact compare the bundle ID without regard to case; starts with matches the saved ID or an ID that continues it after a dot; regular expression runs on the `macapp://` address; never doesn't match. App URIs SHALL NOT match web pages and web URIs SHALL NOT match apps.

#### Scenario: MATCH-040 Same bundle ID
- **WHEN** the saved URI is `macapp://com.TinySpeck.SlackMacGap` or `iosapp://com.tinyspeck.slackmacgap` and the app is `com.tinyspeck.slackmacgap`
- **THEN** it matches; `https://slack.com` and `slack.com` don't match the app, and the app URI doesn't match `https://slack.com/signin`

#### Scenario: MATCH-041 Lookalike bundle IDs
- **WHEN** the saved URI is `macapp://com.tinyspeck.slackmacgap` and the app is `com.tinyspeck.slackmacgap.evil` or `evil.com.tinyspeck.slackmacgap`, or a starts-with rule `macapp://com.microsoft` meets `com.microsoftevil.teams`
- **THEN** none match, while starts with `macapp://com.microsoft` matches `com.microsoft.teams2`
