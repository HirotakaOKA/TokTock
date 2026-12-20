#!/bin/sh
set -eu
root=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd -P) || exit 2
command -v node >/dev/null 2>&1 || { echo "Node.js is required" >&2; exit 127; }
exec node "$root/worktree-audit.mjs" "$@"
