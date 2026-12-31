# Design: fill-credit-cards

## What the clients return
The adapter was written from the published source of `bwx-cli` 2.3.1 and `rbw` 1.15.0; both have the same shape. The Tier A test `card_110_list_and_get_of_a_card_with_real_client` compares every key and value below with what each real client prints, against a throwaway Vaultwarden. If a client prints something else, that test fails.

`list --raw`, one entry. There is no brand, so the picker shows the name only:

```json
{"id": "0b7c…", "name": "Everyday card", "user": null, "folder": null, "uris": null, "type": "Card"}
```

`get --raw ID` (invented values). There is no type, and each value in `data` can be null:

```json
{
  "id": "0b7c…",
  "folder": null,
  "name": "Everyday card",
  "data": {
    "cardholder_name": "wfcard-Alice Everyday",
    "number": "9999 1234 5678 9012",
    "brand": "Other",
    "exp_month": "3",
    "exp_year": "2029",
    "code": "917"
  },
  "fields": [
    {"name": "Card PIN", "value": "wfsecret-card-pin", "type": "hidden"},
    {"name": "postal CODE", "value": "00501", "type": "text"}
  ],
  "notes": null,
  "history": []
}
```

So both clients return custom fields, and the ZIP can come from there. An entry without a type stays a login, as before. If a list has one, the client can't tell cards apart, and the picker names the client instead of guessing.

## A path of its own
Cards don't go through the login path. They have their own context check, guard, request and secret types, and a picker that returns an entry ID or nothing.

- CTX-020 needs no exception, because the check that refuses a login in another site's frame isn't touched.
- A card can't get into a list of logins, or a login into a list of cards.
- Copying and one-time codes can't happen in a card picker: there is no action to return.

The alternative was a switch in the login path that allows frames for cards. One mistake there would have loosened the rule for passwords.

One function, `card_place`, works out the tab host and the frame host. The first check, the remembered pick, the guard and every step of the filling use it, so they can't disagree.

## Two clocks for the 2 minutes
The clock that measures time spans can stand still while a Mac sleeps. The pick must also be less than 2 minutes old on the wall clock, so a long sleep ends it even if no sleep notice arrived. A wall clock that was set back ends it too. The app forgets the pick on sleep, screen lock and user switch as well, also when locking on sleep is turned off.

## No frame of a third company in between
The confirm names the tab's host and the host of the field's own frame. A frame between them from a third host wouldn't be named, so nothing is typed there, and the notice names it. If the way up to the window can't be read to its end, the tab's host would be a guess, so that is refused too.

## The last character on its own
The guard runs before every 8 characters. After the last group it couldn't tell a focus that moved during the typing from one that the page moved because the field was full. For cards the last character is a group of its own, so the guard runs right before it. Only a move after that counts as the page going on.

A page that moves the focus in the middle of a group still gets the rest of that group, at most 7 characters, in its next field, as with logins. The filling stops there.

## Waiting before Tab
Many payment forms move the focus on when a field is full. A Tab on top of that would skip a field. So wardenfill looks at the focus for up to 400 ms and presses Tab only if it is still in the same field. After Tab it waits up to 500 ms. A field counts as next once two looks in a row show it, because forms often pass through "nothing" or the frame itself on the way.

Whether 400 ms is enough in real browsers isn't known yet. A page that is slower can lose a field, but never gets a value in the wrong one: each field is recognised by what it says about itself, never by its position, and has to be empty.

Some browsers' Tab jumps over dropdowns. The filling then never sees them, so the notice names an expiry or a security code that it didn't reach after the number.

## "Security code"
The words mean a card's code or a one-time code. Alone, they count as a card's code only while a picked card is remembered and the field is on the site itself or in a confirmed frame. A clearer word in any other text of the field, such as the identifier `cvc`, decides for the card.

A word for a one-time code in any text of the field, such as "one-time", `otp` or "texted", rules the card out, also in "Enter the security code we texted you to confirm your card". Only a clear card word or `cc-csc` wins over it. If a payment form uses such a word for the card's code, the field stays empty and the menu action fills it: a missing code costs less than one typed into the wrong field.

## Known limits
- A browser without an AppleScript tab address (Firefox and others) whose Accessibility tree leaves out the page around a frame would show the frame as the page. Then the confirm would be missing. Only a desktop can show whether one does that (task 5.1).
- An identifier such as `id_card_number` reads as "ID card", so the field isn't recognised, whatever its label says.
- If two fields share a label that says month and year, and no placeholder of only `MM`, `YY`, `YYYY`, "month" or "year" tells them apart, each counts as a whole expiry.
- A form without a name or ZIP field never counts as complete, so the notice can ask for another press although nothing is left.
