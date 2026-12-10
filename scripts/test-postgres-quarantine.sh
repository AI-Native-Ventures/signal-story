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

[fails]
buzz-relay api::a::postgres_tests::one
buzz-db::postgres_x some_test

[flaky]
buzz-relay api::b::postgres_tests::sometimes
EOF
fails_expr='(binary_id(=buzz-relay) and test(=api::a::postgres_tests::one)) or (binary_id(=buzz-db::postgres_x) and test(=some_test))'
flaky_expr='(binary_id(=buzz-relay) and test(=api::b::postgres_tests::sometimes))'
[[ "$("$filter" "$fixture/ok.txt")" == "$fails_expr or $flaky_expr" ]] || fail "filter text: $("$filter" "$fixture/ok.txt")"
[[ "$("$filter" --section fails "$fixture/ok.txt")" == "$fails_expr" ]] || fail "fails-only filter text"
[[ "$("$filter" --section flaky "$fixture/ok.txt")" == "$flaky_expr" ]] || fail "flaky-only filter text"
[[ "$("$filter" --entries "$fixture/ok.txt" | wc -l | tr -d ' ')" == 3 ]] || fail "--entries must list both sections"
[[ "$("$filter" --entries --section flaky "$fixture/ok.txt")" == "buzz-relay api::b::postgres_tests::sometimes" ]] ||
  fail "--entries --section flaky"

printf '# only comments\n\n[fails]\n[flaky]\n' >"$fixture/empty.txt"
[[ -z "$("$filter" "$fixture/empty.txt")" ]] || fail "an empty list must give an empty filter"

printf '[fails]\nbuzz-relay a::b\n[flaky]\nbuzz-relay a::b\n' >"$fixture/dup.txt"
if "$filter" "$fixture/dup.txt" 2>/dev/null; then fail "a duplicate (even across sections) must be refused"; fi
printf '[fails]\nbuzz-relay a::b or test(/./)\n' >"$fixture/inject.txt"
if "$filter" "$fixture/inject.txt" 2>/dev/null; then fail "a line that is not '<binary> <test>' must be refused"; fi
printf '[fails]\njustonefield\n' >"$fixture/short.txt"
if "$filter" "$fixture/short.txt" 2>/dev/null; then fail "a line without a test name must be refused"; fi
printf 'buzz-relay a::b\n[fails]\n' >"$fixture/nosection.txt"
if "$filter" "$fixture/nosection.txt" 2>/dev/null; then fail "an entry before any section must be refused"; fi
printf '[fails]\nbuzz-relay a::b\n[flakey]\nbuzz-relay a::c\n' >"$fixture/typo.txt"
if "$filter" "$fixture/typo.txt" 2>/dev/null; then fail "an unknown section must be refused"; fi
if "$filter" "$fixture/missing.txt" 2>/dev/null; then fail "a missing file must be refused"; fi

# The checked-in list must parse, with both sections present and no test in both.
checked_in="$("$filter")"
[[ -n "$checked_in" ]] || fail "the checked-in quarantine list is empty"
[[ -n "$("$filter" --section fails)" ]] || fail "the checked-in list has no [fails] entries"
[[ -n "$("$filter" --section flaky)" ]] || fail "the checked-in list has no [flaky] entries"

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

ONE='        FAIL [   2.0s] (1/3) buzz-relay api::a::postgres_tests::one\n'
TWO='        FAIL [   2.0s] (2/3) buzz-db::postgres_x some_test\n'
FLAKY_FAIL='        FAIL [   2.0s] (3/3) buzz-relay api::b::postgres_tests::sometimes\n'
FLAKY_PASS='        PASS [   2.0s] (3/3) buzz-relay api::b::postgres_tests::sometimes\n'

# Main run green, every [fails] test still fails, the [flaky] test fails: the lane passes.
run_lane FAKE_MAIN_EXIT=0 FAKE_QUARANTINE_EXIT=100 "FAKE_QUARANTINE_OUT=$ONE$TWO$FLAKY_FAIL" ||
  fail "green main run and all-failing quarantine must pass: $(cat "$fixture/lane.out")"

# The [flaky] test passing is fine: it is not asserted.
run_lane FAKE_MAIN_EXIT=0 FAKE_QUARANTINE_EXIT=100 "FAKE_QUARANTINE_OUT=$ONE$TWO$FLAKY_PASS" ||
  fail "a [flaky] test that passes must not fail the lane: $(cat "$fixture/lane.out")"

# A test outside the list fails in the main run: the lane fails.
if run_lane FAKE_MAIN_EXIT=100 FAKE_QUARANTINE_EXIT=100 "FAKE_QUARANTINE_OUT=$ONE$TWO$FLAKY_FAIL"; then
  fail "a failure outside the quarantine must fail the lane"
fi

# A [fails] test passes: the lane fails and names it.
PASS_ONE='        PASS [   1.0s] (1/3) buzz-relay api::a::postgres_tests::one\n'
if run_lane FAKE_MAIN_EXIT=0 FAKE_QUARANTINE_EXIT=100 "FAKE_QUARANTINE_OUT=$PASS_ONE$TWO$FLAKY_FAIL"; then
  fail "a [fails] test that passes must fail the lane"
fi
grep -Fq 'buzz-relay api::a::postgres_tests::one' "$fixture/lane.out" || fail "the passing test is not named"
grep -Fq 'Delete these lines' "$fixture/lane.out" || fail "the lane does not say what to do"
if grep -Fq 'sometimes' <(sed -n '/Delete these lines/,$p' "$fixture/lane.out"); then fail "the [flaky] test was named in a failure"; fi

# Everything in the quarantine passes (nextest exits 0): the lane fails on the [fails] tests.
PASS_TWO='        PASS [   1.0s] (2/3) buzz-db::postgres_x some_test\n'
if run_lane FAKE_MAIN_EXIT=0 FAKE_QUARANTINE_EXIT=0 "FAKE_QUARANTINE_OUT=$PASS_ONE$PASS_TWO$FLAKY_PASS"; then
  fail "an all-passing quarantine must fail the lane"
fi

# The quarantine run itself breaking (exit 101, a build error) proves nothing: the lane fails.
if run_lane FAKE_MAIN_EXIT=0 FAKE_QUARANTINE_EXIT=101 "FAKE_QUARANTINE_OUT="; then
  fail "a broken quarantine run must fail the lane"
fi

# A listed test that run 2 did not select (renamed or deleted, its line left behind) fails the lane and is named,
# whichever section it is in.
if run_lane FAKE_MAIN_EXIT=0 FAKE_QUARANTINE_EXIT=100 "FAKE_QUARANTINE_OUT=$TWO$FLAKY_FAIL"; then
  fail "a [fails] test that run 2 did not select must fail the lane"
fi
grep -Fq 'buzz-relay api::a::postgres_tests::one' "$fixture/lane.out" || fail "the missing [fails] entry is not named"
if grep -Fq 'some_test' <(sed -n '/did not select/,$p' "$fixture/lane.out"); then
  fail "an entry that did run was named as missing"
fi
if run_lane FAKE_MAIN_EXIT=0 FAKE_QUARANTINE_EXIT=100 "FAKE_QUARANTINE_OUT=$ONE$TWO"; then
  fail "a [flaky] test that run 2 did not select must fail the lane"
fi
grep -Fq 'buzz-relay api::b::postgres_tests::sometimes' "$fixture/lane.out" || fail "the missing [flaky] entry is not named"

# A package that was not in this run (no test of buzz-db selected) is not reported as missing.
cat >"$fixture/two.txt" <<'EOF'
[fails]
buzz-relay api::a::postgres_tests::one
buzz-db::postgres_x some_test
EOF
run_lane FAKE_MAIN_EXIT=0 FAKE_QUARANTINE_EXIT=100 "FAKE_QUARANTINE_OUT=$ONE" "BUZZ_POSTGRES_QUARANTINE_FILE=$fixture/two.txt" ||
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
