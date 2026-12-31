#!/bin/sh
# Tier B: a real browser (Orion by default), real bwx, a throwaway
# Vaultwarden in Docker and the local fixture site. The oracle is what the
# fixture site receives.
#
# Usage: [WARDENFILL_E2E_BROWSER=Safari] scripts/e2e-mac.sh [case ...]
#   WARDENFILL_E2E_VW_URL=http://localhost:18080 uses a Vaultwarden that is
#   already running (with signups on) instead of starting one in Docker;
#   the macOS CI job does this.
#   browser: the app name, e.g. Orion, Safari, "Google Chrome", Firefox,
#   "Brave Browser", "Microsoft Edge", Arc, Vivaldi
#   cases: simple password react twostep iframe-same iframe-cross focus-steal
#          totp screen-lock panel panel-escape speed layouts, and lookalike in
#          HTTPS mode; for cards pay pay-split pay-select pay-frames
#          pay-one-frame pay-format pay-auto pay-auto-frames pay-shipping
#          pay-otp pay-email card-frame-cancel card-again; for saving a login
#          signup change-password signup-cross signup-steal
#   (default: all)
#   WARDENFILL_E2E_HTTPS=1 is set by the macOS CI job only: the pages come over
#   https from the hosts in e2e/fixture-site/site.json, with a CA that is
#   trusted during the run. Outside a CI job the script then stops at once.
#
# Needs on the Mac: the browser, Docker (Docker Desktop, OrbStack or colima),
# bwx-cli 2.3.x (see docs/mac-testing.md), Rust (rustup), python3.
# Terminal needs Accessibility permission and permission to control the
# browser. Chromium browsers also need "Allow JavaScript from Apple Events"
# off (the default); wardenfill only reads the tab URL.
# Your own bwx setup is not touched: everything runs in a separate bwx
# profile ("wardenfill-e2e") that is removed at the end.

set -eu
cd "$(dirname "$0")/.."
ROOT="$(pwd)"
PORT=8765
VW_PORT="${WARDENFILL_E2E_VW_PORT:-18080}"
CONTAINER=wardenfill-e2e-vw
PASSWORD="correct horse battery staple wf"
HTTPS="${WARDENFILL_E2E_HTTPS:-}"
ALL="simple password react twostep iframe-same iframe-cross focus-steal totp screen-lock panel panel-escape speed pay pay-split pay-select pay-frames pay-one-frame pay-format pay-auto pay-auto-frames pay-shipping pay-otp pay-email card-frame-cancel card-again signup change-password signup-cross signup-steal layouts"
[ -z "$HTTPS" ] || ALL="$ALL lookalike"
CASES="${*:-$ALL}"

if [ -n "$HTTPS" ]; then
  # First of all, so that nothing is made or trusted outside a CI job.
  scripts/ci-mac-ca.sh check
  scripts/ci-mac-ca.sh remove # what an earlier, killed run left behind
  scripts/ci-mac-ca.sh hosts
else
  case " $CASES " in
    *" lookalike "*) echo "The case lookalike needs HTTPS mode, which works in the macOS CI job only."; exit 1 ;;
  esac
fi

need() { command -v "$1" >/dev/null 2>&1 || { echo "Missing: $1 ($2)"; exit 1; }; }
VW_URL="${WARDENFILL_E2E_VW_URL:-}"
[ -n "$VW_URL" ] || need docker "install Docker Desktop, OrbStack or colima"
need bwx "see docs/mac-testing.md: brew install DrewCarlson/tap/bwx-cli, or cargo install --locked bwx-cli --version 2.3.1"
need cargo "install Rust with rustup"
need python3 "comes with the Xcode command line tools"
BROWSER="${WARDENFILL_E2E_BROWSER:-Orion}"
BROWSER_ID="$(osascript -e "id of application \"$BROWSER\"" 2>/dev/null)" || { echo "Missing: $BROWSER"; exit 1; }
echo "Browser: $BROWSER ($BROWSER_ID)"

echo "Building..."
cargo build --release -q -p wardenfill -p wardenfill-e2e
WF="$ROOT/target/release/wardenfill"
SEED="$ROOT/target/release/wf-seed"

TMP="$(mktemp -d "${TMPDIR:-/tmp}/wardenfill-e2e.XXXXXX")"
ART="$ROOT/e2e-artifacts"

export BWX_PROFILE=wardenfill-e2e
export WARDENFILL_CONFIG_DIR="$TMP/config"
SERVER=""
CA_TRUSTED=""
OWN_VW=""
ORIGINAL_INPUT=""

restore_input() { [ -n "$ORIGINAL_INPUT" ] && "$WF" input-source select "$ORIGINAL_INPUT" >/dev/null 2>&1 || true; }

cleanup() {
  status=$?
  # A second signal must not end this halfway. Not '', which the commands
  # below would inherit: then a hanging one couldn't be stopped.
  trap : INT TERM
  trap - EXIT
  if [ -n "$CA_TRUSTED" ] && ! scripts/ci-mac-ca.sh remove; then
    echo "FAILED: the test CA may still be trusted on this Mac."
    [ "$status" -ne 0 ] || status=1
  fi
  if [ -n "$SERVER" ]; then
    kill "$SERVER" 2>/dev/null || true
    # A signal ends `wait` early, so ask again until the site is gone.
    while kill -0 "$SERVER" 2>/dev/null; do wait "$SERVER" 2>/dev/null || true; done
  fi
  restore_input
  cp "$TMP/fill.log" "$TMP/app.log" "$ART/" 2>/dev/null || true
  bwx stop-agent >/dev/null 2>&1 || true
  [ -n "$OWN_VW" ] && docker rm -f "$CONTAINER" >/dev/null 2>&1 || true
  rm -rf "$HOME/Library/Application Support/bwx-wardenfill-e2e" "$HOME/Library/Caches/bwx-wardenfill-e2e" "$TMP" || true
  exit "$status"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

mkdir -p "$ART"
echo "Browser: $BROWSER ($BROWSER_ID)" >"$ART/results.txt"

echo "Starting the test site..."
if [ -n "$HTTPS" ]; then
  TMPDIR="$TMP" python3 e2e/fixture-site/server.py --https --info "$TMP/site-info.json" >"$TMP/server.log" 2>&1 &
else
  python3 e2e/fixture-site/server.py "$PORT" >"$TMP/server.log" 2>&1 &
fi
SERVER=$!
tries=0
until grep -q "^fixture site on" "$TMP/server.log"; do
  tries=$((tries + 1))
  if [ "$tries" -gt 50 ] || ! kill -0 "$SERVER" 2>/dev/null; then
    echo "The test site didn't start:"
    cat "$TMP/server.log"
    exit 1
  fi
  sleep 0.2
done

# What differs between the two modes. The logins are in crates/e2e/src/fixtures.rs.
if [ -n "$HTTPS" ]; then
  # json_value <file> <python expression over `d`>
  json_value() { python3 -c "import json, sys; d = json.load(open(sys.argv[1])); print($2)" "$1"; }
  SITE="$(json_value "$TMP/site-info.json" 'd["login"]')"
  LOOKALIKE="$(json_value "$TMP/site-info.json" 'd["lookalike"]')"
  CA="$(json_value "$TMP/site-info.json" 'd["ca"]')"
  LOGIN_HOST="$(json_value e2e/fixture-site/site.json 'd["login"]')"
  FRAME_HOST="$(json_value e2e/fixture-site/site.json 'd["frame"]')"
  AUTO_SUBMIT="$(json_value e2e/fixture-site/site.json 'json.dumps(d["domains"])')"
  ITEM="HTTPS test site"; ITEM_USER="https-user"; ITEM_PW="wfsecret-https"
  ITEM_TOTP="HTTPS test with code"
  ITEM_KBD="HTTPS test, other keyboards"; KBD_USER="https-kbd-user"; KBD_PW="yz@ü-wfsecret-https"
  SEARCH="type:https_site ret"
  site_curl() { curl -s --cacert "$CA" --resolve "$LOGIN_HOST:${SITE##*:}:127.0.0.1" "$@"; }

  echo "Trusting this run's CA..."
  CA_TRUSTED=1 # before the call: a trust that stops halfway is undone too
  scripts/ci-mac-ca.sh trust "$(dirname "$CA")"
else
  SITE="http://localhost:$PORT"
  LOGIN_HOST="localhost"; FRAME_HOST="127.0.0.1"
  AUTO_SUBMIT='["localhost"]'
  ITEM="Local fixture site"; ITEM_USER="local-user"; ITEM_PW="wfsecret-local"
  ITEM_TOTP="Local fixture with code"
  ITEM_KBD="Local fixture, other keyboards"; KBD_USER="local-kbd-user"; KBD_PW="yz@ü-wfsecret"
  SEARCH="type:fixture_site ret"
  site_curl() { curl -s "$@"; }
fi

if [ -z "$VW_URL" ]; then
  echo "Starting a throwaway Vaultwarden on port $VW_PORT..."
  docker rm -f "$CONTAINER" >/dev/null 2>&1 || true
  OWN_VW=1
  docker run -d --rm --name "$CONTAINER" -p "127.0.0.1:$VW_PORT:80" \
    -e SIGNUPS_ALLOWED=true -e I_REALLY_WANT_VOLATILE_STORAGE=true \
    -e LOGIN_RATELIMIT_MAX_BURST=1000 -e LOGIN_RATELIMIT_SECONDS=1 \
    -e UNAUTHENTICATED_RATELIMIT_MAX_BURST=1000 -e UNAUTHENTICATED_RATELIMIT_SECONDS=1 \
    -e DOMAIN="http://localhost:$VW_PORT" vaultwarden/server:1.38.0 >/dev/null
  VW_URL="http://localhost:$VW_PORT"
fi
EMAIL="$("$SEED" "$VW_URL" | python3 -c 'import json,sys; print(json.load(sys.stdin)["email"])')"

echo "Logging a test bwx profile in to it..."
cat >"$TMP/pinentry" <<EOF
#!/bin/sh
echo "OK Pleased to meet you"
while IFS= read -r line; do
  case "\$line" in
    GETPIN*) echo "D $PASSWORD"; echo OK ;;
    BYE*) echo OK; exit 0 ;;
    *) echo OK ;;
  esac
done
EOF
chmod 700 "$TMP/pinentry"
bwx config set email "$EMAIL"
bwx config set base_url "$VW_URL"
bwx config set pinentry "$TMP/pinentry"
# Not joined with &&: then a failed login wouldn't stop the script.
bwx login
bwx unlock
bwx sync

mkdir -p "$WARDENFILL_CONFIG_DIR"
"$WF" allow "$BROWSER_ID"
cat >"$WARDENFILL_CONFIG_DIR/settings.json" <<EOF
{
  "vault_client_path": "$(command -v bwx)",
  "auto_submit_sites": $AUTO_SUBMIT,
  "copy_totp_after_fill": true
}
EOF

FAILED=0
result() { echo "$1" | tee -a "$ART/results.txt"; case "$1" in FAIL*) FAILED=1 ;; esac; }

open_page() { # open_page <path> [base URL]
  site_curl -X POST "$SITE/reset" >/dev/null
  open -a "$BROWSER" "${2:-$SITE}$1"
  sleep 3
}

# fill_ended: keeps the log of the last fill and puts what it printed into
# OUTCOME, e.g. Cancelled or Refused("...").
fill_ended() {
  cat "$TMP/last-fill.log" >>"$TMP/fill.log"
  OUTCOME="$(grep -v "^Waiting\|^Cleared" "$TMP/last-fill.log" | tail -n 1)"
  echo "$OUTCOME"
  sleep 2
}

fill() { # fill <item name> <delay>
  # A fill that waits on a macOS permission prompt is stopped after 45 s.
  WARDENFILL_TEST_PICK="$1" scripts/with-timeout.sh 45 "$WF" fill --delay "$2" >"$TMP/last-fill.log" 2>&1 || echo "(fill exit $?)" >>"$TMP/last-fill.log"
  fill_ended
}

# fill_keys <keys> [extra fill args]: a fill through the real picker panel,
# driven by real key presses (see WARDENFILL_TEST_KEYS in the fill command).
fill_keys() {
  keys="$1"; shift
  WARDENFILL_TEST_KEYS="$keys" scripts/with-timeout.sh 45 "$WF" fill --delay 0 "$@" >"$TMP/last-fill.log" 2>&1 || echo "(fill exit $?)" >>"$TMP/last-fill.log"
  fill_ended
}

# Waits for wardenfill's confirm, presses the button named in its argument, as
# a person would, and prints the confirm's text. In a file, because
# with-timeout.sh runs its command without standard input.
cat >"$TMP/answer-confirm.applescript" <<'EOF'
on run argv
  set wanted to item 1 of argv
  repeat 150 times
    try
      tell application "System Events" to tell process "wardenfill"
        repeat with w in (get windows)
          if (exists button "Cancel" of w) and (exists button "Fill" of w) then
            set said to value of static texts of w
            click button wanted of w
            set AppleScript's text item delimiters to " "
            return said as text
          end if
        end repeat
      end tell
    end try
    delay 0.2
  end repeat
  error "no confirm came up"
end run
EOF

# fill_frame <Fill|Cancel>: picks the card in the real panel and answers the
# confirm for the frame with that button. The confirm has to name both hosts.
fill_frame() {
  scripts/with-timeout.sh 40 osascript "$TMP/answer-confirm.applescript" "$1" >"$TMP/confirm.txt" 2>&1 &
  CONFIRMPID=$!
  fill_keys "$CARD_SEARCH"
  wait "$CONFIRMPID" || true
  cat "$TMP/confirm.txt" >>"$TMP/fill.log"
  if ! grep -qF "$FRAME_HOST" "$TMP/confirm.txt" || ! grep -qF "$LOGIN_HOST" "$TMP/confirm.txt"; then
    result "FAIL $c (no confirm that names both hosts: $(cat "$TMP/confirm.txt"))"
  fi
}

# press_keys <System Events command>...: real key presses in the front app.
press_keys() {
  for command in "$@"; do
    osascript -e "tell application \"System Events\" to $command" || true
    sleep 0.5
  done
}

# click_frame: clicks into the field inside the page's frame, or asks a
# person to when that isn't possible.
click_frame() {
  if ! "$WF" click-frame-field >>"$TMP/fill.log" 2>&1; then
    echo "Couldn't click into the frame automatically; click into the first field inside the frame within 6 s."
    sleep 6
  fi
}

# check <ids> <python expression> [username password]: the expression is over
# `subs` (list of submissions), `user` and `pw` (by default those of $ITEM).
check() {
  ids="$1"; expr="$2"
  if site_curl "$SITE/submissions" | python3 -c "
import json, sys
user, pw = sys.argv[1:]
subs = json.load(sys.stdin)
ok = $expr
sys.exit(0 if ok else 1)
" "${3:-$ITEM_USER}" "${4:-$ITEM_PW}"; then result "PASS $ids"; else result "FAIL $ids (got: $(site_curl "$SITE/submissions"))"; fi
}

# What the payment pages get from "Everyday card", an invented card in
# crates/e2e/src/fixtures.rs.
CARD="Everyday card"
CARD_SEARCH="type:everyday ret"
NUMBER='"number": "9999123456789012"'; NAME='"name": "wfcard-Alice Everyday"'
EXPIRY='"expiry": "03/29"'; CODE='"code": "917"'; ZIP='"zip": "00501"'

open_payment() { PAGE="$1"; open_page "/$1"; }

# check_card <fields> [python condition]: the fields that must have arrived
# with something in them, as the inside of a dict; every other one has to be
# empty, and Return must not have been pressed. The page and each frame send
# copies of their own fields, and the last copy of each counts. The condition
# can use `tabs`, the number of Tab presses.
# No CARD ids in here or in the cases: no Mac has run them yet, and
# check-scenarios.py would count an id as proof.
check_card() {
  sleep 1 # a page sends its copy 1.5 s after the last input
  if site_curl "$SITE/submissions" | python3 -c "
import json, sys
last = {}
for s in json.load(sys.stdin):
    if s['case'] == sys.argv[1]:
        last[s['host'], tuple(sorted(s['values']))] = s['values']
tabs = sum(int(v.pop('tabs')) for v in last.values())
returns = sum(int(v.pop('returns')) for v in last.values())
got = {name: value for v in last.values() for name, value in v.items() if value}
sys.exit(0 if got == {$1} and returns == 0 and (${2:-True}) else 1)
" "$PAGE"; then result "PASS $c"; else result "FAIL $c ($OUTCOME; got: $(site_curl "$SITE/submissions"))"; fi
}

# ended <reason>: the last fill's report has to say that it ended like this.
ended() {
  case "$OUTCOME" in
    *"end: $1"*) ;;
    *) result "FAIL $c (should have ended with $1: $OUTCOME)" ;;
  esac
}

# save <username>: saves a login for the page in front with a generated
# password, and agrees to the confirm by itself (see WARDENFILL_TEST_SAVE in
# the save command). OUTCOME is then like Saved { id: "...", page: Both }, and
# SAVED_ID the entry's ID, or empty.
save() {
  # The notice's text is on stderr.
  WARDENFILL_TEST_SAVE="$1" scripts/with-timeout.sh 45 "$WF" save --delay 0 >"$TMP/last-fill.log" 2>>"$TMP/fill.log" || echo "(save exit $?)" >>"$TMP/last-fill.log"
  fill_ended
  SAVED_ID="$(printf '%s\n' "$OUTCOME" | sed -n 's/.*{ id: "\([^"]*\)".*/\1/p')"
}

# save_ended <Saved|Updated> <Both|Stopped>: what the last save has to report,
# and how much of the password went into the page.
save_ended() {
  case "$OUTCOME" in
    "$1 {"*"page: $2 }") ;;
    *) result "FAIL $c (should have ended with $1 and $2: $OUTCOME)" ;;
  esac
}

# send_form: presses Return in the page, as a person would. Saving must not
# have done that, although the site is on auto_submit_sites.
send_form() {
  [ "$(site_curl "$SITE/submissions")" = "[]" ] || result "FAIL $c (the form was sent before anybody pressed Return)"
  press_keys 'key code 36'
  sleep 2
}

# check_save <python expression>: over `subs` (list of submissions) and
# `saved`, the password that the vault now has for the last save. A failure
# shows which fields arrived, not what was in them.
# No SAVE ids in here or in the cases: no Mac has run them, and
# check-scenarios.py would count an id as proof.
check_save() {
  if GOT="$({ site_curl "$SITE/submissions"; echo; [ -z "$SAVED_ID" ] || bwx get --raw -- "$SAVED_ID"; } | python3 -c "
import json, sys
subs = json.loads(sys.stdin.readline())
entry = sys.stdin.read()
saved = json.loads(entry)['data']['password'] if entry.strip() else ''
print('saved' if saved else 'not saved', [{k: 'filled' if v else 'empty' for k, v in s['values'].items()} for s in subs])
sys.exit(0 if saved and ($1) else 1)
")"; then result "PASS $c"; else result "FAIL $c ($OUTCOME; got: $GOT)"; fi
}

# not_in_vault <username>: the vault has logins, but none with this username.
not_in_vault() {
  bwx sync && bwx list --raw | python3 -c '
import json, sys
users = {e["user"] for e in json.load(sys.stdin)}
sys.exit(0 if sys.argv[1] in users and sys.argv[2] not in users else 1)
' "$ITEM_USER" "$1"
}

for c in $CASES; do
  echo "--- $c"
  case "$c" in
    simple)
      open_page /simple; fill "$ITEM" 0
      check "FILL-010 CTX-010 FILL-001" 'subs and subs[-1]["values"] == {"username": user, "password": pw}' ;;
    password)
      open_page /simple-pw; fill "$ITEM" 0
      check "FILL-011" 'subs and subs[-1]["values"] == {"username": "", "password": pw}' ;;
    react)
      open_page /react; fill "$ITEM" 0
      check "FILL-013" 'subs and subs[-1]["values"] == {"username": user, "password": pw, "via_events": "yes"}' ;;
    twostep)
      open_page /twostep; fill "$ITEM" 0
      sleep 1; fill "$ITEM" 0
      check "FILL-012" '[s["case"] for s in subs] == ["twostep", "twostep-password"] and subs[0]["values"] == {"username": user} and subs[1]["values"] == {"password": pw}' ;;
    iframe-same)
      open_page /iframe-same
      click_frame
      fill "$ITEM" 0
      check "CTX-021" 'subs and subs[-1]["values"] == {"username": user, "password": pw}' ;;
    iframe-cross)
      open_page /iframe-cross
      click_frame
      fill "$ITEM" 0
      # Over HTTPS the refusal must be about this frame. A page that didn't load
      # or a click beside the frame is refused too, for another reason.
      case "$HTTPS:$OUTCOME" in
        :* | *":Refused("*"$FRAME_HOST"*"$LOGIN_HOST"*) check "CTX-020" 'subs == []' ;;
        *) result "FAIL CTX-020 (not refused because of the frame: $OUTCOME)" ;;
      esac ;;
    lookalike)
      # The login isn't a match here, so picking it asks for a confirm, which
      # the test picker refuses. The site may be auto-submitted: a wrong fill
      # would arrive.
      open_page /simple "$LOOKALIKE"; fill "$ITEM" 0
      if [ "$OUTCOME" = "Cancelled" ]; then
        check "MATCH-010" 'subs == []'
      else
        result "FAIL MATCH-010 (expected Cancelled: $OUTCOME)"
      fi ;;
    focus-steal)
      open_page /focus-steal; fill "$ITEM" 0
      sleep 3
      check "FILL-020" 'len(subs) == 1 and subs[0]["values"]["search"] == "" and 0 < len(subs[0]["values"]["password"]) <= 8 and pw.startswith(subs[0]["values"]["password"])' ;;
    totp)
      open_page /simple
      # Runs in the background: the process waits 30 s to clear the code.
      WARDENFILL_TEST_PICK="$ITEM_TOTP" "$WF" fill --delay 0 >>"$TMP/fill.log" 2>&1 &
      FILLPID=$!
      sleep 5
      CODE="$(pbpaste)"
      open_page /otp
      echo "Pasting the copied code into the OTP page..."
      osascript -e 'tell application "System Events" to keystroke "v" using command down' -e 'delay 0.3' -e 'tell application "System Events" to key code 36' || true
      sleep 2
      check "TOTP-001" 'subs and subs[-1]["case"] == "otp" and subs[-1]["code_valid"]'
      wait "$FILLPID" || true
      if [ "$(pbpaste)" != "$CODE" ]; then result "PASS TOTP-002"; else result "FAIL TOTP-002 (code still on the clipboard after 30 s)"; fi ;;
    screen-lock)
      # The menu bar app locks the vault when the screen locks (VAULT-022).
      "$WF" run >"$TMP/app.log" 2>&1 &
      APPPID=$!
      sleep 4
      bwx unlock >/dev/null 2>&1 || true
      if bwx unlocked >/dev/null 2>&1; then
        osascript -l JavaScript -e 'ObjC.import("Foundation"); $.NSDistributedNotificationCenter.defaultCenter.postNotificationNameObjectUserInfoDeliverImmediately("com.apple.screenIsLocked", null, null, true)' >/dev/null
        sleep 4
        if bwx unlocked >/dev/null 2>&1; then
          result "FAIL VAULT-022 (still unlocked 4 s after the screen-lock notice)"
        else
          result "PASS VAULT-022"
        fi
      else
        result "FAIL VAULT-022 (couldn't unlock the test vault first)"
      fi
      kill "$APPPID" 2>/dev/null || true
      bwx unlock >/dev/null 2>&1 || true ;;
    panel)
      # The real picker panel, typed into and confirmed with real keys
      # (PICK-050): search narrows to one login, Return fills it.
      open_page /simple; fill_keys "$SEARCH"
      check "PICK-050" 'subs and subs[-1]["values"] == {"username": user, "password": pw}' ;;
    panel-escape)
      open_page /simple; fill_keys "esc"
      if grep -q "Cancelled" "$TMP/last-fill.log"; then
        check "PICK-050-esc" 'subs == []'
      else
        result "FAIL PICK-050-esc (Escape didn't close the panel: $(tail -n 1 "$TMP/last-fill.log"))"
      fi ;;
    speed)
      # FILL-002: from the hotkey to the open panel in well under half a
      # second, measured by the fill's own step timings.
      open_page /simple; fill_keys "$SEARCH" --timing
      MS="$(awk '/picker open/ {exit} $2 == "ms" {t += $1} END {print t + 0}' "$TMP/last-fill.log")"
      echo "Before the panel: ${MS} ms" | tee -a "$ART/results.txt"
      grep " ms " "$TMP/last-fill.log" >>"$ART/results.txt" || true
      if grep -q "picker open" "$TMP/last-fill.log" && [ "$MS" -lt 500 ]; then
        result "PASS FILL-002"
      else
        result "FAIL FILL-002 (${MS} ms before the panel, or no timings)"
      fi ;;
    pay)
      open_payment pay; fill "$CARD" 0; ended Finished
      check_card "$NUMBER, $NAME, $EXPIRY, $CODE, $ZIP" 'tabs == 4' ;;
    pay-split)
      open_payment pay-split; fill "$CARD" 0; ended Finished
      check_card "$NUMBER, $NAME, \"month\": \"03\", \"year\": \"2029\", $CODE, $ZIP" ;;
    pay-select)
      # The dropdowns stay as they are, whether Tab goes to them or not.
      open_payment pay-select; fill "$CARD" 0
      check_card "$NUMBER, $CODE" ;;
    pay-frames)
      # The name is on the page. The first frame stops the filling, and the
      # press there asks about its host.
      open_payment pay-frames; fill "$CARD" 0; ended FrameNotConfirmed
      click_frame
      fill_frame Fill
      check_card "$NAME, $NUMBER, $EXPIRY, $CODE, $ZIP" ;;
    pay-one-frame)
      open_payment pay-one-frame
      click_frame
      fill_frame Fill; ended Finished
      check_card "$NUMBER, $NAME, $EXPIRY, $CODE, $ZIP" 'tabs == 4' ;;
    pay-format)
      open_payment pay-format; fill "$CARD" 0
      check_card "\"number\": \"9999 1234 5678 9012\", $EXPIRY, $CODE" ;;
    pay-auto)
      # Only the name is never full, so there is one Tab. Another one would
      # skip a field.
      open_payment pay-auto; fill "$CARD" 0; ended Finished
      check_card "$NUMBER, $NAME, $EXPIRY, $CODE, $ZIP" 'tabs == 1' ;;
    pay-auto-frames)
      open_payment pay-auto-frames
      click_frame
      fill_frame Fill; ended Finished
      check_card "$NUMBER, $NAME, $EXPIRY, $CODE, $ZIP" 'tabs == 1' ;;
    pay-shipping)
      open_payment pay-shipping; fill "$CARD" 0; ended OtherField
      check_card "$NUMBER, $NAME, $EXPIRY, $CODE" ;;
    pay-otp | pay-email)
      # It stops there, so the security code after that field stays empty too.
      open_payment "$c"; fill "$CARD" 0; ended OtherField
      check_card "$NUMBER, $EXPIRY" ;;
    card-frame-cancel)
      open_payment pay-one-frame
      click_frame
      fill_frame Cancel
      if [ "$OUTCOME" = "Cancelled" ]; then
        check_card ""
      else
        result "FAIL $c (expected Cancelled: $OUTCOME)"
      fi ;;
    card-again)
      # In the menu bar app, with its hotkey: the first press stops at the
      # one-time code. The second one, in the security code after it, must
      # fill that without a picker.
      "$WF" run >>"$TMP/app.log" 2>&1 &
      APPPID=$!
      sleep 4
      open_payment pay-otp
      OUTCOME="see app.log"
      press_keys 'keystroke "l" using {command down, shift down}'
      sleep 3
      press_keys 'keystroke "everyday"' 'key code 36' # Return
      sleep 5
      press_keys 'key code 48' 'keystroke "l" using {command down, shift down}' # Tab
      sleep 4
      check_card "$NUMBER, $EXPIRY, $CODE"
      kill "$APPPID" 2>/dev/null || true ;;
    signup)
      # wardenfill fills the password and its repeat field, not the username.
      open_page "/signup?focus=password"; save wf-signup-user; save_ended Saved Both
      send_form
      check_save '[s["values"] for s in subs] == [{"username": "", "password": saved, "repeat": saved}]' ;;
    change-password)
      # A login of its own, so that the other cases keep theirs.
      open_page "/signup?focus=password"; save wf-change-user; save_ended Saved Both
      FIRST_ID="$SAVED_ID"
      # In the current password's field it must not generate one.
      open_page "/change-password?focus=current"; save wf-change-user
      [ "$OUTCOME" = "Cancelled" ] || result "FAIL $c (expected Cancelled in the current password's field: $OUTCOME)"
      open_page "/change-password?focus=new"; save wf-change-user; save_ended Updated Both
      [ "$SAVED_ID" = "$FIRST_ID" ] || result "FAIL $c (another entry was updated: $OUTCOME)"
      send_form
      check_save '[s["values"] for s in subs] == [{"current": "", "new": saved, "repeat": saved}]' ;;
    signup-cross)
      open_page /signup-cross
      click_frame
      save wf-cross-user
      # As in iframe-cross, the refusal must be about this frame.
      case "$OUTCOME" in
        "Refused("*"$FRAME_HOST"*"$LOGIN_HOST"*)
          if ! not_in_vault wf-cross-user; then
            result "FAIL $c (a login was saved, or the vault can't be read)"
          else
            check "$c" 'subs == []'
          fi ;;
        *) result "FAIL $c (not refused because of the frame: $OUTCOME)" ;;
      esac ;;
    signup-steal)
      # The login is saved before anything is typed, so it stays saved. The
      # page sends its form by itself.
      open_page /signup-steal; save wf-steal-user; save_ended Saved Stopped
      sleep 3
      check_save 'len(subs) == 1 and subs[0]["values"]["search"] == "" and subs[0]["values"]["repeat"] == "" and 0 < len(subs[0]["values"]["password"]) <= 8 and saved.startswith(subs[0]["values"]["password"])' ;;
    layouts)
      # FILL-030 and FILL-031: the same characters arrive with a German
      # layout and with a Japanese input method switched on.
      ORIGINAL_INPUT="$("$WF" input-source current)"
      for pair in "FILL-030 com.apple.keylayout.German" "FILL-031 com.apple.inputmethod.Kotoeri.RomajiTyping.Japanese"; do
        id="${pair%% *}"; source="${pair#* }"
        if "$WF" input-source select "$source" >>"$TMP/fill.log" 2>&1; then
          open_page /simple; fill "$ITEM_KBD" 0
          check "$id" 'subs and subs[-1]["values"] == {"username": user, "password": pw}' "$KBD_USER" "$KBD_PW"
        else
          result "FAIL $id (couldn't switch the keyboard to $source: $(tail -n 1 "$TMP/fill.log"))"
        fi
        restore_input
      done ;;
    *) echo "unknown case $c" ;;
  esac
done

echo
echo "Results (also in e2e-artifacts/results.txt):"
cat "$ART/results.txt"
exit "$FAILED"
