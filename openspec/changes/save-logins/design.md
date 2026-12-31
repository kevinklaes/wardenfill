# Design: save-logins

## Why wardenfill can't read a password typed into a page
A password field gives other programs dots at most, and sometimes the number of characters. A browser extension could read the page itself; wardenfill has none, on purpose. The remaining way would be to record keystrokes, which wardenfill never does.

So wardenfill doesn't notice a sign-in and can't offer to save by itself. There are two ways to get a password into the vault without reading it from the page: wardenfill makes it, or the user types it into wardenfill's own window.

| Way | Where it works |
| --- | --- |
| Type the password into wardenfill's window | In every supported browser whose page address can be read. The page needs no focused field. |
| Let wardenfill generate it | The same. It is typed into the page only where the browser shows the focused password field through Accessibility. |

Both are checked in a simulated browser. **No real browser has run either of them yet** (tasks 5.1 to 5.6).

`Platform::password_field` never asks the system for the value of a field, also not for dots: only for the number of characters. Without that number, the field counts as "can't tell", and nothing is typed there. The reading for cards (`focused_field`) is from before and stays as it is.

## What the clients do to an entry
Read in the published source of `bwx-cli` 2.3.1, `rbw` 1.15.0 and Vaultwarden 1.38.0. The last column names the test that checks it with both real clients against a throwaway Vaultwarden (Tier A, `crates/e2e/tests/tier_a_save.rs`). These tests run in CI only. If one of them contradicts a row, the row is corrected; the rule for editing an entry is never loosened for it.

| Fact, as read | Consequence | Test |
| --- | --- | --- |
| `edit` reads the password from the first line of stdin when stdin isn't a terminal, takes an entry ID, and puts the old password first in the entry's history. | An update needs no editor and no password argument, and the old password is kept. | SAVE-111 |
| `edit` doesn't send the entry's own encryption key, and encrypts the new password with the account's key. Vaultwarden then stores the entry without its key. | Name, username, addresses, one-time-code secret, custom fields and the whole history of such an entry can't be decrypted any more, the password before this edit included. | SAVE-112 |
| `list` fails as a whole when one entry's name can't be decrypted. | After such an edit, the client can't list any entry of the vault. | SAVE-112 |
| `edit` sends only username, password, one-time-code secret and addresses. | A passkey in the entry is removed, and "ask for the master password again" is turned off. | SAVE-112 |
| `edit` replaces the whole login part. | The entry's own "autofill on page load" goes back to its default. | SAVE-112 |
| The same drops what Bitwarden's apps write there by themselves: when the password was last changed, and a checksum of each address. | Both are gone after an update, and neither client shows them. The addresses themselves stay. What an app makes of the missing checksums isn't tested. | SAVE-112 |
| `edit` takes an archived entry out of the archive. | Neither the client nor wardenfill shows that. | none, read only |
| `edit` leaves out "favorite", and the server then keeps it. | Nothing is lost. | SAVE-111 |
| `edit` replaces the notes with the rest of stdin. It drops lines that start with `#`, and blank lines at the start and end. | Notes have to be sent back, and some can't be sent back unchanged. | SAVE-111, SAVE-113 |
| `add` and `edit` work from the client's local copy and send no revision date. | A change made elsewhere since the last sync is overwritten. | none, read only. SAVE-114 checks that wardenfill syncs first |
| `add` and `edit` sync after the server accepted the change. If that sync fails, the command fails. | A failed command doesn't mean that nothing was saved. | SAVE-115 |

How the client is used, read in the same way:

| Fact, as read | Consequence | Test |
| --- | --- | --- |
| Both clients keep the vault in `<cache dir>/<server>:<email>.json`. Each entry has `id`, `org_id`, `key` (null or text) and `master_password_reprompt` (0 or 1). | These four say whether an entry can be edited. Nothing else is taken from the file. | SAVE-111, SAVE-113 |
| The same file holds the access tokens of the account. | It is read into memory that is wiped, and never logged. | none, read only |
| Every sync writes the file again. | Its time of change proves that it is the file of the sync just done. | SAVE-111 |
| `edit` looks for the ID first, and then for a name with that text. | The ID must be in the list right before. | none, read only |
| `get --raw` of an entry that asks for the master password again opens the client's password dialog. | Such an entry is never read. | SAVE-113 |
| `get --raw` and `list --raw` show neither an entry's own key nor a passkey. The local file doesn't show the passkey either. | The confirm of an update always warns of it. | SAVE-112 |

Bitwarden's apps can give each entry a key of its own if the server reports a version from 2024.2.0 on. Vaultwarden 1.38.0 reports 2026.6.0, so entries last saved in a Bitwarden app may often have one. This was read, not measured: nobody has counted such entries in a real vault. Logins that the clients add have none (SAVE-110).

## An entry is edited only on proof
The proof is the client's local file, right after a sync that wrote it. A missing file, an old one or an unknown shape means "can't be edited", and a new login is offered. Entries of an organization aren't edited either: no test covers them.

The alternative was to edit and warn. A warning doesn't bring back a name that nobody can decrypt any more.

## Deciding twice
What to do with the entry is decided once before the confirm, and again after a last sync right before the write, by the same function. If the two results differ in anything, also in a part of the entry that wardenfill doesn't change, nothing is saved.

A change made elsewhere in the second between that sync and the write would still be overwritten, because the clients send no revision date. **Nothing would tell:** `edit` sends the whole entry as the client knew it, so the read-back finds what was expected. The last sync only makes that moment short.

## Save first, then fill
A generated password is typed into the page only after it was read back from the vault. The other order could leave a site with a password that is stored nowhere. The cost: if the site rejects the password, the vault has one that doesn't work. After an update, the old one is in the history.

## A window of its own
The window is wardenfill's own panel, in three steps: form, choice between several entries, confirm. Its behaviour is a model without a UI, which the tests drive.

- The confirm isn't a system alert, because nothing could close that from outside when the Mac locks.
- The confirm's data has no place for a password, so none can get in.
- The 5 minutes start with the form. The question about a site that only one source confirms comes before it and has 5 minutes of its own.
- A field for the password in use now refuses generating, but typing stays possible: a normal sign-in page marks its field `current-password` too.

## Words for "current"
`autocomplete` decides first. Without it, "current", "old" or "existing" in the label, the placeholder or the identifier means the password in use now, also next to "new". The help text doesn't count, because "must differ from your old password" is common there. A wrong yes costs a click into another field. A wrong no would type the new password over the old one, before the site has checked it.

## Known limits
- **Wiping:** a password typed into the window passes through the system's own strings, which no program can wipe. wardenfill copies it once into memory that it wipes. What the client prints, such as an entry with its notes, passes through buffers of the program's libraries before it gets there; those aren't wiped either. This is the same when a login is filled.
- **Arguments:** the client takes the username, the entry's name and the address as arguments only. Other programs of the same Mac can see them for a moment.
- **Passkeys** can't be seen, so an update can remove one after the user agreed to it.
- **Custom fields of the type "linked":** the clients don't print which field they point to, so the read-back can't compare that. SAVE-111 compares it on the server.
- **Letter case:** usernames are compared without it. On a site where it matters, "Save as a new login" is the way out.
- **Labels in other languages:** without `autocomplete`, a field for the current password is recognised by English words only. In another language, wardenfill would generate there and type the new password into that field.
