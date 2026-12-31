# Proposal: fill-on-first-press

## Why
Run as an app on macOS 27.3, wardenfill told the user to click into the login field although they had. Two causes looked the same: a browser that has just started shows its pages to Accessibility only after the first question, and macOS 27.3 can allow an app to read a browser but not its pages. The notice itself was sent through AppleScript, so a click on it opened Script Editor.

## What Changes
- **First press:** when the browser shows no login field yet, wardenfill keeps looking for up to 1.5 seconds before it says so.
- **Permission:** when macOS refuses to let wardenfill read the field, the notice says that and where to allow it. The place depends on the macOS version: System & App Protection Override from 27.3, Accessibility before.
- **Notices:** the app sends its own notifications. The bare binary still uses AppleScript, because macOS allows it only for an app bundle.
