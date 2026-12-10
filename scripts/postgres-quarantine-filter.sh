#!/usr/bin/env bash
# Print the nextest filter expression that selects exactly the tests named in the quarantine file
# (.config/nextest-quarantine.txt by default), or print nothing when the file names none.
# One test per line: "<nextest binary id> <full test name>". Blank lines and # comments are ignored.
# Anything else is an error, so a typo cannot silently widen or empty the quarantine.
# With --entries as the first argument, print the validated "<binary id> <test name>" lines instead.
# Plain bash 3.2 (macOS /bin/bash) is enough: no associative arrays.
set -euo pipefail

mode=filter
if [[ "${1:-}" == "--entries" ]]; then
  mode=entries
  shift
fi
repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
file="${1:-$repo_root/.config/nextest-quarantine.txt}"
[[ -f "$file" ]] || {
  echo "quarantine file not found: $file" >&2
  exit 1
}

entry_pattern='^([A-Za-z0-9_-]+(::[A-Za-z0-9_-]+)*) ([A-Za-z0-9_]+(::[A-Za-z0-9_]+)*)$'
expression=""
entries=""
lineno=0
while IFS= read -r line || [[ -n "$line" ]]; do
  lineno=$((lineno + 1))
  line="${line%$'\r'}"
  if [[ -z "${line//[[:space:]]/}" || "$line" == \#* ]]; then
    continue
  fi
  if [[ ! "$line" =~ $entry_pattern ]]; then
    echo "$file:$lineno: expected '<binary id> <test name>', got: $line" >&2
    exit 1
  fi
  term="(binary_id(=${BASH_REMATCH[1]}) and test(=${BASH_REMATCH[3]}))"
  if [[ -z "$expression" ]]; then
    expression="$term"
  else
    expression="$expression or $term"
  fi
  entries="$entries$line"$'\n'
done <"$file"

duplicates="$(printf '%s' "$entries" | sort | uniq -d)"
if [[ -n "$duplicates" ]]; then
  echo "$file: duplicate entries:" >&2
  printf '%s\n' "$duplicates" >&2
  exit 1
fi

if [[ "$mode" == entries ]]; then
  printf '%s' "$entries"
elif [[ -n "$expression" ]]; then
  printf '%s\n' "$expression"
fi
