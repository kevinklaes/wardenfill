#!/bin/sh
# Makes a code signing certificate for this Mac, once, in the login keychain.
#
#   scripts/signing-cert.sh
#
# macOS ties the Accessibility permission to an app's signature. An ad hoc
# signature is different for each build, so the permission is lost with each
# one. Builds signed with the same certificate stay the same app.
#
# The certificate is self-made: it is worth something only on this Mac, and no
# trust setting is changed. Its key can't be exported from the keychain. To
# undo this, delete "wardenfill local signing" in Keychain Access.

set -eu
NAME="wardenfill local signing"

if security find-identity -p codesigning | grep -qF "\"$NAME\""; then
  echo "\"$NAME\" is there already."
  exit 0
fi

KEYCHAIN="$(security login-keychain | sed 's/^[[:space:]]*"\(.*\)"$/\1/')"
umask 077
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT
trap 'exit 1' HUP INT TERM

cat >"$TMP/cert.conf" <<EOF
[req]
distinguished_name = name
x509_extensions = usage
prompt = no
[name]
CN = $NAME
[usage]
basicConstraints = critical, CA:false
keyUsage = critical, digitalSignature
extendedKeyUsage = critical, codeSigning
EOF

# macOS's own openssl: the key format of others can be too new for `security`.
/usr/bin/openssl req -x509 -newkey rsa:2048 -nodes -days 3650 \
  -config "$TMP/cert.conf" -keyout "$TMP/key.pem" -out "$TMP/cert.pem" 2>/dev/null
/usr/bin/openssl rsa -in "$TMP/key.pem" -out "$TMP/rsa.pem" 2>/dev/null
# -x: the key can't be exported. -T: codesign may ask to use it.
security import "$TMP/rsa.pem" -k "$KEYCHAIN" -t priv -f openssl -x -T /usr/bin/codesign >/dev/null
security import "$TMP/cert.pem" -k "$KEYCHAIN" -t cert >/dev/null

if ! security find-identity -p codesigning | grep -qF "\"$NAME\""; then
  echo "The certificate was made, but the keychain doesn't list it for signing." >&2
  exit 1
fi
echo "Made \"$NAME\". If macOS asks whether codesign may use its key, enter your Mac password and choose Always Allow."
