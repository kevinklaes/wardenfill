# Tasks: save-logins

- [x] 1.1 Page checks for saving, the saved address, fields for the current password, reading a password field without its content. (SAVE-060)
- [x] 1.2 Generated passwords. (SAVE-030, SAVE-031)
- [x] 1.3 Form, choice and confirm as models without a UI. (SAVE-020…023)
- [x] 2.1 Read an entry, tell whether it can be edited, add a login, set a password, through `bwx` and `rbw`. (SAVE-070…078)
- [x] 2.2 Tier A tests of what the clients do to an entry. They run in CI only; `design.md` names the test for each fact. (SAVE-110…112)
- [x] 3.1 One run: check, ask, decide, confirm, decide again, write once, read back. (SAVE-001, SAVE-002, SAVE-010…018, SAVE-024…026, SAVE-040…056, SAVE-070…085)
- [x] 3.2 Type a generated password into the page, and the tests that no secret leaks. (SAVE-090…101)
- [x] 3.3 Tier A tests of the whole run. They run in CI only. (SAVE-113…115)
- [x] 4.1 The window on a Mac, "Save a login..." in the menu, `wardenfill save`, closing on lock and sleep.
- [x] 4.2 Sign-up and change-password pages on the test site, their Linux tests, and cases in `scripts/e2e-mac.sh`.
- [x] 4.3 README with commands that a test runs, docs/mac-testing.md, changelog. (SAVE-116)

Not run yet. These need a Mac with a desktop (SAVE-003, SAVE-027).

- [ ] 5.1 After the menu and after each window, the browser's page still has the focus that wardenfill reads, also on a page without a focused field.
- [ ] 5.2 Paste, Tab, Return and Escape in the window, and that Return in the confirm cancels.
- [ ] 5.3 Lock, sleep, screen lock and user switch close the window at once, also with locking on sleep turned off.
- [ ] 5.4 The sign-up and change-password pages in Orion, Safari, Chrome and Firefox, including the field to repeat the password.
- [ ] 5.5 What the browsers report as label and content of empty password fields.
- [ ] 5.6 Every saving case of `scripts/e2e-mac.sh`.
