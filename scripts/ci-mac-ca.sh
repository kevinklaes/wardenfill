#!/bin/sh
# Trusts the HTTPS test site's throwaway CA on a CI Mac, and removes it again.
# Every keychain call of the browser checks is in this file.
#
# It works in a CI job only: each command first checks for one and stops if
# there is none, so it can't change the keychain of anyone's own Mac.
#
# Usage: scripts/ci-mac-ca.sh COMMAND
#   check         only that check
#   hosts         the hosts in e2e/fixture-site/site.json must resolve to
#                 this machine, and to nothing else
#   remove        removes every CA with the name in site.json, and its trust
#   trust FOLDER  removes old ones, trusts FOLDER/ca.crt for TLS and for this
#                 user, then checks FOLDER/site.crt against it for each host
#
# WARDENFILL_E2E_TRUST_SECONDS: how long one keychain call may take (30).
# macOS may answer one with a dialog, which nobody clicks in a CI job.

set -eu
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
SECONDS_ALLOWED="${WARDENFILL_E2E_TRUST_SECONDS:-30}"

say() { echo "ci-mac-ca.sh: $*" >&2; }
fail() { say "$*"; exit 1; }

check() {
  [ "${WARDENFILL_E2E_HTTPS:-}" = 1 ] ||
    fail "HTTPS mode is off: only the CI workflow turns it on. Nothing was changed."
  if [ "${CI:-}" != true ] || [ "${GITHUB_ACTIONS:-}" != true ] || [ -z "${GITHUB_RUN_ID:-}" ] ||
    [ ! -d "${RUNNER_TEMP:-}" ]; then
    fail "HTTPS mode works in a CI job only, and this isn't one. Nothing was changed."
  fi
}

# site <python expression over `site`>: a value from site.json.
site() {
  python3 -c "import json, sys; site = json.load(open(sys.argv[1])); print($1)" \
    "$ROOT/e2e/fixture-site/site.json"
}

# keychain <what it does> <command...>: runs a call that macOS may stop to ask
# about. Says what went wrong and returns 1 if it fails or takes too long.
keychain() {
  what="$1"; shift
  status=0
  "$ROOT/scripts/with-timeout.sh" "$SECONDS_ALLOWED" "$@" || status=$?
  case "$status" in
    0) return 0 ;;
    124) say "$what took more than $SECONDS_ALLOWED s. macOS probably asked for permission, which nobody can give in a CI job." ;;
    *) say "$what failed with status $status." ;;
  esac
  return 1
}

hosts() {
  for host in $HOSTS; do
    # An unknown host gives no output and status 0.
    addresses="$(dscacheutil -q host -a name "$host" |
      awk '$1 == "ip_address:" || $1 == "ipv6_address:" { for (i = 2; i <= NF; i++) print $i }')"
    [ -n "$addresses" ] ||
      fail "$host doesn't resolve. It has to point to 127.0.0.1 on this Mac (docs/self-hosted-runners.md)."
    for address in $addresses; do
      case "$address" in
        127.0.0.1 | ::1) ;;
        *) fail "$host points to $address. It has to point to 127.0.0.1 only (docs/self-hosted-runners.md)." ;;
      esac
    done
  done
}

# The SHA-256 of each certificate with the CA's name, one per line.
installed() {
  found="$(security find-certificate -a -c "$CA_NAME" -Z)" || fail "couldn't search the keychains."
  printf '%s\n' "$found" | sed -n 's/^SHA-256 hash: *//p'
}

remove() {
  removed_all=1
  hashes="$(installed)" || exit 1
  for hash in $hashes; do
    # -t also drops its trust settings.
    keychain "Removing the test CA" security delete-certificate -Z "$hash" -t || removed_all=0
  done
  hashes="$(installed)" || exit 1
  if [ -n "$hashes" ] || [ "$removed_all" -eq 0 ]; then
    fail "the test CA couldn't be removed completely. Look for \"$CA_NAME\" in this user's keychain."
  fi
}

trust() {
  folder="$1"
  for file in ca.crt site.crt; do
    [ -f "$folder/$file" ] || fail "$folder has no $file."
  done
  remove
  # Without -d: for this user, not for the whole Mac.
  keychain "Trusting the test CA" security add-trusted-cert -r trustRoot -p ssl "$folder/ca.crt" ||
    fail "the test CA isn't trusted, so the browser checks can't run over HTTPS."
  for host in $HOSTS; do
    keychain "Checking the certificate of $host" \
      security verify-cert -L -q -p ssl -n "$host" -c "$folder/site.crt" -c "$folder/ca.crt" ||
      fail "macOS doesn't accept the test site's certificate for $host."
  done
}

usage() { fail "usage: ci-mac-ca.sh check | hosts | remove | trust FOLDER"; }

check
HOSTS="$(site '" ".join(site[k] for k in ("login", "frame", "lookalike"))')"
CA_NAME="$(site 'site["ca_name"]')"
case "$#:${1:-}" in
  1:check) ;;
  1:hosts) hosts ;;
  1:remove) remove ;;
  2:trust) trust "$2" ;;
  *) usage ;;
esac
