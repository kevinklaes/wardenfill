## Purpose
Filling a payment card from the vault into the card fields of a web page: which fields count, where a card may be typed, what the user is asked, and what happens to the card's data.

## ADDED Requirements

### Requirement: Cards and logins stay apart
The system SHALL list and search only cards in a picker for a card field, and only logins in every other picker. It SHALL NOT offer an entry as a card when the vault client doesn't report the entry's type.

#### Scenario: CARD-001 Card field lists cards only
- **WHEN** the user presses the hotkey in a field labelled "Card number"
- **THEN** the picker lists the vault's cards and no login, and the picked card's number is typed

#### Scenario: CARD-002 Login field lists and finds logins only
- **WHEN** the user presses the hotkey in a username field and searches for the name of a card
- **THEN** the picker lists logins only and the search finds nothing

#### Scenario: CARD-003 Entry without a type
- **WHEN** the client's list has an entry without a type
- **THEN** that entry stays a login, no card is offered, and the client is named as one that can't list cards

### Requirement: Recognising a card field
The system SHALL recognise the focused field of a web page as card number, name on card, expiry, expiry month, expiry year, security code or billing ZIP from its label, placeholder, identifier, help text and, where the browser passes it on, its `autocomplete` value, which decides when it names a card part. A field that isn't recognised, and every field of a native app, SHALL behave as it does for logins.

#### Scenario: CARD-010 Each part from each source
- **WHEN** a label, placeholder, identifier, help text or `autocomplete` value names a card part, such as "Name on card", `cc-exp` or "Card expiry" with the placeholder `MM`
- **THEN** the field is recognised as that part
- **AND** a placeholder that is only a month (`MM`) or only a year (`YY`, `YYYY`) decides against a text that names both, such as the label "Expiry (month / year)", and the field is the expiry month or the expiry year
- **AND** with the placeholder `MM/YY` that field stays the whole expiry, and an `autocomplete` value that names a card part still decides first

#### Scenario: CARD-011 Words that aren't enough
- **WHEN** a field says only "Name", "Number", "Code" or "Expiry date", or names a library, gift, loyalty, membership or ID card, or says "security code" together with a word for a one-time code and no clear card word
- **THEN** it isn't recognised as a card field

#### Scenario: CARD-012 Password field
- **WHEN** the field is a password field
- **THEN** it is recognised only as a security code, and only by a clear word such as CVC, CVV or CSC; one that says only "Security code" is a login field

#### Scenario: CARD-013 Other fields and native apps
- **WHEN** the user presses the hotkey in a field that isn't recognised, or in a native app's field labelled "Card number"
- **THEN** logins are listed, as before

### Requirement: Security code or one-time code
The system SHALL treat a text field that says only "security code" as a card's security code while a picked card is remembered for the site and the field is on the site itself or in a confirmed frame, and as before in every other case. It SHALL NOT type a one-time code into a field recognised as a card field.

#### Scenario: CARD-020 Without a remembered card
- **WHEN** a login with a one-time code was just filled, no card was picked, and the user presses the hotkey in a field that says only "Security code"
- **THEN** the one-time code is typed

#### Scenario: CARD-021 With a remembered card
- **WHEN** a card is remembered for the site and the user presses the hotkey in that field
- **THEN** the card's security code is typed; in another site's frame that wasn't confirmed, nothing is typed and the press is refused as for logins

#### Scenario: CARD-022 Clear card code after a login
- **WHEN** a login with a one-time code was just filled and the field's identifier is `cvc`, also with the label "Security code"
- **THEN** cards are listed and no one-time code is typed

### Requirement: One-time code called a security code
The system SHALL NOT recognise a field that says "security code" as a card field if any of its texts has a word for a one-time code: one-time, OTP, TOTP, 2FA, two-factor, authenticator, SMS, texted, text message, emailed or sent. Only a clear word for the card's code, such as CVC or "card security code", or the `autocomplete` value `cc-csc` SHALL win over that.

#### Scenario: CARD-023 One-time code while a card is remembered
- **WHEN** a card is remembered and the user presses the hotkey in a field labelled "One-time security code" or "Enter the security code we texted you to confirm your card"
- **THEN** the press behaves as for logins, and nothing of the card is typed

### Requirement: Fill a card field by hand
The system SHALL offer the action "Fill a card field" in its menu, with card number, name on card, expiry date, expiry month, expiry year and security code. The part the user chooses SHALL win over what the field says, and every other rule for cards SHALL apply.

#### Scenario: CARD-030 Unrecognised field
- **WHEN** the user chooses a part for a field that isn't recognised, and picks a card
- **THEN** that part is typed there, and the filling goes on through the card fields that follow

#### Scenario: CARD-031 Field in another site's frame
- **WHEN** the user chooses a part for a field in another site's frame
- **THEN** the same picker and the same confirm come first, and Cancel types and fetches nothing

#### Scenario: CARD-032 Password field, native app or no field
- **WHEN** the user chooses a part other than the security code in a password field, or any part in a native app or outside the page
- **THEN** nothing is typed and the notice says why

### Requirement: Picking a card
The system SHALL fill nothing without a pick, also when the vault has one card, and SHALL NOT preselect a row. The picker SHALL say that it fills a card and name the tab's host. Its rows SHALL show the entry's name, and the brand if the client's list has it, and nothing else of the card.

#### Scenario: CARD-040 Return alone
- **WHEN** the vault has one card and the user presses Return without choosing it
- **THEN** nothing is picked

#### Scenario: CARD-041 What the picker shows
- **WHEN** the card picker opens for a field in another site's frame
- **THEN** it shows the tab's host, the frame's host and the names of the cards, and no number, expiry, name on the card or security code

#### Scenario: CARD-112 No cards in the vault
- **WHEN** the vault has no cards
- **THEN** the picker says so and lists nothing

### Requirement: Remembering the pick
The system SHALL reuse a pick for further presses for 2 minutes, counted from the pick, on the same tab host only. It SHALL forget the pick on lock, sleep, screen lock and a press on another tab host or in another app, also when locking on sleep is turned off. It SHALL keep only the entry's ID, the hosts and the time, in memory only.

#### Scenario: CARD-042 Press after a stop
- **WHEN** the filling stopped at another field and the user presses the hotkey in the next card field within 2 minutes
- **THEN** the filling goes on from there without a picker

#### Scenario: CARD-043 After 2 minutes
- **WHEN** 2 minutes have passed since the pick, also if a field was filled in between
- **THEN** the picker opens again

#### Scenario: CARD-044 Lock and sleep
- **WHEN** the vault was locked, or the Mac slept or locked its screen with locking on sleep turned off
- **THEN** the picker opens again, and a filling that a sleep interrupted for longer than a minute doesn't go on

#### Scenario: CARD-045 Another site
- **WHEN** the user presses the hotkey on another tab host, a subdomain included, or in another app, and then again on the first site
- **THEN** the picker opens again; a new frame host on the same site keeps the pick

### Requirement: Frames of another company
The system SHALL ask before it types a card into a frame whose host isn't the tab's, once per pick and frame host, in a confirm that names both hosts, has Cancel as its default and offers no "always allow". It SHALL type nothing when either host can't be determined, when the address sources disagree, or when a frame of a third host lies in between.

#### Scenario: CARD-050 Confirm names both hosts
- **WHEN** the card field on `shop.example.com` is in a frame of `pay.example.net` and the user confirms
- **THEN** the confirm named both hosts, the field is filled, and further fields from that host need no new confirm for this pick

#### Scenario: CARD-051 Cancel
- **WHEN** the user cancels the confirm
- **THEN** nothing is typed, no card is fetched and the pick is forgotten, also one remembered from an earlier press

#### Scenario: CARD-052 Host can't be read
- **WHEN** the address of the page or the frame can't be read, or not every element up to the window
- **THEN** nothing is typed and no picker opens

#### Scenario: CARD-053 Sources that disagree, or only one
- **WHEN** Accessibility and AppleScript name different hosts
- **THEN** nothing is typed; if only one of them could read the site, an extra confirm comes first and the pick is neither reused nor remembered

#### Scenario: CARD-054 Login in the same frame
- **WHEN** the user presses the hotkey in a password field in that frame, also right after a card was filled there
- **THEN** it is refused as before (CTX-020)

#### Scenario: CARD-055 Frame of a third site in between
- **WHEN** a frame from a third host lies between the page and the field's frame
- **THEN** nothing is typed and the notice names that host

#### Scenario: CARD-056 Filling reaches a frame that isn't confirmed
- **WHEN** the name is on the page and the next field is in a frame of another host
- **THEN** the filling stops and the notice names that host; the press in that field asks only the confirm, and the rest is filled

### Requirement: Secure pages only for cards
The system SHALL type a card only when the page, the frame and every frame in between are https or on a loopback address. The http allowlist SHALL NOT count for cards.

#### Scenario: CARD-060 Page or frame over http
- **WHEN** the page or the frame is http, also on an allowlisted host and also for a later field of the form
- **THEN** nothing is typed there and the notice names the insecure host

#### Scenario: CARD-061 Loopback
- **WHEN** the page is on `http://localhost` or `http://127.0.0.1`
- **THEN** the card is filled

### Requirement: Expiry
The system SHALL type the expiry in the form the field asks for: `MM/YY`, `MM/YYYY`, `MMYY`, or month and year in fields of their own, with two digits for the month. Without a hint it SHALL type `MM/YY`, and two digits in a field for the year. It SHALL NOT type a month or year that is missing or not valid, or choose a value in a dropdown.

#### Scenario: CARD-070 Every form
- **WHEN** the entry has month `3` and year `2029`, and the hint is `MM / YY`, `MM/YYYY`, `MMYY` or none
- **THEN** `03/29`, `03/2029`, `0329` or `03/29` is typed

#### Scenario: CARD-071 Missing or not valid
- **WHEN** the entry's month or year is missing or isn't a valid date part
- **THEN** no expiry is typed and the notice says so

#### Scenario: CARD-072 Dropdown
- **WHEN** the focused expiry field is a dropdown
- **THEN** nothing is typed, and the notice says to choose by hand without showing the value

### Requirement: One pick fills the card
After the focused field, the system SHALL go on through the card fields that follow it, in the form's order, and type each one that is recognised by itself as a part not yet filled, is empty, and is on the tab's host or a confirmed one. It SHALL press Tab only when the page hasn't moved the focus by itself, pass over at most 3 elements in a row, and stop at any other text field. One notice SHALL say what was filled and what is left, without a value.

#### Scenario: CARD-080 Whole form
- **WHEN** the user picks a card in the first field of a form with number, name, expiry, security code and ZIP, in any order and with the expiry in one field or two
- **THEN** all of them are filled after that one pick

#### Scenario: CARD-081 Page moves the focus on
- **WHEN** the page moves the focus to the next field by itself, at once or within 400 ms
- **THEN** no Tab is pressed and no field is skipped

#### Scenario: CARD-082 One frame per field
- **WHEN** each field is in a frame of its own from the same other host
- **THEN** one pick and one confirm fill them all

#### Scenario: CARD-083 Fields before the focused one
- **WHEN** the user starts in the middle of the form
- **THEN** the fields before that one stay empty

#### Scenario: CARD-084 Any other text field
- **WHEN** a login, one-time code (also one called a security code), e-mail, search or unnamed field comes next, also because a script moved the focus there
- **THEN** the filling stops and nothing is typed in it

#### Scenario: CARD-085 Passing over
- **WHEN** a button, an expiry dropdown or a card field with text in it comes next
- **THEN** it stays as it is and the filling goes on; at a fourth such element in a row it stops

#### Scenario: CARD-086 Part missing in the entry
- **WHEN** the entry has no security code
- **THEN** that field stays empty, the rest is filled and the notice names the security code

#### Scenario: CARD-087 Next field can't be read
- **WHEN** the browser doesn't show the next field
- **THEN** nothing more is typed and the notice says to press the hotkey in the next card field; if Tab leads out of the page, the filling just ends

#### Scenario: CARD-088 Digits only
- **WHEN** the number is saved with spaces or dashes, also if the field puts in spaces while it is typed
- **THEN** only the digits are typed

#### Scenario: CARD-089 Part that was never reached
- **WHEN** the number was filled and the filling ended without coming to an expiry or a security code
- **THEN** the notice names it as not reached

### Requirement: Typing a card
The system SHALL check the app, window, tab, field and both hosts before it types, before every 8 characters and right before the last one, and SHALL stop for good if any of them changed or can't be read. It SHALL NOT press Return, SHALL NOT type a saved line break or tab, and SHALL check the app's signature as for logins.

#### Scenario: CARD-090 Change inside a field
- **WHEN** the focus, window, tab or app changes while a field is being typed, also right before its last character
- **THEN** no further group of characters is typed and the notice names the field to check

#### Scenario: CARD-091 Host changes
- **WHEN** the host of the page or the frame changes, or can't be read any more, during the filling
- **THEN** the filling stops

#### Scenario: CARD-092 No Return
- **WHEN** the site is in the auto-submit list
- **THEN** Return isn't pressed, and Tab is pressed only between two fields

#### Scenario: CARD-093 Signature
- **WHEN** the browser isn't signed by an identified developer, or by another one than before
- **THEN** nothing is typed; the first fill into a browser asks, as for logins

#### Scenario: CARD-104 Line break or tab in a value
- **WHEN** a saved value has a line break or a tab in it
- **THEN** it isn't typed, and the notice names the part

### Requirement: Card data stays secret
The system SHALL fetch only the picked card, once per filling, after the pick and every confirm, and wipe it afterwards. Card data SHALL NOT appear in a log, error, notice, file, clipboard, picker or command line, and the card picker SHALL have no copy action.

#### Scenario: CARD-100 No trace
- **WHEN** fillings finish, stop halfway and fail with debug logging on
- **THEN** the card's number, name and security code are in no log, notice, outcome, file, picker, clipboard or argument of the vault client

#### Scenario: CARD-101 Fetched once and late
- **WHEN** the user picks a card and confirms a frame
- **THEN** only that card is fetched, once, after the confirm

#### Scenario: CARD-102 Card details in a list
- **WHEN** the client's list has card details beside ID, name and brand
- **THEN** they are dropped

#### Scenario: CARD-103 Copy shortcuts
- **WHEN** the user presses ⌘1, ⌘2 or ⌘3 in the card picker
- **THEN** nothing happens and the picker stays open

### Requirement: Cards through the vault client
The system SHALL read cards and their custom fields through `bwx` and through `rbw`. If a client can't list or read cards, the system SHALL say so, name the client and fill nothing.

#### Scenario: CARD-110 Real clients
- **WHEN** a Vaultwarden account has cards with custom fields
- **THEN** listing and reading them through each real client gives every saved value

#### Scenario: CARD-111 Client without cards
- **WHEN** the client can't list cards, or returns something else than a card
- **THEN** the picker or the notice names the client and nothing is typed

### Requirement: Billing ZIP
The system SHALL take the ZIP only from a custom field of the picked card named `ZIP`, `ZIP code`, `Postal code` or `Postcode`, in any letter case, and type it as saved. It SHALL fill a ZIP field only as part of a card, and never one for shipping or delivery.

#### Scenario: CARD-130 Name of the custom field
- **WHEN** the card has a custom field with one of the four names, in any letter case
- **THEN** its value is the ZIP; two such fields with different values count as none

#### Scenario: CARD-131 No ZIP in the entry
- **WHEN** the form has a ZIP field and the card has no ZIP
- **THEN** the rest is filled and the notice says how to add one

#### Scenario: CARD-132 Shipping ZIP
- **WHEN** a ZIP field's label, group or `autocomplete` value says that it is for shipping
- **THEN** it isn't filled

#### Scenario: CARD-133 ZIP field on its own
- **WHEN** the user presses the hotkey in a ZIP field
- **THEN** it is filled while a picked card is remembered, and behaves as for logins otherwise

### Requirement: Card filling on a real Mac
The system SHALL fill cards in the supported browsers through the hotkey and the menu's "Fill a card field", with the same picker panel as for logins but without its copy and code buttons.

#### Scenario: CARD-120 In a real browser
- **WHEN** the user fills a payment form in a real browser, with the hotkey or from the menu, and later puts the Mac to sleep
- **THEN** the panel opens without buttons, the fields that follow are filled, and the pick is forgotten after the sleep
