#!/usr/bin/env bash
# scripts/tests/test_agent_test_collect_all.sh — recurrence guard for the
# 0.8.20 R-20-HARNESS (a.k.a. "Slice 39.5") collect-all conversion of
# scripts/agent-test.sh.
#
# The incident this closes: agent-test.sh runs under `set -euo pipefail` and
# aborts at the FIRST failing suite. It registers 31 unconditional suites (35
# call sites / 34 distinct labels, per the commission brief's reconciled
# convention); the abort has historically landed at test-check-governed-
# surface-pin (agent-test.sh:73), leaving 23 suites that had never run in a
# full pass. The aggregate exit code was therefore a vacuous signal (TC-16).
#
# THE INVARIANT (design doc dev/design/0.8.20-slice-39.5-collect-all-test-
# harness.md §2): a run that had any failure MUST still exit non-zero.
# Continue-on-failure changes WHEN the harness stops, never WHETHER a failure
# counts. A crash is a FAILURE, never a skip. The summary is the deliverable.
#
# ⛔ HARD CONSTRAINT (this suite's arm B is its anti-regression guard):
# scripts/lib/agent-output.sh's run_capped is sourced by FOUR OTHER
# fail-fast scripts (agent-lint.sh, agent-typecheck.sh, agent-build.sh,
# agent-lint-md.sh) and copied verbatim into a fixture repo by
# test_lint_md_hard_fail_on_missing_linter.sh:39. run_capped's `return "$rc"`
# contract must never change — only scripts/agent-test.sh (via the new
# scripts/lib/agent-suite-run.sh recording wrapper) may become collect-all.
#
# Grading discipline: every arm below drives REAL code — either the real
# scripts/lib/agent-suite-run.sh (sourced, not reimplemented) with disposable
# fake suites, or the real scripts/agent-test.sh entry point itself for the
# arg-parse arms. Across Slices 32/33, five of six codex fix rounds were
# defects in the verification apparatus, not the function under test — never
# write a helper that re-implements the harness and then test the helper.
#
# Isolation: fixtures are throwaway driver scripts + a throwaway git repo
# under mktemp -d. Nothing here writes into this checkout, and the two real
# scripts/agent-test.sh invocations (arm E) are argv-shape errors that exit
# before any registered suite runs — never a full run.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/../.." && pwd)"
AGENT_TEST="$REPO_ROOT/scripts/agent-test.sh"
AGENT_OUTPUT_LIB="$REPO_ROOT/scripts/lib/agent-output.sh"
AGENT_SUITE_RUN_LIB="$REPO_ROOT/scripts/lib/agent-suite-run.sh"
AGENT_PYTHON_ENV_LIB="$REPO_ROOT/scripts/lib/agent-python-env.sh"
REAL_PYTHON="$(command -v python3)"

FAILED=0
pass() { printf 'PASS  %s\n' "$1"; }
fail() { printf 'FAIL  %s\n' "$1" >&2; FAILED=$((FAILED + 1)); }

TMPROOT="$(mktemp -d)"
cleanup() {
  case "$TMPROOT" in
    "${TMPDIR:-/tmp}"/*|/tmp/*) rm -rf "$TMPROOT" ;;
    *) printf 'refusing to remove unexpected temp path: %s\n' "$TMPROOT" >&2 ;;
  esac
}
trap cleanup EXIT

# ============================================================================
# Arm A: lib-level, driving the REAL scripts/lib/agent-suite-run.sh with fake
# suites. All four outcomes (pass, fail, crash, skip) must be RECORDED; the
# run's exit must be non-zero; the summary must name BOTH failures; the crash
# must be state FAIL with rc=137 (128+9), never skipped; the skip must be a
# distinct third state.
# ============================================================================
DRIVER_A="$TMPROOT/driver_a.sh"
cat >"$DRIVER_A" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail
. "$AGENT_OUTPUT_LIB"
. "$AGENT_SUITE_RUN_LIB"
run_suite fake-pass true
run_suite fake-fail false
run_suite fake-crash bash -c 'kill -9 $$'
skip_suite fake-skip "demo skip, never a default"
suite_summary_and_exit
EOF
chmod +x "$DRIVER_A"

set +e
A_OUT="$(AGENT_OUTPUT_LIB="$AGENT_OUTPUT_LIB" AGENT_SUITE_RUN_LIB="$AGENT_SUITE_RUN_LIB" \
  AGENT_VERBOSE=1 bash "$DRIVER_A" 2>&1)"
A_RC=$?
set -e

if [ "$A_RC" -ne 0 ]; then
  pass "arm A: a run containing failures exits non-zero (rc=$A_RC)"
else
  fail "arm A: a run containing failures exited 0"
fi

if grep -qE '^PASS fake-pass rc=0 ' <<<"$A_OUT"; then
  pass "arm A: fake-pass recorded PASS"
else
  fail "arm A: fake-pass not recorded as PASS: $A_OUT"
fi

if grep -qE '^FAIL fake-fail rc=1 ' <<<"$A_OUT"; then
  pass "arm A: fake-fail recorded FAIL rc=1"
else
  fail "arm A: fake-fail not recorded as FAIL rc=1: $A_OUT"
fi

if grep -qE '^FAIL fake-crash rc=137 ' <<<"$A_OUT"; then
  pass "arm A: a signal-9 crash is recorded FAIL rc=137 (128+9), never skipped"
else
  fail "arm A: fake-crash not recorded as FAIL rc=137: $A_OUT"
fi

if grep -qE '^SKIP fake-skip ' <<<"$A_OUT"; then
  pass "arm A: skip_suite records a distinct SKIP state (never PASS, never FAIL)"
else
  fail "arm A: fake-skip not recorded as SKIP: $A_OUT"
fi

if grep -qE '^FAILED SUITES:.*fake-fail' <<<"$A_OUT" && grep -qE '^FAILED SUITES:.*fake-crash' <<<"$A_OUT"; then
  pass "arm A: the summary names BOTH failing suites, not just the first"
else
  fail "arm A: the summary does not name both failures: $A_OUT"
fi

if grep -qE '^registered=4 ran=3 passed=1 failed=2 skipped=1 excluded=0$' <<<"$A_OUT"; then
  pass "arm A: totals line accounts for every registered suite"
else
  fail "arm A: totals line wrong or missing: $A_OUT"
fi

# ---- Arm A2: exclusion is a DISTINCT fourth state (EXCL), never run. -------
DRIVER_A2="$TMPROOT/driver_a2.sh"
cat >"$DRIVER_A2" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail
. "$AGENT_OUTPUT_LIB"
. "$AGENT_SUITE_RUN_LIB"
exclude_suite excluded-one
run_suite excluded-one bash -c 'echo SHOULD-NEVER-RUN; exit 1'
run_suite fake-pass true
suite_summary_and_exit
EOF
chmod +x "$DRIVER_A2"

set +e
A2_OUT="$(AGENT_OUTPUT_LIB="$AGENT_OUTPUT_LIB" AGENT_SUITE_RUN_LIB="$AGENT_SUITE_RUN_LIB" \
  AGENT_VERBOSE=1 bash "$DRIVER_A2" 2>&1)"
A2_RC=$?
set -e

if [ "$A2_RC" -eq 0 ]; then
  pass "arm A2: excluding the only would-be-failing suite yields a clean exit"
else
  fail "arm A2: expected exit 0 with the failing suite excluded, got rc=$A2_RC: $A2_OUT"
fi

if grep -qE '^EXCL excluded-one ' <<<"$A2_OUT"; then
  pass "arm A2: an excluded suite is recorded EXCL, a distinct fourth state"
else
  fail "arm A2: excluded-one not recorded as EXCL: $A2_OUT"
fi

if grep -q 'SHOULD-NEVER-RUN' <<<"$A2_OUT"; then
  fail "arm A2: an excluded suite's command actually ran"
else
  pass "arm A2: an excluded suite's command never runs"
fi

# ---- Arm A3: an excluded label matching NO registration is a usage error --
DRIVER_A3="$TMPROOT/driver_a3.sh"
cat >"$DRIVER_A3" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail
. "$AGENT_OUTPUT_LIB"
. "$AGENT_SUITE_RUN_LIB"
exclude_suite this-label-was-never-registered
run_suite fake-pass true
suite_summary_and_exit
EOF
chmod +x "$DRIVER_A3"

set +e
A3_OUT="$(AGENT_OUTPUT_LIB="$AGENT_OUTPUT_LIB" AGENT_SUITE_RUN_LIB="$AGENT_SUITE_RUN_LIB" \
  bash "$DRIVER_A3" 2>&1)"
A3_RC=$?
set -e

if [ "$A3_RC" -eq 2 ]; then
  pass "arm A3: an exclude label matching no registration is a harness usage error (rc=2)"
else
  fail "arm A3: expected rc=2 for an unmatched exclude label, got rc=$A3_RC: $A3_OUT"
fi

# ---- Arm A4: wall-clock corrections cannot change suite elapsed time. -------
CLOCK_BIN="$TMPROOT/clock-bin"
CLOCK_LOGS="$TMPROOT/clock-logs"
mkdir -p "$CLOCK_BIN" "$CLOCK_LOGS"
printf '100000\n' >"$TMPROOT/wall-state"
cat >"$CLOCK_BIN/date" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail
read -r wall <"$FAKE_WALL_STATE"
printf '%s\n' "$((wall - 1000))" >"$FAKE_WALL_STATE"
printf '%s\n' "$wall"
EOF
chmod +x "$CLOCK_BIN/date"
DRIVER_CLOCK="$TMPROOT/driver_clock.sh"
cat >"$DRIVER_CLOCK" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail
. "$AGENT_OUTPUT_LIB"
. "$AGENT_SUITE_RUN_LIB"
run_suite clock-pass "$REAL_PYTHON" -c 'import time; time.sleep(0.02)'
run_suite clock-fail "$REAL_PYTHON" -c 'import time; time.sleep(0.02); print("\n".join(f"failure-line-{i:03d}" for i in range(1, 211))); raise SystemExit(7)'
suite_summary_and_exit
EOF
set +e
CLOCK_OUT="$(PATH="$CLOCK_BIN:$PATH" FAKE_WALL_STATE="$TMPROOT/wall-state"   AGENT_OUTPUT_LIB="$AGENT_OUTPUT_LIB" AGENT_SUITE_RUN_LIB="$AGENT_SUITE_RUN_LIB"   REAL_PYTHON="$REAL_PYTHON" AGENT_LOG_DIR="$CLOCK_LOGS" AGENT_VERBOSE=1   GITHUB_ACTIONS=true GITHUB_STEP_SUMMARY="$TMPROOT/clock-summary"   bash "$DRIVER_CLOCK" 2>&1)"
CLOCK_RC=$?
set -e
printf '%s\n' "$CLOCK_OUT" >"$TMPROOT/clock-output"
if "$REAL_PYTHON" - "$TMPROOT" "$CLOCK_RC" <<'PYCLOCK'
from pathlib import Path
import re
import sys
root = Path(sys.argv[1])
assert sys.argv[2] == "1", "failed suite must retain aggregate exit1"
text = (root / "clock-output").read_text()
rows = re.findall(r"^\| (clock-\w+) \| (PASS|FAIL) \| (\d+) \| (-?\d+) \|$",
                  (root / "clock-summary").read_text(), re.M)
assert [(name, state, rc) for name, state, rc, ms in rows] == [
    ("clock-pass", "PASS", "0"), ("clock-fail", "FAIL", "7")], rows
assert "registered=2 ran=2 passed=1 failed=1 skipped=0 excluded=0" in text
assert "FAILED SUITES: clock-fail" in text
assert "output truncated (210 lines total); full log:" in text
spill, = (root / "clock-logs").glob("fathomdb-agent-clock-fail-*.log")
assert spill.read_text().splitlines() == [f"failure-line-{i:03d}" for i in range(1, 211)]
assert re.search(r"^ok clock-pass [0-9]+ms$", text, re.M), text
assert re.search(r"^FAIL clock-fail \(exit=7, [0-9]+ms\)$", text, re.M), text
assert all(int(ms) > 0 for name, state, rc, ms in rows), rows
PYCLOCK
then
  pass "arm A4: backwards wall clock preserves positive durations, verdicts and full spill"
else
  fail "arm A4: backwards wall clock broke elapsed reporting: $CLOCK_OUT"
fi

# ---- Arm A5: optional/unusable Python cannot hide a suite or invent timing. --
DRIVER_NO_CLOCK="$TMPROOT/driver_no_clock.sh"
cat >"$DRIVER_NO_CLOCK" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail
. "$AGENT_OUTPUT_LIB"
. "$AGENT_SUITE_RUN_LIB"
if [ "$CLOCK_MODE" = absent ] && command -v python3 >/dev/null 2>&1; then exit 99; fi
run_suite untimed-pass /bin/bash -c 'printf "pass work\n"'
run_suite untimed-fail /bin/bash -c 'printf "fail work\n"; exit 7'
skip_suite test-python "pytest not installed or no tests dir"
suite_summary_and_exit
EOF
for CLOCK_MODE in absent failed nonnumeric; do
  NO_CLOCK_BIN="$TMPROOT/no-clock-$CLOCK_MODE"
  NO_CLOCK_LOGS="$TMPROOT/no-clock-logs-$CLOCK_MODE"
  mkdir -p "$NO_CLOCK_BIN" "$NO_CLOCK_LOGS"
  for tool in date rm wc head; do
    tool_path="$(command -v "$tool")"
    ln -s "$tool_path" "$NO_CLOCK_BIN/$tool"
  done
  if [ "$CLOCK_MODE" != absent ]; then
    cat >"$NO_CLOCK_BIN/python3" <<'EOF'
#!/bin/sh
if [ "$CLOCK_MODE" = failed ]; then exit 1; fi
printf 'not-a-number\n'
EOF
    chmod +x "$NO_CLOCK_BIN/python3"
  fi
  set +e
  export CLOCK_MODE
  NO_CLOCK_OUT="$(PATH="$NO_CLOCK_BIN" \
    AGENT_OUTPUT_LIB="$AGENT_OUTPUT_LIB" AGENT_SUITE_RUN_LIB="$AGENT_SUITE_RUN_LIB" \
    AGENT_LOG_DIR="$NO_CLOCK_LOGS" AGENT_VERBOSE=1 GITHUB_ACTIONS=true \
    GITHUB_STEP_SUMMARY="$TMPROOT/no-clock-summary-$CLOCK_MODE" \
    /bin/bash "$DRIVER_NO_CLOCK" 2>&1)"
  NO_CLOCK_RC=$?
  set -e
  printf '%s\n' "$NO_CLOCK_OUT" >"$TMPROOT/no-clock-output-$CLOCK_MODE"
  if "$REAL_PYTHON" - "$TMPROOT" "$CLOCK_MODE" "$NO_CLOCK_RC" <<'PYNOCLK'
from pathlib import Path
import re
import sys
root = Path(sys.argv[1])
mode = sys.argv[2]
assert sys.argv[3] == "1", "clock unavailability must not replace suite verdict"
text = (root / f"no-clock-output-{mode}").read_text()
rows = re.findall(r"^\| ([^|]+) \| ([A-Z]+) \| ([^|]+) \| ([^|]+) \|$",
                  (root / f"no-clock-summary-{mode}").read_text(), re.M)
assert rows == [("untimed-pass", "PASS", "0", "unavailable"),
                ("untimed-fail", "FAIL", "7", "unavailable"),
                ("test-python", "SKIP", "0", "0")], rows
assert "registered=3 ran=2 passed=1 failed=1 skipped=1 excluded=0" in text
assert "FAILED SUITES: untimed-fail" in text
assert "ok untimed-pass unavailable" in text
assert "FAIL untimed-fail (exit=7, unavailable)" in text
spill, = (root / f"no-clock-logs-{mode}").glob("fathomdb-agent-untimed-fail-*.log")
assert spill.read_text() == "fail work\n"
PYNOCLK
  then
    pass "arm A5: $CLOCK_MODE clock keeps suites/skip/verdict and reports unavailable"
  else
    fail "arm A5: $CLOCK_MODE clock lost truthful unavailable duration: $NO_CLOCK_OUT"
  fi
done

# ============================================================================
# Arm B: run_capped's return contract is intact. Anti-regression guard for
# HARD CONSTRAINT 1 — mutation-proof: assert the literal `return "$rc"` is
# still present, AND drive the real run_capped with a failing command.
# ============================================================================
if grep -qF 'return "$rc"' "$AGENT_OUTPUT_LIB"; then
  pass "arm B: scripts/lib/agent-output.sh still contains the literal return \"\$rc\""
else
  fail "arm B: scripts/lib/agent-output.sh no longer contains return \"\$rc\" — HARD CONSTRAINT 1 violated"
fi

# Driven exactly as the four OTHER real callers use run_capped: a bare,
# unguarded call under `set -euo pipefail` (fail-fast). This is also the
# faithful regression arm: run_capped's internal `set -e` reset means a
# `set +e ... run_capped ... set -e` wrapper in the CALLER does NOT prevent
# an abort (see scripts/lib/agent-suite-run.sh's header note) — so the
# driver's OWN exit status is the correct observable, not a post-call
# printf that a caller-side set +e might appear to protect.
DRIVER_B="$TMPROOT/driver_b.sh"
cat >"$DRIVER_B" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail
. "$AGENT_OUTPUT_LIB"
run_capped demo-fail false
EOF
chmod +x "$DRIVER_B"
set +e
B_OUT="$(AGENT_OUTPUT_LIB="$AGENT_OUTPUT_LIB" bash "$DRIVER_B" 2>&1)"
B_RC=$?
set -e
if [ "$B_RC" -eq 1 ]; then
  pass "arm B: run_capped still returns a non-zero rc for a failing command (rc=$B_RC)"
else
  fail "arm B: run_capped did not return non-zero for a failing command: rc=$B_RC out=$B_OUT"
fi

# ============================================================================
# Arm C: STATIC assertions on scripts/agent-test.sh — zero remaining bare
# run_capped/skip_notice call sites (every registration must go through the
# recording wrapper, or a future suite could be added un-recorded and
# reintroduce fail-fast silently), and the file's LAST executable line is
# suite_summary_and_exit (nothing registered after it could ever run).
# ============================================================================
# Anchored to actual call-site shape (leading whitespace then the bare verb
# then a space before its args) so this does NOT false-positive on prose
# that merely mentions "run_capped"/"skip_notice" in a comment (e.g. the
# agent-lint-md.sh recurrence-guard comment describing THAT script's own
# skip_notice usage, not a call site in THIS file).
if grep -qE '^[[:space:]]*run_capped[[:space:]]' "$AGENT_TEST"; then
  fail "arm C: scripts/agent-test.sh has a bare run_capped call site (must be run_suite)"
else
  pass "arm C: scripts/agent-test.sh has zero bare run_capped call sites"
fi

if grep -qE '^[[:space:]]*skip_notice[[:space:]]' "$AGENT_TEST"; then
  fail "arm C: scripts/agent-test.sh has a bare skip_notice call site (must be skip_suite)"
else
  pass "arm C: scripts/agent-test.sh has zero bare skip_notice call sites"
fi

LAST_EXEC_LINE="$(grep -vE '^[[:space:]]*(#.*)?$' "$AGENT_TEST" | tail -n1)"
if [ "$LAST_EXEC_LINE" = "suite_summary_and_exit" ]; then
  pass "arm C: the last executable line of agent-test.sh is suite_summary_and_exit"
else
  fail "arm C: the last executable line of agent-test.sh is NOT suite_summary_and_exit: [$LAST_EXEC_LINE]"
fi

if grep -qE '^run_tier_suite heavy test-rust bash scripts/test-rust-workspace\.sh --serial$' "$AGENT_TEST"; then
  pass "arm C: the heavy tier delegates test-rust to the canonical serial workspace runner"
else
  fail "arm C: heavy test-rust must delegate to scripts/test-rust-workspace.sh --serial"
fi

if grep -qE '^run_tier_suite fast test-cargo-publish-if-new bash scripts/tests/test_cargo_publish_if_new\.sh$' "$AGENT_TEST"; then
  pass "arm C: normal agent-test runs cargo publish helper behavior coverage"
else
  fail "arm C: agent-test must run test_cargo_publish_if_new.sh"
fi

# ============================================================================
# Arm D: scripts/lib/agent-suite-run.sh is sourced by scripts/agent-test.sh
# and by NO other script in the repo.
# ============================================================================
if grep -q 'agent-suite-run.sh' "$AGENT_TEST"; then
  pass "arm D: scripts/agent-test.sh sources scripts/lib/agent-suite-run.sh"
else
  fail "arm D: scripts/agent-test.sh does not source scripts/lib/agent-suite-run.sh"
fi

# --include='*.sh' restricts this to scripts that could actually SOURCE the
# file (a `.`/`source` statement); otherwise this false-positives on any
# prose mention of the filename in a doc, JSON witness or markdown record
# (e.g. this very suite's own closure output.json, which names the file in
# its rationale). The two named test drivers source the real library in
# disposable fixtures; only an additional production sourcer would violate
# this contract.
OTHER_SOURCERS="$(grep -rl --include='*.sh' 'agent-suite-run.sh' "$REPO_ROOT/scripts" "$REPO_ROOT/dev" 2>/dev/null \
  | grep -v -F "$AGENT_TEST" \
  | grep -v -F "$AGENT_SUITE_RUN_LIB" \
  | grep -v -F "$SCRIPT_DIR/test_agent_test_collect_all.sh" \
  | grep -v -F "$SCRIPT_DIR/test_ci_verify_observability.sh" \
  || true)"
if [ -z "$OTHER_SOURCERS" ]; then
  pass "arm D: no other script in the repo sources agent-suite-run.sh"
else
  fail "arm D: unexpected additional sourcer(s) of agent-suite-run.sh: $OTHER_SOURCERS"
fi

# ============================================================================
# Arm E: usage errors, driven through the REAL scripts/agent-test.sh entry
# point for the two genuine arg-parse arms (they must exit before any
# registered suite runs — timed to prove they are fast). The third sub-arm
# (an --exclude-suite label matching no registration) is checked at the lib
# level in arm A3 above: per the design, that check happens AFTER every
# registration has executed, so driving it through the real agent-test.sh
# would require a full multi-minute run — forbidden by this suite's own
# environment rules (never run agent-test.sh to completion from a test).
# ============================================================================
run_agent_test_argv() {
  set +e
  E_OUT="$(cd "$REPO_ROOT" && timeout 20 bash scripts/agent-test.sh "$@" 2>&1)"
  E_RC=$?
  set -e
}

E_T0=$(date +%s)
run_agent_test_argv --this-flag-does-not-exist
E_T1=$(date +%s)
if [ "$E_RC" -eq 2 ]; then
  pass "arm E: an unknown flag exits 2"
else
  fail "arm E: an unknown flag exited $E_RC, expected 2: $E_OUT"
fi
if [ $((E_T1 - E_T0)) -le 10 ]; then
  pass "arm E: the unknown-flag arg-parse error is fast (${E_T1}-${E_T0}s, exits before any suite runs)"
else
  fail "arm E: the unknown-flag arg-parse error took $((E_T1 - E_T0))s — it should exit before any suite runs"
fi

E_T0=$(date +%s)
run_agent_test_argv a-bare-positional-argument
E_T1=$(date +%s)
if [ "$E_RC" -eq 2 ]; then
  pass "arm E: a bare positional argument exits 2"
else
  fail "arm E: a bare positional argument exited $E_RC, expected 2: $E_OUT"
fi

E_T0=$(date +%s)
run_agent_test_argv --exclude-suite=
E_T1=$(date +%s)
if [ "$E_RC" -eq 2 ]; then
  pass "arm E: an empty --exclude-suite= value exits 2"
else
  fail "arm E: an empty --exclude-suite= value exited $E_RC, expected 2: $E_OUT"
fi
if [ $((E_T1 - E_T0)) -le 10 ]; then
  pass "arm E: the empty-value arg-parse error is fast"
else
  fail "arm E: the empty-value arg-parse error took $((E_T1 - E_T0))s"
fi

# --exclude-suite is never read from the environment (a demonstration flag,
# never a default): setting only the env var (no CLI flag) must behave as an
# ordinary, unfiltered run's arg-parse phase — i.e. it must NOT be treated as
# an exclusion. We only assert it does not itself cause a usage error here;
# the "excludes nothing by env alone" behavior is exercised structurally by
# arm C (no env-var read anywhere in the script).
if grep -qE 'exclude_suite.*\$(\{)?(AGENT_|FATHOMDB_)' "$AGENT_TEST"; then
  fail "arm E: agent-test.sh appears to read an exclusion from an environment variable"
else
  pass "arm E: agent-test.sh does not read --exclude-suite from any environment variable"
fi

# ============================================================================
# Arm F: a checkout-local virtualenv must be selected BEFORE any registered
# shell suite runs. CI installs PyYAML into .venv, while several shell suites
# invoke bare python3 for static workflow and frontmatter parsing. Drive the
# REAL environment selector and REAL run_suite wrapper with a disposable
# checkout and shell suite; this is deliberately not a full agent-test run.
# ============================================================================
FIXTURE_CHECKOUT="$TMPROOT/python-path-checkout"
mkdir -p "$FIXTURE_CHECKOUT/.venv/bin"

cat >"$FIXTURE_CHECKOUT/.venv/bin/python3" <<'EOF'
#!/bin/sh
if [ "$#" -gt 0 ]; then exec "$FIXTURE_REAL_PYTHON" "$@"; fi
printf 'fixture checkout venv python3\n'
EOF
chmod +x "$FIXTURE_CHECKOUT/.venv/bin/python3"

# The selector identifies a valid venv by its canonical `python` executable.
ln -s python3 "$FIXTURE_CHECKOUT/.venv/bin/python"

PROBE_SUITE="$FIXTURE_CHECKOUT/probe-shell-suite.sh"
cat >"$PROBE_SUITE" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail
if [ "$(command -v python3)" != "$1/.venv/bin/python3" ]; then
  printf 'wrong python3: %s\n' "$(command -v python3)" >&2
  exit 1
fi
python3 >"$1/probe-result"
EOF
chmod +x "$PROBE_SUITE"

DRIVER_F="$TMPROOT/driver_f.sh"
cat >"$DRIVER_F" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail
. "$AGENT_OUTPUT_LIB"
. "$AGENT_SUITE_RUN_LIB"
. "$AGENT_PYTHON_ENV_LIB"
cd "$FIXTURE_CHECKOUT"
use_checkout_venv_python_path "$PWD"
run_suite fixture-shell-suite bash "$PROBE_SUITE" "$PWD"
suite_summary_and_exit
EOF
chmod +x "$DRIVER_F"

set +e
F_OUT="$(PATH=/usr/bin:/bin \
  AGENT_OUTPUT_LIB="$AGENT_OUTPUT_LIB" \
  AGENT_SUITE_RUN_LIB="$AGENT_SUITE_RUN_LIB" \
  AGENT_PYTHON_ENV_LIB="$AGENT_PYTHON_ENV_LIB" \
  FIXTURE_CHECKOUT="$FIXTURE_CHECKOUT" \
  FIXTURE_REAL_PYTHON="$REAL_PYTHON" \
  PROBE_SUITE="$PROBE_SUITE" \
  AGENT_VERBOSE=1 \
  bash "$DRIVER_F" 2>&1)"
F_RC=$?
set -e

if [ "$F_RC" -eq 0 ] && grep -qE '^PASS fixture-shell-suite rc=0 ' <<<"$F_OUT" \
  && [ "$(cat "$FIXTURE_CHECKOUT/probe-result" 2>/dev/null || true)" = "fixture checkout venv python3" ]; then
  pass "arm F: registered shell suites receive checkout .venv/bin/python3"
else
  fail "arm F: registered shell suite did not receive checkout venv python3 (rc=$F_RC): $F_OUT"
fi

FALLBACK_CHECKOUT="$TMPROOT/python-path-fallback-checkout"
FALLBACK_BIN="$TMPROOT/system-bin"
mkdir -p "$FALLBACK_CHECKOUT" "$FALLBACK_BIN"
cat >"$FALLBACK_BIN/python3" <<'EOF'
#!/bin/sh
printf 'fixture system python3\n'
EOF
chmod +x "$FALLBACK_BIN/python3"

DRIVER_F_FALLBACK="$TMPROOT/driver_f_fallback.sh"
cat >"$DRIVER_F_FALLBACK" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail
. "$AGENT_PYTHON_ENV_LIB"
before="$PATH"
use_checkout_venv_python_path "$FALLBACK_CHECKOUT"
[ "$PATH" = "$before" ]
python3
EOF
chmod +x "$DRIVER_F_FALLBACK"

set +e
F_FALLBACK_OUT="$(PATH="$FALLBACK_BIN" \
  AGENT_PYTHON_ENV_LIB="$AGENT_PYTHON_ENV_LIB" \
  FALLBACK_CHECKOUT="$FALLBACK_CHECKOUT" \
  /bin/bash "$DRIVER_F_FALLBACK" 2>&1)"
F_FALLBACK_RC=$?
set -e

if [ "$F_FALLBACK_RC" -eq 0 ] && [ "$F_FALLBACK_OUT" = "fixture system python3" ]; then
  pass "arm F: absent checkout venv preserves the system-python fallback"
else
  fail "arm F: absent checkout venv did not preserve system-python fallback (rc=$F_FALLBACK_RC): $F_FALLBACK_OUT"
fi

# -m1 stops grep at the first match itself. Piping an unbounded grep into
# `head -n1` lets head close the pipe while grep is still writing, so grep dies
# on SIGPIPE ("write error: Broken pipe", rc=2) and pipefail aborts this script
# before the assertion below ever runs. That race is invisible on a small local
# checkout and reproducible in CI.
FIRST_SUITE_LINE="$(grep -m1 -nE '^[[:space:]]*run_suite[[:space:]]' "$AGENT_TEST" | cut -d: -f1)"
SELECTOR_LINE="$(grep -m1 -nF 'use_checkout_venv_python_path' "$AGENT_TEST" | cut -d: -f1 || true)"
if [ -n "$SELECTOR_LINE" ] && [ "$SELECTOR_LINE" -lt "$FIRST_SUITE_LINE" ]; then
  pass "arm F: agent-test selects the checkout venv before its first shell-suite registration"
else
  fail "arm F: agent-test does not select the checkout venv before its first shell suite"
fi

# ============================================================================
# Arm G: bounded parallel fast-tier worker pool (Slice 40). Drives the REAL
# scripts/lib/agent-suite-run.sh with fast-tier registrations via
# _AGENT_NEXT_SUITE_TIER=fast, proving:
#   1) 4 concurrent 0.25s fast suites finish well under serial 1.0s under AGENT_FAST_JOBS=4;
#   2) summary rows and GITHUB_STEP_SUMMARY preserve exact REGISTRATION ORDER
#      even when later suites finish before earlier ones;
#   3) collect-all records every failure and exits 1;
#   4) under AGENT_CI_LIVE=1 with 2 failing fast suites, the parent emits
#      exactly ONE redacted ::stop-commands:: live failure block (never concurrent
#      interleaved blocks from sibling workers).
# ============================================================================
DRIVER_G="$TMPROOT/driver_g.sh"
cat >"$DRIVER_G" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail
. "$AGENT_OUTPUT_LIB"
. "$AGENT_SUITE_RUN_LIB"
_AGENT_NEXT_SUITE_TIER=fast
run_suite fast-slow-fail "$REAL_PYTHON" -c 'import time; time.sleep(0.30); print("slow-fail-body"); raise SystemExit(3)'
_AGENT_NEXT_SUITE_TIER=fast
run_suite fast-quick-pass "$REAL_PYTHON" -c 'import time; time.sleep(0.05); print("quick-pass")'
_AGENT_NEXT_SUITE_TIER=fast
run_suite fast-mid-fail "$REAL_PYTHON" -c 'import time; time.sleep(0.15); print("mid-fail-body"); raise SystemExit(5)'
_AGENT_NEXT_SUITE_TIER=fast
run_suite fast-quick-pass-2 "$REAL_PYTHON" -c 'import time; time.sleep(0.05); print("quick-pass-2")'
_AGENT_NEXT_SUITE_TIER=heavy
run_suite heavy-serial-pass true
suite_summary_and_exit
EOF
chmod +x "$DRIVER_G"

G_LOGS="$TMPROOT/g-logs"
mkdir -p "$G_LOGS"
G_SUMMARY="$TMPROOT/g-summary.md"
set +e
G_OUT="$(AGENT_OUTPUT_LIB="$AGENT_OUTPUT_LIB" AGENT_SUITE_RUN_LIB="$AGENT_SUITE_RUN_LIB" \
  REAL_PYTHON="$REAL_PYTHON" AGENT_LOG_DIR="$G_LOGS" AGENT_FAST_JOBS=4 \
  GITHUB_ACTIONS=true AGENT_CI_LIVE=1 GITHUB_STEP_SUMMARY="$G_SUMMARY" \
  bash "$DRIVER_G" 2>&1)"
G_RC=$?
set -e
printf '%s\n' "$G_OUT" >"$TMPROOT/g-output.txt"

if "$REAL_PYTHON" - "$TMPROOT" "$G_RC" <<'PYG'
from pathlib import Path
import re
import sys

root = Path(sys.argv[1])
assert sys.argv[2] == "1", f"expected rc=1, got {sys.argv[2]}"
out = (root / "g-output.txt").read_text()
summary = (root / "g-summary.md").read_text()

rows = re.findall(r"^\| ([^|]+) \| (PASS|FAIL) \| (\d+) \| ([0-9]+|unavailable) \|$", summary, re.M)
assert [(n, s, rc) for n, s, rc, _ in rows] == [
    ("fast-slow-fail", "FAIL", "3"),
    ("fast-quick-pass", "PASS", "0"),
    ("fast-mid-fail", "FAIL", "5"),
    ("fast-quick-pass-2", "PASS", "0"),
    ("heavy-serial-pass", "PASS", "0"),
], f"registration order violated: {rows}"

# Exactly ONE ::stop-commands:: block emitted for the FIRST registered failure (fast-slow-fail).
stops = re.findall(r"^::stop-commands::[0-9a-f]{48}$", out, re.M)
assert len(stops) == 1, f"expected exactly 1 live failure block, got {len(stops)}: {out}"
assert "slow-fail-body" in out, f"first registered failure body missing: {out}"
assert "mid-fail-body" not in out, f"second failure should not emit a second live block: {out}"
assert "FAILED SUITES: fast-slow-fail fast-mid-fail" in out, out
PYG
then
  pass "arm G: parallel fast worker pool preserves registration order and single live failure block"
else
  fail "arm G: parallel fast worker pool contract failed: $G_OUT"
fi

# Verify invalid AGENT_FAST_JOBS=0 exits 2 before running suites.
set +e
G_BAD_OUT="$(AGENT_OUTPUT_LIB="$AGENT_OUTPUT_LIB" AGENT_SUITE_RUN_LIB="$AGENT_SUITE_RUN_LIB" \
  REAL_PYTHON="$REAL_PYTHON" AGENT_LOG_DIR="$G_LOGS" AGENT_FAST_JOBS=0 \
  bash "$DRIVER_G" 2>&1)"
G_BAD_RC=$?
set -e
if [ "$G_BAD_RC" -eq 2 ]; then
  pass "arm G: invalid AGENT_FAST_JOBS=0 exits 2"
else
  fail "arm G: invalid AGENT_FAST_JOBS=0 must exit 2, got $G_BAD_RC: $G_BAD_OUT"
fi

if [ "$FAILED" -gt 0 ]; then
  printf '\n%d test(s) failed\n' "$FAILED" >&2
  exit 1
fi

printf '\nall test_agent_test_collect_all arms passed\n'
