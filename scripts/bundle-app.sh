#!/bin/sh
# Builds target/release/wardenfill.app from the release binary.
#
#   scripts/bundle-app.sh                  # this Mac's own certificate if
#                                          # scripts/signing-cert.sh made one,
#                                          # else an ad hoc signature
#   CODESIGN_IDENTITY="Developer ID Application: Your Name (TEAMID)" \
#     scripts/bundle-app.sh                # signed for distribution
#
# WARDENFILL_BUNDLE_ID sets the bundle id (default org.wardenfill.app; use a
# reverse domain you control if you distribute it). Notarizing is a separate
# step, see docs/release.md.

set -eu
cd "$(dirname "$0")/.."
BUNDLE_ID="${WARDENFILL_BUNDLE_ID:-org.wardenfill.app}"
VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)"
APP=target/release/wardenfill.app
LOCAL_IDENTITY="wardenfill local signing" # made by scripts/signing-cert.sh

cargo build --release -q -p wardenfill
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp target/release/wardenfill "$APP/Contents/MacOS/wardenfill"
cp packaging/AppIcon.icns "$APP/Contents/Resources/AppIcon.icns"
sed -e "s/@BUNDLE_ID@/$BUNDLE_ID/" -e "s/@VERSION@/$VERSION/" \
  packaging/Info.plist.in >"$APP/Contents/Info.plist"
plutil -lint "$APP/Contents/Info.plist" >/dev/null

if [ -n "${CODESIGN_IDENTITY:-}" ]; then
  codesign --force --options runtime --timestamp \
    --entitlements packaging/wardenfill.entitlements \
    -s "$CODESIGN_IDENTITY" "$APP"
elif security find-identity -p codesigning | grep -qF "\"$LOCAL_IDENTITY\""; then
  codesign --force --options runtime \
    --entitlements packaging/wardenfill.entitlements -s "$LOCAL_IDENTITY" "$APP"
else
  codesign --force --options runtime \
    --entitlements packaging/wardenfill.entitlements -s - "$APP"
fi
codesign --verify --strict "$APP"
echo "Built $APP ($BUNDLE_ID $VERSION)"
codesign -dvv "$APP" 2>&1 | grep -E "^(Identifier|Authority|TeamIdentifier|Signature)" || true
