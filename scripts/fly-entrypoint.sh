#!/bin/sh
# Image entrypoint on Fly. Fly keeps the image ENTRYPOINT for a release command and only replaces CMD, so
# without this the release command would be handed to the relay as arguments. Fly sets RELEASE_COMMAND=1 on
# the temporary release machine: then run the command as given. Every other machine starts the relay.
set -eu

if [ "${RELEASE_COMMAND:-}" = "1" ]; then
    if [ "$#" -eq 0 ]; then
        echo "Fly release command did not provide a command" >&2
        exit 64
    fi
    exec "$@"
fi

exec /usr/local/bin/buzz-relay "$@"
