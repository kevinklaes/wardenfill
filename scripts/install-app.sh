#!/bin/sh
# Builds wardenfill.app, puts it in /Applications and opens it.
#
#   scripts/install-app.sh
#
# Run it again to update. The app is signed with this Mac's own certificate
# (scripts/signing-cert.sh), or with CODESIGN_IDENTITY if that is set, so
# macOS keeps its permissions from one build to the next.

set -eu
cd "$(dirname "$0")/.."
APP=/Applications/wardenfill.app

for pid in $(pgrep -x wardenfill || true); do
  case "$(ps -o command= -p "$pid")" in
    "$APP"/*) ;;
    *)
      echo "wardenfill also runs outside $APP (process $pid), for example in a terminal. Quit it there first: both would take the same hotkey." >&2
      exit 1
      ;;
  esac
done

[ -n "${CODESIGN_IDENTITY:-}" ] || scripts/signing-cert.sh
scripts/bundle-app.sh

if pgrep -f "^$APP/" >/dev/null; then
  pkill -f "^$APP/" || true
  for _ in 1 2 3 4 5 6 7 8 9 10; do
    pgrep -f "^$APP/" >/dev/null || break
    sleep 0.5
  done
fi
# Copied first and then swapped, so that a failed copy leaves the old app.
rm -rf "$APP.new"
ditto target/release/wardenfill.app "$APP.new"
codesign --verify --strict "$APP.new"
rm -rf "$APP"
mv "$APP.new" "$APP"
open "$APP"
echo "Installed and opened $APP"
