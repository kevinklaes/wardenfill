#!/bin/sh
# A vault client for save_leaks.rs that saves one password. The test puts
# everything it prints into the folder $STAND_IN:
#
#   version, config            what `--version` and `config show` print
#   where                      path of the client's local vault file
#   fails                      `before` or `after`: `add` and `edit` fail before
#                              or after the server saved. Empty: they work
#   server/                    what only the server knows: the vault before and
#                              after the write, and what came through stdin
#
# It records every call: `args` has each argument in <>, `env` the environment.
# When it fails it prints the password and the notes, as a careless client might.
#
# It is a file of the repository and not written by a test: Linux refuses to
# start a file that another thread's child still has open for writing.
server="$STAND_IN/server"
{
	for arg in "$@"; do printf '<%s>' "$arg"; done
	echo
} >>"$STAND_IN/args"
env >>"$STAND_IN/env"

now=before
if [ -e "$server/password" ]; then now=after; fi

case "$1" in
--version) cat "$STAND_IN/version" ;;
config) cat "$STAND_IN/config" ;;
unlocked) ;;
sync) cat "$server/$now.file" >"$(cat "$STAND_IN/where")" ;;
list) cat "$server/$now.list" ;;
get)
	if [ "$now" = after ]; then
		cat "$server/after.head" "$server/password" "$server/after.tail"
	else
		cat "$server/before.entry"
	fi
	;;
add | edit)
	IFS= read -r password
	cat >"$server/notes"
	fails=$(cat "$STAND_IN/fails")
	if [ "$fails" != before ]; then printf '%s' "$password" >"$server/password"; fi
	if [ -n "$fails" ]; then
		echo "wfclient: $password"
		echo "wfclient: $password" >&2
		cat "$server/notes" >&2
		exit 1
	fi
	;;
*) exit 2 ;;
esac
