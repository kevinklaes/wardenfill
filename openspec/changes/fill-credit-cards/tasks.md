# Tasks: fill-credit-cards

- [x] 1.1 Read card entries through `bwx` and `rbw`, with the ZIP from a custom field, and Tier A tests that compare what the clients print. (CARD-003, CARD-102, CARD-110, CARD-111, CARD-130)
- [x] 1.2 Recognise card fields, format the values, word the notice. (CARD-010…012, CARD-070, CARD-071)
- [x] 2.1 Work out both hosts, refuse what isn't secure, guard the typing. (CARD-052…055, CARD-060, CARD-061, CARD-090, CARD-091)
- [x] 2.2 Card picker, as panel and as dialog. (CARD-040, CARD-041, CARD-103)
- [x] 2.3 One press: pick, confirms, the remembered pick, fetch. (CARD-001…045, CARD-050, CARD-051, CARD-101)
- [x] 2.4 Go on through the fields that follow. (CARD-080…092, CARD-131…133)
- [x] 3.1 Read labels, groups and content on a Mac, "Fill a card field" in the menu, `fill --card`, forget the pick on sleep and screen lock.
- [x] 3.2 Payment pages on the test site, their Linux tests, and cases in `scripts/e2e-mac.sh`.
- [x] 4.1 README, docs/mac-testing.md, changelog.

Not run yet. These need a Mac with a desktop (CARD-120), and there is no such runner yet; docs/mac-testing.md has the details.

- [ ] 5.1 Frame and tab address in a payment frame, above all in browsers without AppleScript.
- [ ] 5.2 Whether 400 ms is enough when a page moves the focus by itself, and what Tab reaches.
- [ ] 5.3 What browsers report as content for empty, filled, masked and password fields.
- [ ] 5.4 Hints, groups and `autocomplete` in Orion, Safari, Chrome and Firefox, and a page token that stays the same.
- [ ] 5.5 The field keeps its focus after the menu action; the panel shows no buttons for cards.
- [ ] 5.6 Reuse within 2 minutes in the running app; sleep and screen lock with locking on sleep turned off.
- [ ] 5.7 Every payment case of `scripts/e2e-mac.sh`.
