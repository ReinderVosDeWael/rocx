#!/bin/sh
# Installed as start-editor, beside bin/, tools/ and javascript/.
set -eu
root=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd -P)
# Setting an origin tells the supervisor not to provision or start Java.
export ROCX_LANGUAGETOOL_URL="${ROCX_LANGUAGETOOL_URL:-http://127.0.0.1:8081}"
exec node "$root/tools/run-editor-stack.mjs" --editor-services "$@" \
    -- "$root/bin/rocx-web" --assets "$root/javascript/editor-demo/dist"
