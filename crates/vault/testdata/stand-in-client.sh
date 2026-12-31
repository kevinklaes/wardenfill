#!/bin/sh
# A vault client for the tests of crates/vault. It knows no vault: the folder
# $STAND_IN says what each command prints, and records how it was called.
#
#   COMMAND.out, COMMAND.err   printed to stdout and stderr
#   COMMAND.status             exit status, 0 without the file
#   COMMAND.deaf               closes stdin without reading it
#
#   calls                      one line for each call, each argument in <>
#   env                        the environment of the last call
#   COMMAND.stdin              what `add` or `edit` read
#
# It is a file of the repository and not written by a test: Linux refuses to
# start a file that another thread's child still has open for writing.
{
	for arg in "$@"; do printf '<%s>' "$arg"; done
	echo
} >>"$STAND_IN/calls"
env >"$STAND_IN/env"

if [ -e "$STAND_IN/$1.deaf" ]; then
	exec 0<&-
else
	case "$1" in
	add | edit) cat >"$STAND_IN/$1.stdin" ;;
	esac
fi
if [ -e "$STAND_IN/$1.out" ]; then cat "$STAND_IN/$1.out"; fi
if [ -e "$STAND_IN/$1.err" ]; then cat "$STAND_IN/$1.err" >&2; fi
if [ -e "$STAND_IN/$1.status" ]; then exit "$(cat "$STAND_IN/$1.status")"; fi
exit 0
