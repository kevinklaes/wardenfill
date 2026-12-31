#!/bin/sh
# Tier A: vault adapter and fill engine against a throwaway Vaultwarden
# container, through the real bwx (and rbw, if installed) client.
# Usage: scripts/tier-a.sh   (needs Docker and bwx-cli on PATH)
set -eu
cd "$(dirname "$0")/.."
PORT="${WARDENFILL_VW_PORT:-18081}"
NAME=wardenfill-tier-a
# renovate: datasource=docker depName=vaultwarden/server
VW_VERSION=1.38.0
docker rm -f "$NAME" >/dev/null 2>&1 || true
docker run -d --rm --name "$NAME" -p "127.0.0.1:$PORT:80" \
  -e SIGNUPS_ALLOWED=true -e I_REALLY_WANT_VOLATILE_STORAGE=true \
  -e LOGIN_RATELIMIT_MAX_BURST=1000 -e LOGIN_RATELIMIT_SECONDS=1 \
  -e UNAUTHENTICATED_RATELIMIT_MAX_BURST=1000 -e UNAUTHENTICATED_RATELIMIT_SECONDS=1 \
  -e DOMAIN="http://localhost:$PORT" "vaultwarden/server:$VW_VERSION" >/dev/null
trap 'docker rm -f "$NAME" >/dev/null 2>&1 || true' EXIT INT TERM
export WARDENFILL_VW_URL="http://localhost:$PORT" WARDENFILL_REQUIRE_TIER_A=1
cargo test -p wardenfill-e2e -p wardenfill "$@"
