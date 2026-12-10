#!/usr/bin/env bash
# Tests for the PostgreSQL lane's quarantine (ruling R95): the filter builder, and the lane script's pass/fail
# decisions, using a fake `cargo` so no database or compile is needed. The real run is proved by running the lane.
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
filter="$repo_root/scripts/postgres-quarantine-filter.sh"
lane="$repo_root/scripts/postgres-test-run.sh"
fixture="$(mktemp -d "${TMPDIR:-/tmp}/buzz-quarantine.XXXXXX")"
trap 'rm -rf "$fixture"' EXIT
mkdir -p "$fixture/bin"

fail() {
  echo "FAIL: $*" >&2
  exit 1
}

# ---- the filter builder --------------------------------------------------------------------------------------------
cat >"$fixture/ok.txt" <<'EOF'
# a comment, then a blank line

buzz-relay api::a::postgres_tests::one
buzz-db::postgres_x some_test
EOF
expected='(binary_id(=buzz-relay) and test(=api::a::postgres_tests::one)) or (binary_id(=buzz-db::postgres_x) and test(=some_test))'
[[ "$("$filter" "$fixture/ok.txt")" == "$expected" ]] || fail "filter text: $("$filter" "$fixture/ok.txt")"

printf '# only comments\n\n' >"$fixture/empty.txt"
[[ -z "$("$filter" "$fixture/empty.txt")" ]] || fail "an empty list must give an empty filter"

printf 'buzz-relay a::b\nbuzz-relay a::b\n' >"$fixture/dup.txt"
if "$filter" "$fixture/dup.txt" 2>/dev/null; then fail "a duplicate line must be refused"; fi
printf 'buzz-relay a::b or test(/./)\n' >"$fixture/inject.txt"
if "$filter" "$fixture/inject.txt" 2>/dev/null; then fail "a line that is not '<binary> <test>' must be refused"; fi
printf 'justonefield\n' >"$fixture/short.txt"
if "$filter" "$fixture/short.txt" 2>/dev/null; then fail "a line without a test name must be refused"; fi
if "$filter" "$fixture/missing.txt" 2>/dev/null; then fail "a missing file must be refused"; fi

# The checked-in list must parse, hold only well-formed lines, and name each test once.
checked_in="$("$filter")"
[[ -n "$checked_in" ]] || fail "the checked-in quarantine list is empty"

# ---- the lane script, with a fake cargo ----------------------------------------------------------------------------
cat >"$fixture/bin/dropdb" <<'SH'
#!/usr/bin/env bash
exit 0
SH
# The fake `cargo nextest run`: the profile decides what it prints. FAKE_MAIN_EXIT is the main run's exit code,
# FAKE_QUARANTINE_OUT the lines the quarantine run prints, FAKE_QUARANTINE_EXIT its exit code.
cat >"$fixture/bin/cargo" <<'SH'
#!/usr/bin/env bash
profile=""
while [[ $# -gt 0 ]]; do
  if [[ "$1" == "--profile" ]]; then profile="$2"; fi
  shift
done
case "$profile" in
  postgres-ci) exit "${FAKE_MAIN_EXIT:-0}" ;;
  postgres-quarantine)
    printf '%b' "${FAKE_QUARANTINE_OUT:-}"
    exit "${FAKE_QUARANTINE_EXIT:-100}"
    ;;
  *) echo "unexpected profile: $profile" >&2; exit 99 ;;
esac
SH
chmod +x "$fixture/bin/dropdb" "$fixture/bin/cargo"

run_lane() {
  env \
    PATH="$fixture/bin:$PATH" \
    PG_BIN_DIR="$fixture/bin" \
    BUZZ_POSTGRES_ADMIN_URL=postgres://buzz@localhost/postgres \
    BUZZ_POSTGRES_QUARANTINE_FILE="$fixture/ok.txt" \
    "$@" \
    "$lane" -p buzz-relay --lib >"$fixture/lane.out" 2>&1
}

FAIL_LINES='        FAIL [   2.0s] (1/2) buzz-relay api::a::postgres_tests::one\n        FAIL [   2.0s] (2/2) buzz-db::postgres_x some_test\n'

# Main run green, every quarantined test still fails: the lane passes.
run_lane FAKE_MAIN_EXIT=0 FAKE_QUARANTINE_EXIT=100 "FAKE_QUARANTINE_OUT=$FAIL_LINES" ||
  fail "green main run and all-failing quarantine must pass: $(cat "$fixture/lane.out")"

# A test outside the list fails in the main run: the lane fails.
if run_lane FAKE_MAIN_EXIT=100 FAKE_QUARANTINE_EXIT=100 "FAKE_QUARANTINE_OUT=$FAIL_LINES"; then
  fail "a failure outside the quarantine must fail the lane"
fi

# A quarantined test passes: the lane fails and names it.
PASS_LINES='        PASS [   1.0s] (1/2) buzz-relay api::a::postgres_tests::one\n        FAIL [   2.0s] (2/2) buzz-db::postgres_x some_test\n'
if run_lane FAKE_MAIN_EXIT=0 FAKE_QUARANTINE_EXIT=100 "FAKE_QUARANTINE_OUT=$PASS_LINES"; then
  fail "a quarantined test that passes must fail the lane"
fi
grep -Fq 'buzz-relay api::a::postgres_tests::one' "$fixture/lane.out" || fail "the passing test is not named"
grep -Fq 'Delete these lines' "$fixture/lane.out" || fail "the lane does not say what to do"

# Everything in the quarantine passes (nextest exits 0): the lane fails.
ALL_PASS='        PASS [   1.0s] (1/2) buzz-relay api::a::postgres_tests::one\n        PASS [   1.0s] (2/2) buzz-db::postgres_x some_test\n'
if run_lane FAKE_MAIN_EXIT=0 FAKE_QUARANTINE_EXIT=0 "FAKE_QUARANTINE_OUT=$ALL_PASS"; then
  fail "an all-passing quarantine must fail the lane"
fi

# The quarantine run itself breaking (exit 101, a build error) proves nothing: the lane fails.
if run_lane FAKE_MAIN_EXIT=0 FAKE_QUARANTINE_EXIT=101 "FAKE_QUARANTINE_OUT="; then
  fail "a broken quarantine run must fail the lane"
fi

# A listed test that run 2 did not select (renamed or deleted, its line left behind) fails the lane and is named.
cat >"$fixture/two.txt" <<'EOF'
buzz-relay api::a::postgres_tests::one
buzz-relay api::a::postgres_tests::renamed_away
buzz-db::postgres_x some_test
EOF
ONE_RAN='        FAIL [   2.0s] (1/2) buzz-relay api::a::postgres_tests::one\n        FAIL [   2.0s] (2/2) buzz-db::postgres_x some_test\n'
if run_lane FAKE_MAIN_EXIT=0 FAKE_QUARANTINE_EXIT=100 "FAKE_QUARANTINE_OUT=$ONE_RAN" "BUZZ_POSTGRES_QUARANTINE_FILE=$fixture/two.txt"; then
  fail "a listed test that run 2 did not select must fail the lane"
fi
grep -Fq 'buzz-relay api::a::postgres_tests::renamed_away' "$fixture/lane.out" || fail "the missing entry is not named"
if grep -Fq 'some_test' <(sed -n '/did not select/,$p' "$fixture/lane.out"); then
  fail "an entry that did run was named as missing"
fi
# All three listed tests selected: fine.
THREE_RAN='        FAIL [   2.0s] (1/3) buzz-relay api::a::postgres_tests::one\n        FAIL [   2.0s] (2/3) buzz-relay api::a::postgres_tests::renamed_away\n        FAIL [   2.0s] (3/3) buzz-db::postgres_x some_test\n'
run_lane FAKE_MAIN_EXIT=0 FAKE_QUARANTINE_EXIT=100 "FAKE_QUARANTINE_OUT=$THREE_RAN" "BUZZ_POSTGRES_QUARANTINE_FILE=$fixture/two.txt" ||
  fail "a fully selected list must pass: $(cat "$fixture/lane.out")"
# A package that was not in this run (no test of buzz-db selected) is not reported as missing.
ONLY_RELAY='        FAIL [   2.0s] (1/2) buzz-relay api::a::postgres_tests::one\n        FAIL [   2.0s] (2/2) buzz-relay api::a::postgres_tests::renamed_away\n'
run_lane FAKE_MAIN_EXIT=0 FAKE_QUARANTINE_EXIT=100 "FAKE_QUARANTINE_OUT=$ONLY_RELAY" "BUZZ_POSTGRES_QUARANTINE_FILE=$fixture/two.txt" ||
  fail "a package outside this run must not count as missing: $(cat "$fixture/lane.out")"

# No quarantined test selected (the package was not in this run): fine.
run_lane FAKE_MAIN_EXIT=0 FAKE_QUARANTINE_EXIT=4 "FAKE_QUARANTINE_OUT=" ||
  fail "a quarantine that selects nothing must not fail the lane: $(cat "$fixture/lane.out")"

# An empty list runs only the main run (the fake would fail on the quarantine profile otherwise).
run_lane FAKE_MAIN_EXIT=0 FAKE_QUARANTINE_EXIT=101 "BUZZ_POSTGRES_QUARANTINE_FILE=$fixture/empty.txt" ||
  fail "an empty list must run only the main run: $(cat "$fixture/lane.out")"
if run_lane FAKE_MAIN_EXIT=100 "BUZZ_POSTGRES_QUARANTINE_FILE=$fixture/empty.txt"; then
  fail "an empty list must still fail on a failing main run"
fi

echo "quarantine tests passed"
