#!/bin/sh
# with-timeout.sh SECONDS COMMAND...: runs COMMAND, stops it after SECONDS
# (macOS has no `timeout`). Exits 124 on timeout, else COMMAND's status.
secs="$1"; shift
"$@" &
pid=$!
( sleep "$secs"; kill -TERM "$pid" 2>/dev/null && echo "timed out after ${secs}s: $*" >&2 ) &
watcher=$!
wait "$pid"; status=$?
kill "$watcher" 2>/dev/null
wait "$watcher" 2>/dev/null
[ "$status" -eq 143 ] && exit 124
exit "$status"
