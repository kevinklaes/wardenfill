#!/bin/sh
# The real vault client for tier_a_save.rs, made to go wrong in one way.
#
#   REAL_CLIENT    path of the real client
#   WRAPPER_MODE   what goes wrong, see below. `works`: nothing
#   WRAPPER_DIR    a folder for `calls`, the name of every command that ran
#
# The password and the notes come through stdin. They go to the real client
# only: nothing here keeps or prints them, or any argument after the command.
#
# It is a file of the repository and not written by a test: Linux refuses to
# start a file that another thread's child still has open for writing.
: "${REAL_CLIENT:?}" "${WRAPPER_MODE:?}" "${WRAPPER_DIR:?}"
printf '%s\n' "$1" >>"$WRAPPER_DIR/calls"

# The client finds its agent by name.
PATH="$(dirname "$REAL_CLIENT"):$PATH"
export PATH

case "$WRAPPER_MODE:$1" in
# The command fails, and the server never heard of it.
fails-before:add | fails-before:edit)
	exit 1
	;;
# The command fails, although the server saved the change.
fails-after:add | fails-after:edit)
	"$REAL_CLIENT" "$@"
	exit 1
	;;
# The same, and from then on the server can't be reached.
gone-after:add)
	"$REAL_CLIENT" "$@"
	: >"$WRAPPER_DIR/gone"
	exit 1
	;;
gone-after:sync)
	if [ -e "$WRAPPER_DIR/gone" ]; then exit 1; fi
	;;
# The change is saved, and then the client locks itself.
locks-after:add)
	"$REAL_CLIENT" "$@" || exit 1
	exec "$REAL_CLIENT" lock
	;;
# Only the password arrives.
loses-notes:edit)
	head -n 1 | "$REAL_CLIENT" "$@"
	exit
	;;
# Nobody can tell where the client's local file is.
hides-file:config)
	echo '{}'
	exit
	;;
# The local file looks older than the sync that wrote it. Both folders belong
# to the test's own profile.
old-file:sync)
	"$REAL_CLIENT" "$@" || exit 1
	find "${XDG_CACHE_HOME:?}" "${HOME:?}/Library/Caches" -name '*.json' \
		-exec touch -t 202001010000 {} + 2>/dev/null
	exit 0
	;;
esac

exec "$REAL_CLIENT" "$@"
