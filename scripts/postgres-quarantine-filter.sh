#!/usr/bin/env bash
# Read the PostgreSQL lane's quarantine list (.config/nextest-quarantine.txt by default) and print either
#   - the nextest filter expression that selects exactly the listed tests (nothing when the list is empty), or
#   - with --entries, the validated "<nextest binary id> <test name>" lines.
# The file has two sections, each started by its own line:
#   [fails]  tests that must still fail: the lane fails if one passes
#   [flaky]  tests that pass or fail depending on order or state: kept out of the main run, never asserted
# --section fails|flaky restricts the output to one section; the default is both.
# One test per line, "<nextest binary id> <full test name>". Blank lines and # comments are ignored. Anything else
# (a line outside a section, an unknown section, a duplicate, a malformed line) is an error, so a typo cannot widen
# or empty the quarantine. Plain bash 3.2 (macOS /bin/bash) is enough: no associative arrays.
set -euo pipefail

mode=filter
only_section=""
file=""
while [[ $# -gt 0 ]]; do
  case "$1" in
    --entries) mode=entries ;;
    --section)
      only_section="${2:-}"
      shift
      if [[ "$only_section" != fails && "$only_section" != flaky ]]; then
        echo "--section takes fails or flaky" >&2
        exit 1
      fi
      ;;
    *) file="$1" ;;
  esac
  shift
done
repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
file="${file:-$repo_root/.config/nextest-quarantine.txt}"
[[ -f "$file" ]] || {
  echo "quarantine file not found: $file" >&2
  exit 1
}

entry_pattern='^([A-Za-z0-9_-]+(::[A-Za-z0-9_-]+)*) ([A-Za-z0-9_]+(::[A-Za-z0-9_]+)*)$'
expression=""
selected=""
all_entries=""
section=""
lineno=0
while IFS= read -r line || [[ -n "$line" ]]; do
  lineno=$((lineno + 1))
  line="${line%$'\r'}"
  if [[ -z "${line//[[:space:]]/}" || "$line" == \#* ]]; then
    continue
  fi
  if [[ "$line" == "[fails]" || "$line" == "[flaky]" ]]; then
    section="${line#\[}"
    section="${section%\]}"
    continue
  fi
  if [[ "$line" == \[* ]]; then
    echo "$file:$lineno: unknown section $line (use [fails] or [flaky])" >&2
    exit 1
  fi
  if [[ -z "$section" ]]; then
    echo "$file:$lineno: entry before any [fails] or [flaky] section: $line" >&2
    exit 1
  fi
  if [[ ! "$line" =~ $entry_pattern ]]; then
    echo "$file:$lineno: expected '<binary id> <test name>', got: $line" >&2
    exit 1
  fi
  all_entries="$all_entries$line"$'\n'
  if [[ -n "$only_section" && "$section" != "$only_section" ]]; then
    continue
  fi
  term="(binary_id(=${BASH_REMATCH[1]}) and test(=${BASH_REMATCH[3]}))"
  if [[ -z "$expression" ]]; then
    expression="$term"
  else
    expression="$expression or $term"
  fi
  selected="$selected$line"$'\n'
done <"$file"

duplicates="$(printf '%s' "$all_entries" | sort | uniq -d)"
if [[ -n "$duplicates" ]]; then
  echo "$file: duplicate entries:" >&2
  printf '%s\n' "$duplicates" >&2
  exit 1
fi

if [[ "$mode" == entries ]]; then
  printf '%s' "$selected"
elif [[ -n "$expression" ]]; then
  printf '%s\n' "$expression"
fi
