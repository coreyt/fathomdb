#!/usr/bin/env bash
# Structural guard for the split CI verifier budgets. The heavy language tier
# retains the approved 60-minute allowance; the fast diagnostic tier gets its
# own bounded 45-minute budget instead of hiding behind that slow tail.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="${REPO_ROOT:-$(cd "$SCRIPT_DIR/../.." && pwd)}"
CI="$REPO_ROOT/.github/workflows/ci.yml"

FAILED=0
pass() { printf 'PASS  %s\n' "$1"; }
fail() { printf 'FAIL  %s\n' "$1" >&2; FAILED=$((FAILED + 1)); }

if [ ! -f "$CI" ]; then
  fail "ci.yml not found at $CI"
  exit 1
fi

job_timeout() {
  awk -v job="$1" '
    $0 == "  " job ":" { in_job = 1; next }
    in_job && /^  [[:alnum:]_-]+:$/ { exit }
    in_job && /^[[:space:]]*timeout-minutes:[[:space:]]*[0-9]+[[:space:]]*$/ {
      val = $2
      print val
      exit
    }
  ' "$CI"
}

assert_timeout_le() {
  local job="$1" max_minutes="$2" actual
  actual="$(job_timeout "$job")"
  if [ -z "$actual" ]; then
    fail "$job is missing from ci.yml or lacks timeout-minutes"
  elif [ "$actual" -le "$max_minutes" ]; then
    pass "$job timeout-minutes=$actual (<= $max_minutes)"
  else
    fail "$job timeout-minutes=$actual exceeds budget $max_minutes"
  fi
}

assert_timeout_eq() {
  local job="$1" expected_minutes="$2" actual
  actual="$(job_timeout "$job")"
  if [ -z "$actual" ]; then
    fail "$job is missing from ci.yml or lacks timeout-minutes"
  elif [ "$actual" -eq "$expected_minutes" ]; then
    pass "$job timeout-minutes=$actual (== $expected_minutes)"
  else
    fail "$job timeout-minutes=$actual (expected $expected_minutes)"
  fi
}

assert_timeout_eq verify-fast 45
assert_timeout_le verify-rust-build 25
assert_timeout_le verify-rust-shard 20
assert_timeout_le verify-rust-doctests 25
assert_timeout_le build-linux-test-artifacts 25
assert_timeout_le verify-python 25
assert_timeout_le verify-ts 20
assert_timeout_le verify-heavy-slices 35
assert_timeout_eq verify 5
assert_timeout_le windows-wal-attribution 35

if [ "$FAILED" -gt 0 ]; then
  printf '\n%d test(s) failed\n' "$FAILED" >&2
  exit 1
fi
printf '\nVerify CI timeout-budget test passed\n'
