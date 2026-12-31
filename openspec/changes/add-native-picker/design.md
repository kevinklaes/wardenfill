# Design: add-native-picker

## Model and view
`core::picker_model::PickerModel` holds everything the picker does: rows, search, selection, scrolling, which key gives which choice, and the text of the hint line. The macOS panel only draws it and turns keys into `Key` values. Tests drive the model with key sequences through the real engine (`KeyScriptPicker`), so the same logic is covered on every OS.

`core::settings_form::SettingsForm` does the same for the settings window: fields as typed, `apply` returns the new settings or a list of per-field problems. `switch_hotkey` registers the new hotkey before unregistering the old one, so a refused hotkey leaves the old one working.

## Panel (spike 0.5)
- `NSPanel` with `NonactivatingPanel | Titled | FullSizeContentView`, title hidden, floating at pop-up menu level, on all Spaces and over full-screen windows. Titled panels can become key without activating the app, so typing goes to the search box while the browser stays active.
- An `NSTextField` delegate turns moveUp:/moveDown:/insertNewline:/cancelOperation: into keys and reports text changes. ⌘1/2/3 are key equivalents of small buttons on the bottom line (also clickable). Each row has a transparent button for clicks.
- The panel runs on the main thread in its own event loop (`nextEventMatchingMask` / `sendEvent`) until there's a choice. From the menu app's worker thread it is dispatched to the main queue; from `wardenfill fill` it runs directly after a one-time `finishLaunching`.
- Losing key status (a click elsewhere) closes it without a choice.
- Rows and buttons accept the first click (`acceptsFirstMouse`), so one click fills even when the panel isn't key yet. If the panel didn't become key, wardenfill activates itself so typing reaches the search box (found in the first Mac run: clicks needed a double click and keys didn't reach the panel).
- The bottom buttons are labelled as what they do: Copy username ⌘1, Copy password ⌘2, Fill code ⌘3.

## Speed
- The app's signer is read from the running process through the Security framework (`SecCodeCopyGuestWithAttributes`, `SecCodeCheckValidity`, `SecCodeCopySigningInformation`), which takes milliseconds. Running `codesign` on the app bundle re-hashes the whole app (seconds for a browser) and is only the fallback.
- The vault client's version is checked once per process, not on every press.
- `wardenfill fill --timing` prints how long each step took, without sites or secrets.
- After it closes, the engine returns focus to the browser and re-checks the field before typing, as before.

## Settings window
A normal window with labelled text fields, checkboxes, a problems area, and Save, Cancel and "Open settings file" (for `extra_apps`). Saving writes `settings.json` and tells the worker to reload. The vault client path and the sleep hooks are read at start-up, and the window says a new client path is used after a restart.
