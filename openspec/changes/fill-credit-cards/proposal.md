# Proposal: fill-credit-cards

## Why
wardenfill filled logins only. In a payment form the hotkey offered logins, and in a payment company's frame it refused, so card details had to be copied by hand from the vault.

## What Changes
- **One pick fills the card:** in a card field in a browser, the hotkey lists the vault's cards. After the pick, wardenfill types that field and goes on through the card fields that follow it: number, name, expiry, security code and billing ZIP, whichever the form has. One notice says what was filled and what is left to do by hand.
- **Going on:** the pick is remembered for 2 minutes on the same site, so a press after a stop needs no new pick.
- **Frames of another company:** each pick asks once per company, and names the site and the frame's host. There is no "always allow". A login is still refused in such a frame (CTX-020 stays as it is).
- **Odd forms:** "Fill a card field" in the menu, or `wardenfill fill --card PART`, lets the user say what a field is for.
- **Billing ZIP:** from a custom field of the card entry, because Bitwarden's cards have none.
- **Secure pages only:** https, or this Mac itself. The http allowlist doesn't count for cards.

## Out of scope
- Identities, addresses other than the billing ZIP, other custom fields, saving or editing cards.
- Choosing a value in a dropdown.
- Native apps, and web pages shown inside them.
- Copying or pasting card data.
- Field labels in languages other than English. The page's `autocomplete` values, where the browser passes them on, and the menu action work in any language.

## Impact
- Nothing new is stored: no setting, file or vault entry changes. Going back to the version before is enough to undo it.
- A field called "Card number" on a bank's login page now offers cards instead of logins.
- No browser has run this yet. The open tasks need a Mac with a desktop.
