#!/usr/bin/env bash
# Run the discoverable PostgreSQL lane and remove its desired-state source
# database even when nextest fails or is interrupted.
set -euo pipefail

: "${BUZZ_POSTGRES_ADMIN_URL:?set BUZZ_POSTGRES_ADMIN_URL to an administrator database URL}"

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

resolve_pg_command() {
  local name="$1"
  local candidate
  if [[ -n "${PG_BIN_DIR:-}" ]]; then
    candidate="${PG_BIN_DIR}/${name}"
  else
    candidate="$(command -v "$name" || true)"
  fi
  if [[ -z "$candidate" || ! -x "$candidate" ]]; then
    echo "required PostgreSQL client is not executable: ${candidate:-$name}" >&2
    exit 1
  fi
  printf '%s\n' "$candidate"
}

sha256_hex() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum | awk '{print $1}'
  elif command -v shasum >/dev/null 2>&1; then
    shasum -a 256 | awk '{print $1}'
  elif command -v openssl >/dev/null 2>&1; then
    openssl dgst -sha256 | awk '{print $NF}'
  else
    echo "a SHA-256 utility (sha256sum, shasum, or openssl) is required" >&2
    return 1
  fi
}

dropdb="$(resolve_pg_command dropdb)"
run_identity="${BUZZ_TEST_RUN_ID:-${USER:-buzz}:$$:$(date -u +%s):${RANDOM:-0}}"
run_hash="$(printf '%s' "$run_identity" | sha256_hex)"
run_hash="${run_hash:0:20}"
template_database="buzz_nt_${run_hash}_desired"
export BUZZ_TEST_RUN_ID="$run_identity"
export BUZZ_POSTGRES_DESIRED_TEMPLATE="$template_database"

cleanup() {
  local attempt
  for attempt in 1 2 3 4 5; do
    if "$dropdb" --if-exists --force \
      --maintenance-db="$BUZZ_POSTGRES_ADMIN_URL" \
      "$template_database" >/dev/null 2>&1; then
      return 0
    fi
    if [[ "$attempt" -lt 5 ]]; then
      sleep 1
    fi
  done
  echo "warning: failed to remove PostgreSQL source database after 5 attempts: $template_database" >&2
  return 0
}
trap cleanup EXIT
trap 'exit 129' HUP
trap 'exit 130' INT
trap 'exit 143' TERM

nextest_args=("$@")
if [[ "$#" -eq 0 ]]; then
  package_args=()
  while IFS= read -r package; do
    package_args+=(-p "$package")
  done < <("$repo_root/scripts/postgres-test-packages.sh")
  if [[ "${#package_args[@]}" -eq 0 ]]; then
    echo "no PostgreSQL test packages were discovered" >&2
    exit 1
  fi
  nextest_args=("${package_args[@]}" --lib --tests)
fi

# Known failures (ruling R95): .config/nextest-quarantine.txt names tests that fail on develop. The main run leaves
# exactly those out, so any other failure fails the lane. A second run then runs only those and fails the lane if any
# of them passes, so the list can only shrink. Cost of the second run: no compile (same binaries), one more template
# database, and 85 tests that fail within a few seconds each, bounded to 60 s each by the postgres-quarantine profile.
# BUZZ_POSTGRES_QUARANTINE_FILE points the lane at another list: scripts/test-postgres-quarantine.sh uses it.
quarantine_filter="$("$repo_root/scripts/postgres-quarantine-filter.sh" ${BUZZ_POSTGRES_QUARANTINE_FILE:+"$BUZZ_POSTGRES_QUARANTINE_FILE"})"

main_filter=()
if [[ -n "$quarantine_filter" ]]; then
  main_filter=(-E "not ($quarantine_filter)")
fi

status=0
cargo nextest run \
  --profile postgres-ci \
  --run-ignored ignored-only \
  "${nextest_args[@]}" \
  ${main_filter[@]+"${main_filter[@]}"} || status=$?

if [[ -n "$quarantine_filter" ]]; then
  quarantine_log="$(mktemp)"
  quarantine_status=0
  echo "--- quarantined tests: each must still fail ---"
  set +e
  cargo nextest run \
    --profile postgres-quarantine \
    --run-ignored ignored-only \
    --no-fail-fast \
    --no-tests=pass \
    --status-level pass \
    --color never \
    "${nextest_args[@]}" \
    -E "$quarantine_filter" 2>&1 | tee "$quarantine_log"
  quarantine_status="${PIPESTATUS[0]}"
  set -e
  # 0: nothing failed (all passed), 100: some failed (expected), 4: none selected (the package was not in this run).
  # Anything else means the run itself broke (build, setup script), which proves nothing about the tests.
  case "$quarantine_status" in
    0 | 100 | 4) ;;
    *)
      echo "error: the quarantine run itself failed (exit $quarantine_status), so it proved nothing" >&2
      status=1
      ;;
  esac
  passed="$(grep -E '^[[:space:]]*PASS ' "$quarantine_log" | sed -E 's/^.*\) //' | sort -u || true)"
  if [[ -n "$passed" ]]; then
    echo "error: quarantined tests now pass. Delete these lines from .config/nextest-quarantine.txt:" >&2
    printf '  %s\n' "$passed" >&2
    status=1
  fi
  # Run 2 must also select every listed test of the binaries it ran: a test renamed or deleted without removing its
  # line would otherwise drop out of the check unnoticed. A binary that run 2 did not touch at all (its package was
  # not in this run) is skipped, as is the whole check when nothing was selected.
  ran="$(sed -n -E 's/^[[:space:]]+[A-Z][A-Z-]+ +\[[^]]*\] +\( *[0-9]+\/[0-9]+\) +//p' "$quarantine_log" | sort -u)"
  missing="$(
    awk 'NR == FNR { seen[$0] = 1; binary[$1] = 1; next } ($1 in binary) && !($0 in seen)' \
      <(printf '%s\n' "$ran") \
      <("$repo_root/scripts/postgres-quarantine-filter.sh" --entries ${BUZZ_POSTGRES_QUARANTINE_FILE:+"$BUZZ_POSTGRES_QUARANTINE_FILE"})
  )"
  if [[ -n "$missing" ]]; then
    echo "error: the quarantine run did not select these listed tests (renamed or deleted?). Fix or delete their lines in .config/nextest-quarantine.txt:" >&2
    printf '  %s\n' "$missing" >&2
    status=1
  fi
  rm -f "$quarantine_log"
fi

exit "$status"
