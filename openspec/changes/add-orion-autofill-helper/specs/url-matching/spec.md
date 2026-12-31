## ADDED Requirements

### Requirement: Bitwarden URI match rules
The system SHALL decide which logins match a page URL using each saved URI's Bitwarden match type (base domain, host, starts with, exact, regular expression, never), defaulting to base domain when a URI has no match type.

#### Scenario: MATCH-001 Base domain
- **WHEN** a login has `https://google.com` with base domain matching and the page is `https://accounts.google.com/signin`
- **THEN** the login matches

#### Scenario: MATCH-002 Base domain does not cross public suffixes
- **WHEN** a login has `https://alice.github.io` with base domain matching and the page is `https://mallory.github.io`
- **THEN** the login does not match

#### Scenario: MATCH-003 Host with port
- **WHEN** a login has `https://nas.local:5001` with host matching and the page is `https://nas.local:5000`
- **THEN** the login does not match

#### Scenario: MATCH-004 Exact
- **WHEN** a login has `https://example.com/login` with exact matching and the page is `https://example.com/login?next=/`
- **THEN** the login does not match

#### Scenario: MATCH-005 Regular expression is case-insensitive and anchored by the pattern only
- **WHEN** a login has regex `^https://.*\.example\.com/` and the page is `https://SSO.Example.com/`
- **THEN** the login matches

#### Scenario: MATCH-006 Never
- **WHEN** a login's only URI for the page's host has match type never
- **THEN** the login does not match

### Requirement: Phishing-resistant host handling
The system SHALL match on the URL's parsed host only, after IDNA normalization, and SHALL NOT let userinfo, path, query or fragment text influence a host or base domain match.

#### Scenario: MATCH-010 Lookalike subdomain
- **WHEN** a login is saved for `bank.com` and the page is `https://bank.com.evil.io/login`
- **THEN** the login does not match

#### Scenario: MATCH-011 Host in query string
- **WHEN** a login is saved for `bank.com` and the page is `https://evil.io/?u=bank.com`
- **THEN** the login does not match

#### Scenario: MATCH-012 Userinfo trick
- **WHEN** a login is saved for `bank.com` and the page is `https://bank.com@evil.io/`
- **THEN** the login does not match

#### Scenario: MATCH-013 Homograph
- **WHEN** a login is saved for `apple.com` and the page host is a punycode lookalike such as `xn--pple-43d.com`
- **THEN** the login does not match, and if the user searches for it the picker shows the page host in punycode

#### Scenario: MATCH-014 HTTP downgrade
- **WHEN** a login is saved for `https://bank.com` and the page is `http://bank.com`
- **THEN** no fill is offered and the picker says the page isn't secure

### Requirement: Match ordering
The system SHALL order matches by match strength (exact, host, base domain, starts with, regex) and then by most recent use on this Mac.

#### Scenario: MATCH-020 Two accounts on one site
- **WHEN** two logins match the page with base domain and one was used last
- **THEN** both are listed and the last-used one is first and preselected

### Requirement: Search fallback with confirmation
The system SHALL let the user search all logins when nothing matches, and SHALL require an explicit confirmation naming the page's host before filling a login that does not match the page.

#### Scenario: MATCH-030 Fill a non-matching login
- **WHEN** no login matches and the user searches and picks one
- **THEN** the picker shows "This login isn't saved for <host>. Fill anyway?" and fills only after the user confirms
