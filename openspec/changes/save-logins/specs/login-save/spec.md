## Purpose
Saving the login of a web page in the vault, as a new entry or as a new password of a saved one: when it can start, what the user is asked, what is written, what happens to entries that can't be changed safely, and how a generated password gets into the page.

## ADDED Requirements

### Requirement: Saving only on request
The system SHALL save a login only after the user chose "Save a login..." in its menu or ran `wardenfill save`, which do the same. It SHALL NOT offer to save by itself, and the fill hotkey SHALL behave as before.

#### Scenario: SAVE-001 Nothing by itself
- **WHEN** the user signs in with a login that isn't in the vault and does nothing else
- **THEN** no window and no notice appears, and the vault isn't changed

#### Scenario: SAVE-002 Fill hotkey on a sign-up page
- **WHEN** the user presses the fill hotkey in a field of a sign-up or change-password page
- **THEN** the picker for logins opens as before, and nothing is saved

#### Scenario: SAVE-003 Menu item
- **WHEN** the user chooses "Save a login..." in the menu while a browser is in front
- **THEN** the window for the page in front opens, as with `wardenfill save`

### Requirement: Pages a login can be saved for
The system SHALL check the page with the rules for filling a login: a supported browser, an address confirmed by both sources where there are two, https or loopback or an allowlisted http host, no frame of another host, and an app signed by the same developer as before. The focus SHALL be in the page, but needn't be in a field. A refusal SHALL say why and that nothing was saved, and SHALL open no window.

#### Scenario: SAVE-010 Page without https
- **WHEN** the page is `http://shop.example.com` and the host isn't on the http allowlist
- **THEN** no window opens and the notice says that the page isn't secure

#### Scenario: SAVE-011 Allowlisted http host
- **WHEN** the page is `http://router.lan` and that host is on the http allowlist
- **THEN** the window opens and says "Not encrypted"

#### Scenario: SAVE-012 Loopback
- **WHEN** the page is on `http://localhost` or a loopback address
- **THEN** the window opens and says "Not encrypted"

#### Scenario: SAVE-013 Form in another site's frame
- **WHEN** the focus is in a sign-up form in a frame of `id.example.net` on `shop.example.com`
- **THEN** no window opens and the notice names both hosts

#### Scenario: SAVE-014 Address that can't be confirmed
- **WHEN** the two sources name different hosts, or neither can read the address
- **THEN** no window opens and nothing is saved

#### Scenario: SAVE-015 Only one source
- **WHEN** only one of a browser's two sources could read the address
- **THEN** a confirm that names the host comes first, and Cancel ends the run without a form

#### Scenario: SAVE-016 Not a browser
- **WHEN** a native app is in front, also with the focus on a web page inside it, or an app that isn't supported
- **THEN** no window opens and the notice says that logins are saved from browsers only, or that the app isn't supported

#### Scenario: SAVE-017 Signature
- **WHEN** the browser isn't signed by an identified developer, or by another one than before
- **THEN** no window opens and nothing is saved

#### Scenario: SAVE-018 No focused field
- **WHEN** the user has just signed in, and the focus is on the page but in no field
- **THEN** the window opens, and a password can be saved but isn't typed into the page

### Requirement: The form
The system SHALL ask for the login in a window of its own that names the page's host, in punycode for international names, and says when the page isn't encrypted. It SHALL offer the usernames saved for the site, accept a login without a username, and never read the username or the password from the page. It SHALL offer to generate a password, selected when a password field for a new password has the focus, and to type one into a masked field.

#### Scenario: SAVE-020 What the form shows
- **WHEN** the window opens for an allowlisted http page with an international host name
- **THEN** it shows the host in punycode, "Not encrypted" and the usernames saved for the site, each once, and the username may stay empty

#### Scenario: SAVE-021 Generate or type
- **WHEN** the window opens with the focus in a password field, in another field or in none
- **THEN** generating is selected for the password field and typing in the other cases, where the window says that a generated password is only saved; the user can change to the other way

#### Scenario: SAVE-022 Input that can't be saved
- **WHEN** the typed password is empty or has a line break, the length isn't from 8 to 64, or the username has a control character inside
- **THEN** the window stays open and says why

#### Scenario: SAVE-023 Password exactly as typed
- **WHEN** the user types a password that starts with `#` or `-`, has spaces at its ends, quotes or non-ASCII characters
- **THEN** it is taken over exactly like that, and only the username loses the spaces at its ends

### Requirement: Closing without saving
The system SHALL save nothing and forget what was entered when the user cancels, 5 minutes after the form opened, counted over all windows of the run, and on lock, sleep, screen lock, user switch and quit, also when locking on sleep is turned off.

#### Scenario: SAVE-024 Cancel
- **WHEN** the user presses Escape or Cancel in any of the windows
- **THEN** the window closes and the vault isn't changed

#### Scenario: SAVE-025 Five minutes
- **WHEN** 5 minutes have passed since the form opened, also if a later window is open by then
- **THEN** the window closes, what was entered is forgotten and nothing is saved

#### Scenario: SAVE-026 Lock and sleep
- **WHEN** the vault is locked, or the Mac sleeps, locks its screen or changes the user, while a window is open or between the click in the menu and the start of the run
- **THEN** no window stays open or opens, and nothing is saved

#### Scenario: SAVE-027 The window on a real Mac
- **WHEN** the user saves a login on a page in a real browser, pastes a password from another app, and later locks the screen with the window open
- **THEN** a click outside doesn't close the window, pasting works, the lock closes it, and the page has its focus back afterwards

### Requirement: Generated passwords
The system SHALL generate passwords from the operating system's secure random source, with 20 characters and symbols unless the user changes it, a length from 8 to 64, and at least one lower-case letter, upper-case letter, digit and, unless symbols are left out, symbol. It SHALL NOT show a generated password or put it on the clipboard. Without randomness from the system, nothing SHALL be saved.

#### Scenario: SAVE-030 Length and groups
- **WHEN** many passwords of several lengths from 8 to 64 are generated
- **THEN** each has exactly that length and a character of every group

#### Scenario: SAVE-031 Without symbols
- **WHEN** the user leaves symbols out
- **THEN** each password has letters and digits only, with a lower-case letter, an upper-case letter and a digit

### Requirement: New login or update
After an unlock and a sync, the system SHALL look for saved logins that match the page by the URI rules for filling, with their real match types, and have the entered username, compared without letter case and without spaces at the ends. It SHALL offer an update of such a login only, and a new login if there is none. It SHALL save nothing when the sync fails or the vault is locked by then.

#### Scenario: SAVE-040 No such login
- **WHEN** no saved login matches the page and the username
- **THEN** after the confirm a new login is saved with the host as its name, the username, the password and the page's address, and without folder, notes and match type

#### Scenario: SAVE-041 One such login
- **WHEN** one saved login matches the page and the username
- **THEN** an update of that login is offered

#### Scenario: SAVE-042 Several such logins
- **WHEN** more than one saved login matches the page and the username
- **THEN** the user chooses one of them or a new login, and none is selected at the start

#### Scenario: SAVE-043 Same password
- **WHEN** the matching login already has the entered password, also if that entry can't be edited
- **THEN** the notice says that it is already saved, and nothing is written

#### Scenario: SAVE-044 Real match types
- **WHEN** a login with this username is set to match one exact address, and the page has another address of the same site
- **THEN** it isn't offered for an update, and a new login is

#### Scenario: SAVE-045 Lookalike host
- **WHEN** `alice` is saved for `example.com` and the page is on `example.com.evil.test`
- **THEN** a new login is offered, and the confirm names `example.com.evil.test`

#### Scenario: SAVE-046 Letter case and spaces
- **WHEN** `alice@example.com` is saved for the site and the user enters ` Alice@Example.com `
- **THEN** an update of that login is offered

#### Scenario: SAVE-047 Sync fails
- **WHEN** the sync before the form, or the one before the write, fails
- **THEN** nothing is saved and the notice says so

#### Scenario: SAVE-048 Vault locked itself
- **WHEN** the vault client locked itself while the window was open
- **THEN** the run ends with a notice, nothing is saved, and no unlock dialog opens

### Requirement: Confirm before every change
The system SHALL change the vault only after a confirm that names the page's host and the username, or "no username", says whether a new login is saved or a named entry is updated, and has Cancel as its default. The confirm SHALL never show a password or its length. Right before the write, the system SHALL sync and check the entry and the page again, and SHALL save nothing if anything differs from what the user confirmed.

#### Scenario: SAVE-050 New login
- **WHEN** a new login is about to be saved, with or without a username
- **THEN** the confirm says that it is a new login and names the host and the username, or "no username"

#### Scenario: SAVE-051 Update
- **WHEN** an entry is about to be updated
- **THEN** the confirm names the entry, the host and the username, and says that the old password stays in the history, and that a passkey in the entry and its own "autofill on page load" setting would be removed; without an old password, the history isn't mentioned

#### Scenario: SAVE-052 Update with a generated password
- **WHEN** an entry is about to be updated with a generated password
- **THEN** the confirm also says to fill the current password on the page first

#### Scenario: SAVE-053 Return in the confirm
- **WHEN** the user presses Return without choosing a button
- **THEN** the run is cancelled and nothing is written

#### Scenario: SAVE-054 Save as a new login
- **WHEN** the user chooses "Save as a new login" in the confirm of an update
- **THEN** a new login named after the host is saved, and the entry stays as it was

#### Scenario: SAVE-055 Page changed
- **WHEN** the page's host, port or scheme changed while a window was open, or the address can't be read any more, or only one source confirms it where both did
- **THEN** nothing is saved and the notice says so

#### Scenario: SAVE-056 Vault changed
- **WHEN** the entry was changed, removed or added elsewhere while the confirm was open
- **THEN** nothing is saved and the notice says that the vault changed

### Requirement: Saved address
The system SHALL save the page's origin as the address of a new login: scheme, host, and port if it isn't the usual one. It SHALL NOT save a path, query, fragment or user part.

#### Scenario: SAVE-060 Address of a new login
- **WHEN** the page is `https://shop.example.com:8443/join?token=abc#x`, or has a user part, a usual port, an IPv6 address or an international host name
- **THEN** the saved address is `https://shop.example.com:8443`, or the origin of the page in the same way

### Requirement: Entries that aren't edited
The system SHALL edit an entry only if it is known that the entry has no encryption key of its own, doesn't ask for the master password again, belongs to no organization, keeps its notes unchanged, and is a login found by its ID in the vault as just synced. If one of these is false or can't be told, the system SHALL leave the entry as it is, say why in the confirm, and offer a new login instead, named after the host with "(new password)" added.

#### Scenario: SAVE-070 Own encryption key
- **WHEN** the matching entry has an encryption key of its own
- **THEN** the entry isn't edited, and the confirm says why and offers a new login

#### Scenario: SAVE-071 Master password question
- **WHEN** the matching entry asks for the master password again
- **THEN** the entry is neither read nor edited, and a new login is offered

#### Scenario: SAVE-072 Organization
- **WHEN** the matching entry belongs to an organization
- **THEN** the entry isn't edited, and a new login is offered

#### Scenario: SAVE-073 Notes that wouldn't survive
- **WHEN** the entry's notes have a line that starts with `#`, or a blank line at the start or end
- **THEN** the entry isn't edited, and a new login is offered

#### Scenario: SAVE-075 Client's local file missing or unknown
- **WHEN** the client's local vault file is missing, can't be read, or doesn't have the expected content
- **THEN** no entry is edited, and a new login is offered

#### Scenario: SAVE-076 Client's local file is old
- **WHEN** the client's local vault file wasn't written by the sync just done
- **THEN** no entry is edited, and a new login is offered

#### Scenario: SAVE-077 Entry that isn't clearly there
- **WHEN** the entry's ID is missing or there twice in the local file, or the entry isn't a login
- **THEN** the entry isn't edited, and a new login is offered

#### Scenario: SAVE-078 Client that can't update safely
- **WHEN** the vault client is known to lose data in an update
- **THEN** no entry is edited with that client, and a new login is offered

### Requirement: What an update changes
An update SHALL change the entry's password only, and put the old one into its history. The vault client drops some things without showing them: a passkey and the entry's "autofill on page load" setting, which the confirm SHALL warn of, and details that Bitwarden's apps keep for themselves, which the change's design names.

#### Scenario: SAVE-074 Only the password changes
- **WHEN** an entry with notes that survive is updated
- **THEN** its name, username, addresses with match types, one-time-code secret, custom fields, notes and folder stay the same, and the old password is first in the history

### Requirement: Saying what happened
The system SHALL report "Saved" or "Updated" only after it read the entry back with the expected username, address and password, and for an update also with everything else unchanged and the old password first in the history. After an error of the client it SHALL sync and look before it reports anything. It SHALL write at most once per run.

#### Scenario: SAVE-080 Read back as expected
- **WHEN** the entry reads back as expected
- **THEN** one notice says "Saved" or "Updated"

#### Scenario: SAVE-081 Error after the server saved
- **WHEN** the client fails after the server accepted the change
- **THEN** the login is found on the second look, the notice says "Saved", and it is in the vault once

#### Scenario: SAVE-082 Error before the server saved
- **WHEN** the client fails and the look shows that nothing changed
- **THEN** the notice says that nothing was saved

#### Scenario: SAVE-083 Can't tell
- **WHEN** the server can't be reached after the change was sent, or the vault is locked by then
- **THEN** the notice says that the login may have been saved and to check the vault

#### Scenario: SAVE-084 Entry reads back differently
- **WHEN** an updated entry differs in anything but the password and the history
- **THEN** the notice names the entry to check in the web vault

#### Scenario: SAVE-085 No second write
- **WHEN** a write fails in any way
- **THEN** it isn't repeated

### Requirement: Filling a generated password
The system SHALL type a generated password into the page only after it was saved and read back, only into the password field that had the focus at the start, and with the focus checks of a login fill. After it, the system SHALL press Tab once and type the password again only if the next field is an empty password field on the same page that isn't for the current password. It SHALL NOT press Return, and SHALL never type a password into the page that the user typed into the window.

#### Scenario: SAVE-090 Sign-up form
- **WHEN** the user generates a password with the focus in the password field of a form that has a field to repeat it
- **THEN** the login is saved first, and then both fields are filled

#### Scenario: SAVE-091 Next field that isn't filled
- **WHEN** the field after Tab isn't a password field, has text in it, is for the current password, is on another page, or the browser can't tell whether it is empty
- **THEN** nothing is typed there, its content is never asked for, and the notice says that a field to repeat the password wasn't filled

#### Scenario: SAVE-092 Focus moves while typing
- **WHEN** a script moves the focus while the password is typed
- **THEN** the typing stops within 8 characters, and the notice says that the login is saved and that the hotkey fills it

#### Scenario: SAVE-093 No Return
- **WHEN** the site is in the auto-submit list
- **THEN** Return isn't pressed

#### Scenario: SAVE-094 Field that shows its text
- **WHEN** the focused field shows its text
- **THEN** the login is saved and nothing is typed

#### Scenario: SAVE-095 Field for the current password
- **WHEN** the focused field is for the current or old password
- **THEN** the window doesn't generate and says to click into the new password's field first; typing a password stays possible

#### Scenario: SAVE-096 Typed password
- **WHEN** the user typed the password into the window
- **THEN** nothing is typed into the page

#### Scenario: SAVE-097 Saving failed or is uncertain
- **WHEN** the login wasn't saved, or it can't be told whether it was
- **THEN** nothing is typed into the page

#### Scenario: SAVE-098 New login in the picker
- **WHEN** the user presses the fill hotkey right after saving
- **THEN** the picker lists the new login

### Requirement: Secrets while saving
The system SHALL hand passwords and notes to the vault client through its standard input only. Passwords, old passwords and notes SHALL NOT appear in an argument, environment variable, log, error, notice, file or the clipboard, and the client's own error text SHALL NOT be passed on.

#### Scenario: SAVE-100 No trace
- **WHEN** runs finish, are cancelled and fail with debug logging on
- **THEN** the new password, the old password and the notes are in no log, notice, error or file, and not on the clipboard

#### Scenario: SAVE-101 Arguments and environment
- **WHEN** a login is added or updated
- **THEN** the arguments and the environment of the vault client have no password and no notes

### Requirement: Saving through the real clients
The system SHALL save and update logins through `bwx` and through `rbw`. If a client can't do one of them safely, the system SHALL NOT offer it with that client.

#### Scenario: SAVE-110 New logins with unusual characters
- **WHEN** logins are added with passwords that start with `#` or `-`, have spaces at both ends, quotes or non-ASCII characters, and with a username that starts with `-`
- **THEN** each comes back from the server's copy exactly the same

#### Scenario: SAVE-111 Update keeps the rest
- **WHEN** an entry with notes, custom fields of every type, a one-time-code secret, two addresses with match types and a folder, marked as favorite, is updated
- **THEN** on the server only the password, the encrypted text of the notes, the history and the revision date differ, the notes read the same, and the old password is first in the history

#### Scenario: SAVE-112 What the client's own edit does
- **WHEN** the client's own `edit` changes copies of entries with an own key, a passkey, "autofill on page load" and the master password question
- **THEN** the losses are the ones that the change's design names

#### Scenario: SAVE-113 Entries that aren't edited
- **WHEN** wardenfill saves a new password for an entry with an own key, the master password question or notes with a `#` line
- **THEN** that entry is the same on the server as before, and a new login is next to it

#### Scenario: SAVE-114 Change made elsewhere
- **WHEN** an entry is changed on the server after the client's last sync, before the start or while the confirm is open
- **THEN** that change isn't overwritten

#### Scenario: SAVE-115 Client that fails
- **WHEN** the client fails after the server saved the new login, or before
- **THEN** the notice says "Saved" and the login is there once, or it says that nothing was saved

#### Scenario: SAVE-116 Commands of the README
- **WHEN** the README's terminal commands for checking a saved login are run as written
- **THEN** they show the login and the password before it
