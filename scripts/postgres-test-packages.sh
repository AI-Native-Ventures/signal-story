#!/usr/bin/env bash
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
source_root="${1:-$repo_root/crates}"

# python3 on macOS; on the Windows runner (Git Bash) `python3` is a Store stub and the interpreter is `python`.
python=python3
if ! python3 -c 'import sys' >/dev/null 2>&1; then
  python=python
fi

exec "$python" "$repo_root/scripts/check-postgres-test-discovery.py" \
  --print-packages "$source_root"
