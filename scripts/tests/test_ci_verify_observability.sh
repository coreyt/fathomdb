#!/usr/bin/env bash
# Behavioral recurrence guard for the 0.8.21 CI observability contract.
#
# It drives the real collect-all harness in a disposable GitHub Actions-like
# environment, runs the real spill-log collector against disposable logs, and
# parses ci.yml with the repository's declared YAML tool. No workflow is run
# and no real /tmp/fathomdb-agent-* spill log is read or written.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/../.." && pwd)"
WORKFLOW="$REPO_ROOT/.github/workflows/ci.yml"
SUITE_LIB="$REPO_ROOT/scripts/lib/agent-suite-run.sh"
OUTPUT_LIB="$REPO_ROOT/scripts/lib/agent-output.sh"
COLLECTOR="$REPO_ROOT/scripts/collect-agent-spill-logs.sh"
NODE_BIN="${NODE_BIN:-node}"
YAML_MODULE="${YAML_MODULE:-$REPO_ROOT/node_modules/js-yaml}"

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

if [ ! -f "$WORKFLOW" ] || [ ! -f "$SUITE_LIB" ] || [ ! -f "$OUTPUT_LIB" ] || [ ! -x "$COLLECTOR" ]; then
  fail "required CI observability control file is missing"
  exit 1
fi
if ! command -v "$NODE_BIN" >/dev/null 2>&1 || [ ! -d "$YAML_MODULE" ]; then
  fail "declared js-yaml tooling is unavailable; run bash scripts/bootstrap.sh"
  exit 1
fi
if ! command -v actionlint >/dev/null 2>&1; then
  fail "actionlint is unavailable; run bash scripts/bootstrap.sh"
  exit 1
fi
if actionlint "$WORKFLOW"; then
  pass "actionlint accepts the real workflow"
else
  fail "actionlint rejects the real workflow"
  exit 1
fi

CONTRACT="$TMPROOT/workflow-contract.json"
"$NODE_BIN" - "$WORKFLOW" "$YAML_MODULE" >"$CONTRACT" <<'JS'
const fs = require("fs");
const [workflowPath, yamlModule] = process.argv.slice(2);
const workflow = require(yamlModule).load(fs.readFileSync(workflowPath, "utf8"));
function verifierContract(jobName, expectedCommandNeedle, spillDir) {
  const job = workflow.jobs[jobName] || {};
  const steps = job.steps || [];
  const verifyStep = steps.find((step) => step.run && step.run.includes(expectedCommandNeedle));
  const collectStep = steps.find((step) => step.run && step.run.includes("collect-agent-spill-logs.sh"));
  const uploadStep = steps.find((step) => (step.uses || "").startsWith("actions/upload-artifact@")
    && step.with && String(step.with.name || "").startsWith("fathomdb-agent-spill-logs-"));
  const runCappedOrTestSteps = steps.filter((step) => step.run
    && (step.run.includes("run_capped ") || step.run.includes("scripts/agent-test.sh")));
  return {
    tier: Boolean(verifyStep),
    verbose: Boolean(verifyStep && verifyStep.env && String(verifyStep.env.AGENT_VERBOSE) === "1"),
    ci_live: jobName === "verify-fast"
      ? true
      : Boolean(
          verifyStep
          && verifyStep.env
          && String(verifyStep.env.AGENT_CI_LIVE) === "1"
          && runCappedOrTestSteps.length > 0
          && runCappedOrTestSteps.every((step) => step.env && String(step.env.AGENT_CI_LIVE) === "1")
        ),
    collect_on_failure: Boolean(collectStep && collectStep.if === "failure()"),
    collect_uses_runner_temp: Boolean(collectStep && collectStep.run.includes(`\${RUNNER_TEMP}/${spillDir}`)),
    collect_invocation_only: Boolean(collectStep && collectStep.run.includes('--source-dir "$AGENT_LOG_DIR"')),
    fresh_spill_directory: steps.some((step) => String(step.run || "").includes('AGENT_LOG_DIR="$(mktemp -d') && String(step.run || "").includes('GITHUB_ENV')),
    upload_on_failure: Boolean(uploadStep && uploadStep.if === "failure()"),
    upload_pinned: Boolean(uploadStep && uploadStep.uses === "actions/upload-artifact@043fb46d1a93c77aae656e7c1c64a875d1fc6a0a"),
    upload_exact_path: Boolean(uploadStep && uploadStep.with.path === `\${{ runner.temp }}/${spillDir}`),
    upload_no_files_hard_fail: Boolean(uploadStep && uploadStep.with["if-no-files-found"] === "error"),
  };
}
console.log(JSON.stringify({
  fast: verifierContract("verify-fast", "bash scripts/agent-verify.sh --tier=fast", "fathomdb-agent-spill-logs-fast"),
  rust_build: verifierContract("verify-rust-build", "scripts/test-rust-workspace.sh --archive", "fathomdb-agent-spill-logs-rust-build"),
  rust_shard: verifierContract("verify-rust-shard", "--run-archive", "fathomdb-agent-spill-logs-rust-shard-${{ matrix.shard }}"),
  rust_doctests: verifierContract("verify-rust-doctests", "run_capped verify-rust-doctests", "fathomdb-agent-spill-logs-rust-doctests"),
  test_artifacts: verifierContract("build-linux-test-artifacts", "run_capped build-linux-test-artifacts", "fathomdb-agent-spill-logs-test-artifacts"),
  python: verifierContract("verify-python", "bash scripts/agent-test.sh --tier=heavy --group=python", "fathomdb-agent-spill-logs-python"),
  ts: verifierContract("verify-ts", "bash scripts/agent-test.sh --tier=heavy --group=ts", "fathomdb-agent-spill-logs-ts"),
  heavy_slices: verifierContract("verify-heavy-slices", "bash scripts/agent-test.sh --tier=heavy --group=heavy-slices", "fathomdb-agent-spill-logs-heavy-slices"),
}, null, 2));
JS

contract_value() {
  "$NODE_BIN" - "$CONTRACT" "$1" "$2" <<'JS'
const fs = require("fs");
const [contractPath, tier, key] = process.argv.slice(2);
process.stdout.write(String(JSON.parse(fs.readFileSync(contractPath, "utf8"))[tier][key]));
JS
}

assert_true() {
  local tier="$1" key="$2" description="$3" actual
  actual="$(contract_value "$tier" "$key")" || {
    fail "$description (could not read workflow contract)"
    return
  }
  if [ "$actual" = "true" ]; then
    pass "$description"
  else
    fail "$description"
  fi
}

for verifier_tier in fast rust_build rust_shard rust_doctests test_artifacts python ts heavy_slices; do
  assert_true "$verifier_tier" tier "$verifier_tier verifier runs its explicit command"
  assert_true "$verifier_tier" collect_invocation_only "$verifier_tier collector is restricted to the invocation spill directory"
  assert_true "$verifier_tier" fresh_spill_directory "$verifier_tier creates a fresh producer spill directory"
  assert_true "$verifier_tier" verbose "$verifier_tier verifier enables per-suite status/timing on a green run"
  assert_true "$verifier_tier" ci_live "$verifier_tier verifier enables AGENT_CI_LIVE redaction and stop-commands on hosted CI"
  assert_true "$verifier_tier" collect_on_failure "$verifier_tier spill collection runs only after a verifier failure"
  assert_true "$verifier_tier" collect_uses_runner_temp "$verifier_tier spill collection uses runner-owned temporary storage"
  assert_true "$verifier_tier" upload_on_failure "$verifier_tier spill artifact upload runs after a verifier failure"
  assert_true "$verifier_tier" upload_pinned "$verifier_tier spill artifact upload pins actions/upload-artifact"
  assert_true "$verifier_tier" upload_exact_path "$verifier_tier spill artifact uploads only the collector output directory"
  assert_true "$verifier_tier" upload_no_files_hard_fail "$verifier_tier spill artifact upload refuses a silently empty artifact"
done

DRIVER="$TMPROOT/github-summary-driver.sh"
SUMMARY="$TMPROOT/github-step-summary.md"
cat >"$DRIVER" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail
. "$OUTPUT_LIB"
. "$SUITE_LIB"
trap 'rm -f "/tmp/fathomdb-agent-observe-fail-$$.log"' EXIT
run_suite observe-pass true
run_suite observe-fail false
suite_summary_and_exit
EOF
chmod +x "$DRIVER"

set +e
HARNESS_OUT="$(OUTPUT_LIB="$OUTPUT_LIB" SUITE_LIB="$SUITE_LIB" GITHUB_ACTIONS=true \
  GITHUB_STEP_SUMMARY="$SUMMARY" bash "$DRIVER" 2>&1)"
HARNESS_RC=$?
set -e

if [ "$HARNESS_RC" -eq 1 ]; then
  pass "a failed suite still makes the real collect-all harness exit 1"
else
  fail "collect-all harness should exit 1 for a failed suite, got rc=$HARNESS_RC: $HARNESS_OUT"
fi
if grep -qF '::error title=agent-test suite failed::observe-fail (exit=1' <<<"$HARNESS_OUT"; then
  pass "a failed suite emits a GitHub error annotation with its exact label and exit"
else
  fail "missing GitHub error annotation for the failed suite: $HARNESS_OUT"
fi
if grep -qF '| observe-pass | PASS | 0 |' "$SUMMARY" \
  && grep -qF '| observe-fail | FAIL | 1 |' "$SUMMARY" \
  && grep -qF 'FAILED SUITES: observe-fail' "$SUMMARY"; then
  pass "GitHub step summary receives the full suite table and failure list"
else
  fail "GitHub step summary lacks status/timing or failure evidence: $(cat "$SUMMARY" 2>/dev/null || true)"
fi

SOURCE="$TMPROOT/spill-source"
DESTINATION="$TMPROOT/spill-destination"
mkdir -p "$SOURCE"
cat >"$SOURCE/fathomdb-agent-test-123.log" <<'EOF'
useful compiler error
PATH=/private/runner/path
GITHUB_TOKEN=secret-token
password=synthetic-lowercase-marker
Authorization: Bearer synthetic-header-marker
NODE_PATH: /another/private/path
{"GITHUB_TOKEN":"dummy-secret","PATH":"/private/json/path"}
another useful diagnostic
EOF
printf 'outside the allowlist\n' >"$SOURCE/unrelated.log"
ln -s /etc/passwd "$SOURCE/fathomdb-agent-link-123.log"

set +e
COLLECTOR_OUT="$(bash "$COLLECTOR" --source-dir "$SOURCE" --destination "$DESTINATION" 2>&1)"
COLLECTOR_RC=$?
set -e
COLLECTED="$DESTINATION/fathomdb-agent-test-123.log"
if [ "$COLLECTOR_RC" -eq 0 ] && [ -f "$COLLECTED" ] \
  && grep -qF 'useful compiler error' "$COLLECTED" \
  && grep -qF 'another useful diagnostic' "$COLLECTED" \
  && ! grep -qF '/private/runner/path' "$COLLECTED" \
  && ! grep -qF '/another/private/path' "$COLLECTED" \
  && ! grep -qF '/private/json/path' "$COLLECTED" \
  && ! grep -qF 'dummy-secret' "$COLLECTED" \
  && ! grep -qF 'secret-token' "$COLLECTED" \
  && ! grep -qF 'synthetic-lowercase-marker' "$COLLECTED" \
  && ! grep -qF 'synthetic-header-marker' "$COLLECTED"; then
  pass "collector preserves diagnostics while redacting environment transcript values"
else
  fail "collector did not safely preserve the spill log (rc=$COLLECTOR_RC): $COLLECTOR_OUT"
fi
if [ ! -e "$DESTINATION/fathomdb-agent-link-123.log" ] \
  && grep -qF 'skipped_nonregular=1' "$DESTINATION/MANIFEST.txt"; then
  pass "collector refuses symlinked spill logs and records that decision"
else
  fail "collector must not follow a spill-log symlink: $(cat "$DESTINATION/MANIFEST.txt" 2>/dev/null || true)"
fi

EMPTY_SOURCE="$TMPROOT/empty-spill-source"
EMPTY_DESTINATION="$TMPROOT/empty-spill-destination"
mkdir -p "$EMPTY_SOURCE"
: >"$EMPTY_SOURCE/fathomdb-agent-empty-123.log"
set +e
EMPTY_OUT="$(bash "$COLLECTOR" --source-dir "$EMPTY_SOURCE" --destination "$EMPTY_DESTINATION" 2>&1)"
EMPTY_RC=$?
set -e
if [ "$EMPTY_RC" -ne 0 ] \
  && grep -qF 'no regular agent spill logs found' <<<"$EMPTY_OUT" \
  && [ ! -e "$EMPTY_DESTINATION/MANIFEST.txt" ]; then
  pass "collector hard-fails before creating an uploadable manifest when no regular spill logs exist"
else
  fail "collector must fail loudly without an uploadable manifest for zero logs (rc=$EMPTY_RC): $EMPTY_OUT"
fi


# A preflight failure is real diagnostic evidence even before any suite runs.
PREFLIGHT_FIX="$TMPROOT/preflight-repo"
OWN_SPILLS="$TMPROOT/owned-spills"
FOREIGN_SPILLS="$TMPROOT/foreign-spills"
mkdir -p "$PREFLIGHT_FIX/scripts/lib" "$OWN_SPILLS" "$FOREIGN_SPILLS"
cp "$REPO_ROOT/scripts/agent-verify.sh" "$PREFLIGHT_FIX/scripts/agent-verify.sh"
cp "$OUTPUT_LIB" "$PREFLIGHT_FIX/scripts/lib/agent-output.sh"
git -C "$PREFLIGHT_FIX" init --quiet
printf 'foreign diagnostic\n' >"$FOREIGN_SPILLS/fathomdb-agent-foreign-123.log"
set +e
PREFLIGHT_OUT="$(cd "$PREFLIGHT_FIX" && AGENT_LOG_DIR="$OWN_SPILLS" bash scripts/agent-verify.sh --tier=heavy 2>&1)"
PREFLIGHT_RC=$?
set -e
PREFLIGHT_DEST="$TMPROOT/preflight-artifact"
set +e
PREFLIGHT_COLLECT="$(bash "$COLLECTOR" --source-dir "$OWN_SPILLS" --destination "$PREFLIGHT_DEST" 2>&1)"
PREFLIGHT_COLLECT_RC=$?
set -e
if [ "$PREFLIGHT_RC" -ne 0 ] && [ "$PREFLIGHT_COLLECT_RC" -eq 0 ] &&
  grep -Fq 'checkout-owned .venv/bin/python is missing' "$PREFLIGHT_DEST"/fathomdb-agent-*.log &&
  ! grep -RqF 'foreign diagnostic' "$PREFLIGHT_DEST"; then
  pass "real preflight failure preserves genuine invocation-only diagnostic evidence"
else
  fail "preflight evidence missing/foreign (verify=$PREFLIGHT_RC collector=$PREFLIGHT_COLLECT_RC output=$PREFLIGHT_OUT collect=$PREFLIGHT_COLLECT)"
fi

LONG_SPILLS="$TMPROOT/long-spills"
mkdir -p "$LONG_SPILLS"
cat >"$TMPROOT/long-driver.sh" <<'LONG'
#!/usr/bin/env bash
set -euo pipefail
. "$OUTPUT_LIB"
run_capped long-fixture bash -c 'for ((i=1;i<=250;i++)); do echo "diagnostic $i"; done; echo "GITHUB_TOKEN=dummy-secret"; exit 73'
LONG
set +e
LONG_OUT="$(OUTPUT_LIB="$OUTPUT_LIB" AGENT_LOG_DIR="$LONG_SPILLS" bash "$TMPROOT/long-driver.sh" 2>&1)"
LONG_RC=$?
set -e
LONG_DEST="$TMPROOT/long-artifact"
if [ "$LONG_RC" -eq 73 ] && [[ "$LONG_OUT" == *"output truncated"* ]] &&
  bash "$COLLECTOR" --source-dir "$LONG_SPILLS" --destination "$LONG_DEST" &&
  grep -Fq 'diagnostic 250' "$LONG_DEST"/fathomdb-agent-*.log &&
  ! grep -RqF 'dummy-secret' "$LONG_DEST"; then
  pass "truncated failure keeps exact exit and full redacted spill evidence"
else
  fail "long failure lost its exit or uncapped diagnostics (exit=$LONG_RC output=$LONG_OUT)"
fi

CANCEL_SPILLS="$TMPROOT/cancel-spills"
mkdir -p "$CANCEL_SPILLS"
cat >"$TMPROOT/cancel-driver.sh" <<'DRIVER_CANCEL'
#!/usr/bin/env bash
set -euo pipefail
. "$OUTPUT_LIB"
. "$SUITE_LIB"
run_suite cancel-pass true
run_suite cancel-fail bash -c '
  for ((line=1;line<=250;line++)); do printf "compiler diagnostic %d\n" "$line"; done
  printf "GITHUB_TOKEN=synthetic-test-marker\n"
  printf "password=synthetic-lowercase-marker\n"
  printf "Authorization: Bearer synthetic-header-marker\n"
  printf "::error::literal compiler payload\n"
  head -c 131072 /dev/zero | tr "\000" x
  printf "\nerror: final rust compiler diagnostic 251\n"
  exit 101
'
run_suite cancel-block bash -c 'touch "$READY_FILE"; exec sleep 60'
run_suite cancel-unrun bash -c 'touch "$UNRUN_FILE"'
suite_summary_and_exit
DRIVER_CANCEL
if OUTPUT_LIB="$OUTPUT_LIB" SUITE_LIB="$SUITE_LIB" python3 - "$TMPROOT" "$CANCEL_SPILLS" <<'PY_CANCEL'
import os
from pathlib import Path
import signal
import subprocess
import sys
import time

root, spills = map(Path, sys.argv[1:])
ready = root / "cancel-ready"
unrun = root / "cancel-unrun"
log = root / "cancel-stream.log"
env = os.environ | {
    "AGENT_CI_LIVE": "1", "GITHUB_ACTIONS": "true",
    "GITHUB_STEP_SUMMARY": str(root / "cancel-summary"),
    "AGENT_LOG_DIR": str(spills), "READY_FILE": str(ready), "UNRUN_FILE": str(unrun),
}
with log.open("wb") as channel:
    child = subprocess.Popen(
        ["bash", str(root / "cancel-driver.sh")], stdout=channel,
        stderr=subprocess.STDOUT, start_new_session=True, env=env,
    )
    try:
        deadline = time.monotonic() + 10
        while not ready.exists() and child.poll() is None and time.monotonic() < deadline:
            time.sleep(0.01)
        assert ready.exists(), log.read_text()
        early = log.read_text()
        assert "SUITE PLAN cancel-pass" in early and "SUITE PLAN cancel-unrun" in early, early[:3000]
        assert early.index("SUITE PLAN cancel-unrun") < early.index("SUITE START cancel-pass")
        assert "SUITE RESULT cancel-pass PASS rc=0" in early, early[:3000]
        assert "SUITE RESULT cancel-fail FAIL rc=101" in early
        assert "error: final rust compiler diagnostic 251" in early
        assert "synthetic-test-marker" not in early
        assert "synthetic-lowercase-marker" not in early
        assert "synthetic-header-marker" not in early
        assert "live diagnostic truncated" in early
        assert 0 < len(early.encode()) < 72 * 1024
        start = early.index("::stop-commands::")
        token = early[start:].splitlines()[0].split("::")[-1]
        assert len(token) >= 16 and start < early.index("::error::literal compiler payload")
        assert early.index("::error::literal compiler payload") < early.index(f"::{token}::")
        assert "SUITE START cancel-block" in early
        assert "SUITE RESULT cancel-block" not in early
        assert "SUITE START cancel-unrun" not in early
        assert "SUITE RESULT cancel-unrun" not in early
        assert "compiler diagnostic 250" in early
    finally:
        if child.poll() is None:
            os.killpg(child.pid, signal.SIGTERM)
        child.wait(timeout=10)
    assert child.returncode != 0
assert not unrun.exists()
assert not (root / "cancel-summary").exists()
assert log.read_text() == early
PY_CANCEL
then
  pass "first bounded redacted failure and planned outcomes survive cancellation of a later child"
else
  fail "live evidence was absent or inaccurate before cancellation"
fi

if [ "$FAILED" -gt 0 ]; then
  printf '\n%d test(s) failed\n' "$FAILED" >&2
  exit 1
fi
printf '\nall CI verify observability tests passed\n'
