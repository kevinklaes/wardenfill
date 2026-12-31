#!/bin/sh
# Run once on a Mac that will run the browser checks (a self-hosted runner),
# with someone at its screen. It sets off every macOS permission prompt the
# checks need, so they can be allowed in one sitting, then reports what is
# allowed. Run it the same way the runner runs jobs (best: the "Runner
# preflight" workflow), because macOS ties each permission to the program
# that asked.
#
#   scripts/runner-preflight.sh [browser ...]
#   (default: Safari "Google Chrome" Firefox)
#
# Each prompt waits up to 3 minutes for a click.

set -u
cd "$(dirname "$0")/.."
BROWSERS="${*:-Safari|Google Chrome|Firefox}"
[ $# -gt 0 ] && BROWSERS="$(printf '%s|' "$@" | sed 's/|$//')"

cargo build --release -q -p wardenfill || exit 1
WF=./target/release/wardenfill
PROBLEMS=0
say() { printf '%s\n' "$*"; }

say "== Accessibility"
if "$WF" doctor | tee /tmp/wardenfill-doctor.txt | grep -q "Accessibility: allowed"; then
  say "OK  Accessibility"
else
  say "Asking for Accessibility now. Allow it in System Settings > Privacy & Security > Accessibility,"
  say "for the program the prompt names, then run this script again."
  "$WF" probe --delay 0 >/dev/null 2>&1 || true
  PROBLEMS=1
fi

OLDIFS=$IFS; IFS='|'
for B in $BROWSERS; do
  IFS=$OLDIFS
  say "== $B"
  if ! osascript -e "id of application \"$B\"" >/dev/null 2>&1; then
    say "MISSING  $B is not installed"; PROBLEMS=1; IFS='|'; continue
  fi
  open -a "$B" "https://example.com/" ; sleep 6
  # probe reads the tab address the same way a fill does; the first time
  # this sets off the "control $B" prompt.
  OUT="$(scripts/with-timeout.sh 180 "$WF" probe --delay 1 2>&1)"
  URL_LINE="$(printf '%s\n' "$OUT" | grep -E "^AppleScript" | head -n 1)"
  FRONT="$(printf '%s\n' "$OUT" | grep -E "^Frontmost app" | head -n 1)"
  say "  $FRONT"
  case "$URL_LINE" in
    "AppleScript tab URL: https://example.com"*) say "OK  $B: tab address readable" ;;
    *"no URL"*) say "OK  $B: no AppleScript (reads the address through Accessibility)" ;;
    *) say "PROBLEM  $B: ${URL_LINE:-no answer; allow the prompt and run again}"; PROBLEMS=1 ;;
  esac
  osascript -e "tell application \"$B\" to quit" >/dev/null 2>&1 || true
  IFS='|'
done
IFS=$OLDIFS

say "== System Events (the one-time-code check pastes with it)"
if scripts/with-timeout.sh 180 osascript -e 'tell application "System Events" to get name of first process' >/dev/null 2>&1; then
  say "OK  System Events"
else
  say "PROBLEM  System Events: allow the prompt and run again"; PROBLEMS=1
fi

say "== Keyboard layouts (the layouts check switches to these)"
for src in com.apple.keylayout.German com.apple.inputmethod.Kotoeri.RomajiTyping.Japanese; do
  if "$WF" input-source list --all | grep -qx "$src"; then say "OK  $src installed";
  else say "PROBLEM  $src isn't installed"; PROBLEMS=1; fi
done

say "== Screen"
if pmset -g | grep -qE "^ *displaysleep +0"; then say "OK  display never sleeps";
else say "NOTE  the display can sleep; set it to never so fills always have a screen"; fi

[ "$PROBLEMS" -eq 0 ] && say "All set." || say "Some permissions still need a click; see above."
exit "$PROBLEMS"
