#!/usr/bin/env bash
set -euo pipefail

repo_root=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
export HOME="$tmp/home"
export BUZZ_TEST_PLATFORM=Darwin
mkdir -p "$HOME/Library/Application Support/za.co.signalstory.admin.dev.example"
mkdir -p "$HOME/Library/Application Support/za.co.signalstory.admin.dev.other"
mkdir -p "$HOME/Library/Application Support/za.co.signalstory.admin"
mkdir -p "$HOME/.signal-story-dev"
touch "$HOME/.signal-story-dev/keep"
mkdir -p "$tmp/bin"
cat > "$tmp/bin/security" <<'MOCK'
#!/usr/bin/env bash
printf '%s\n' "$*" >> "$HOME/security-calls"
exit 1
MOCK
chmod +x "$tmp/bin/security"
export PATH="$tmp/bin:$PATH"

"$repo_root/scripts/reset-desktop-standalone-state.sh" \
    za.co.signalstory.admin.dev.example signal-story-admin-dev.example

[[ ! -e "$HOME/Library/Application Support/za.co.signalstory.admin.dev.example" ]]
[[ -d "$HOME/Library/Application Support/za.co.signalstory.admin.dev.other" ]]
[[ -d "$HOME/Library/Application Support/za.co.signalstory.admin" ]]
[[ -f "$HOME/.signal-story-dev/keep" ]]
grep -Fx -- "delete-generic-password -s signal-story-admin-dev.example" "$HOME/security-calls" >/dev/null

if "$repo_root/scripts/reset-desktop-standalone-state.sh" \
    za.co.signalstory.admin signal-story-admin >/dev/null 2>&1; then
    echo "expected production scope guard to reject reset" >&2
    exit 1
fi

echo "standalone desktop reset scope test passed"
