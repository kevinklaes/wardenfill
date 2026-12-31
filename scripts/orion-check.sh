#!/bin/sh
# Answers the spec's open Orion questions (spike 0.1 and 0.3) on your Mac,
# with no build and no vault:
#   - Does Orion expose the page URL (AXURL) on the web area that holds a
#     focused field?
#   - Does it do so inside iframes, with the frame's own URL?
#   - Is a password field reported as AXSecureTextField?
#   - Does AppleScript report the current tab's URL?
#
# Usage: scripts/orion-check.sh
# Needs: Orion, python3. Grant Terminal Accessibility permission when asked
# (System Settings > Privacy & Security > Accessibility), and allow it to
# control System Events and Orion.

set -eu
cd "$(dirname "$0")/.."
PORT="${WARDENFILL_FIXTURE_PORT:-8765}"
OUT="$(mktemp -d /tmp/wardenfill-orion-check.XXXXXX)"

python3 e2e/fixture-site/server.py "$PORT" >"$OUT/server.log" 2>&1 &
SERVER=$!
trap 'kill $SERVER 2>/dev/null || true' EXIT INT TERM
sleep 1

ORION_ID=com.kagi.kagimacOS

check() {
  name="$1"; path="$2"; hint="$3"
  open -a Orion "http://localhost:$PORT$path"
  printf '\n== %s ==\n' "$name"
  echo "Orion opens http://localhost:$PORT$path. $hint"
  echo "Click into that field in Orion now. Probing in 8 s..."
  sleep 8
  # Bring Orion forward only if it isn't already: activating an app that is
  # already in front can move focus off the field you clicked.
  FRONT="$(osascript -e 'tell application "System Events" to get bundle identifier of first process whose frontmost is true' 2>/dev/null || true)"
  if [ "$FRONT" != "$ORION_ID" ]; then
    echo "  (Orion wasn't in front; skipping this page. Click into the field in Orion, not the terminal.)"
  fi
  osascript -l JavaScript scripts/ax-probe.js >"$OUT/$name.json" 2>"$OUT/$name.err" || true
  python3 - "$OUT/$name.json" "$OUT/$name.err" <<'PY'
import json, sys
try:
    d = json.load(open(sys.argv[1]))
except Exception:
    print("  probe failed:", open(sys.argv[2]).read().strip()); sys.exit(0)
f = d.get("focused") or {}
print("  app:", d["app"], d["bundle_id"])
print("  focused:", f.get("role"), f.get("subrole") or "")
if f.get("role") not in ("AXTextField", "AXTextArea", "AXComboBox"):
    print("  NOTE: the focus wasn't in a text field, so this page's result doesn't count. Run again and click into the field.")
print("  ancestry:", " > ".join(r or "?" for r in d.get("ancestry", [])))
for i, w in enumerate(d.get("web_areas", [])):
    print(f"  web area {i}: AXURL listed: {w.get('has_axurl')}, value: {w.get('url')}, read error: {w.get('url_error')}")
if not d.get("web_areas"):
    print("  web areas: none")
print("  AppleScript tab URL:", d["script_url"] or ("error: " + str(d["script_error"])))
PY
}

check simple /simple "The username field should be focused."
check password /simple-pw "The password field should be focused."
check iframe-same /iframe-same "Click into the username field inside the frame."
check iframe-cross /iframe-cross "Click into the username field inside the frame (it comes from 127.0.0.1)."

python3 - "$OUT" <<'PY'
import json, os, sys
out = sys.argv[1]
def load(n):
    try:
        d = json.load(open(os.path.join(out, n + ".json")))
    except Exception:
        return None
    ok = (d.get("focused") or {}).get("role") in ("AXTextField", "AXTextArea", "AXComboBox")
    return d if ok else None
def yes(b): return "yes" if b else "NO"
def areas(d): return d.get("web_areas", []) if d else []
print("\n== Summary (paste this into the PR) ==")
names = ("simple", "password", "iframe-same", "iframe-cross")
res = {n: load(n) for n in names}
for n in names:
    if res[n] is None:
        print(f"{n}: not counted (focus wasn't in the field)")
p = res["password"] or res["simple"]
if p:
    a = areas(p)
    print("Orion bundle id:", p["bundle_id"])
    print("Web area found around the field:", yes(bool(a)))
    print("AXURL listed on that web area:", yes(any(w.get("has_axurl") for w in a)))
    print("AXURL value readable by System Events:", yes(any(w.get("url") for w in a)))
    print("AppleScript tab URL works:", yes(bool(p["script_url"])))
if res["password"]:
    print("Password field is AXSecureTextField:", yes((res["password"].get("focused") or {}).get("subrole") == "AXSecureTextField"))
for n in ("iframe-same", "iframe-cross"):
    if res[n]:
        a = areas(res[n])
        print(f"{n}: {len(a)} web areas, URLs innermost first: {[w.get('url') for w in a]}")
print("Raw results:", out)
PY
