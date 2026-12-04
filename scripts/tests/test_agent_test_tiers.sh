#!/usr/bin/env bash
# Regression guard for the mechanically-total fast/heavy agent-test partition.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/../.." && pwd)"
AGENT_TEST="$REPO_ROOT/scripts/agent-test.sh"
AGENT_VERIFY="$REPO_ROOT/scripts/agent-verify.sh"
CHECKER="$REPO_ROOT/scripts/check-agent-test-tier-totality.sh"
CI="$REPO_ROOT/.github/workflows/ci.yml"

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

if [ ! -x "$CHECKER" ]; then
  fail "the totality checker is executable at scripts/check-agent-test-tier-totality.sh"
elif "$CHECKER" --script "$AGENT_TEST" --repo-root "$REPO_ROOT" --check-heavy-groups; then
  pass "the real agent-test registrations form an exact fast/heavy/group partition and reach all scripts/tests/test_*"
else
  fail "the real agent-test registrations must form an exact fast/heavy/group partition and reach all scripts/tests/test_*"
fi

INVALID_GROUP="$TMPROOT/agent-test-invalid-group.sh"
cp "$AGENT_TEST" "$INVALID_GROUP"
sed -i '0,/^[[:space:]]*_AGENT_NEXT_SUITE_GROUP="rust"$/s//_AGENT_NEXT_SUITE_GROUP="bogus"/' "$INVALID_GROUP"
set +e
INVALID_GROUP_OUT="$("$CHECKER" --script "$INVALID_GROUP" --check-heavy-groups 2>&1)"
INVALID_GROUP_RC=$?
set -e
if [ "$INVALID_GROUP_RC" -ne 0 ] && grep -qF 'invalid or missing heavy group' <<<"$INVALID_GROUP_OUT"; then
  pass "mutation: an invalid or missing heavy group hard-fails --check-heavy-groups"
else
  fail "mutation: invalid heavy group must hard-fail: rc=$INVALID_GROUP_RC out=$INVALID_GROUP_OUT"
fi

FAST_GROUP="$TMPROOT/agent-test-fast-group.sh"
cp "$AGENT_TEST" "$FAST_GROUP"
sed -i '0,/^[[:space:]]*run_tier_suite fast /s//_AGENT_NEXT_SUITE_GROUP="rust"\nrun_tier_suite fast /' "$FAST_GROUP"
set +e
FAST_GROUP_OUT="$("$CHECKER" --script "$FAST_GROUP" --check-heavy-groups 2>&1)"
FAST_GROUP_RC=$?
set -e
if [ "$FAST_GROUP_RC" -ne 0 ] && grep -qF 'unexpectedly carries heavy group' <<<"$FAST_GROUP_OUT"; then
  pass "mutation: a fast suite carrying a heavy group hard-fails --check-heavy-groups"
else
  fail "mutation: fast suite carrying heavy group must hard-fail: rc=$FAST_GROUP_RC out=$FAST_GROUP_OUT"
fi

# Mutation: unwired scripts/tests/test_*.{sh,py} files must hard-fail even when
# agent-test.sh uses `-s tests/other -p 'test_*.py'` or a wired test echoes/comments
# the orphan name (no cross-dir glob leakage, no transitive string spoofing).
UNWIRED_REPO="$TMPROOT/unwired-repo"
mkdir -p "$UNWIRED_REPO/scripts/tests" "$UNWIRED_REPO/tests/other"
git -C "$UNWIRED_REPO" init -q
git -C "$UNWIRED_REPO" config user.email test@example.com
git -C "$UNWIRED_REPO" config user.name Test
cat >"$UNWIRED_REPO/scripts/agent-test.sh" <<'EOF'
#!/usr/bin/env bash
run_tier_suite() {
  local registration_tier="$1" label="$2"; shift 2
  run_suite "$label" "$@"
}
run_tier_suite fast test-wired bash scripts/tests/test_wired.sh
run_tier_suite fast test-other-dir python3 -m unittest discover -s tests/other -p 'test_*.py'
run_tier_suite heavy test-heavy true
EOF
cat >"$UNWIRED_REPO/scripts/tests/test_wired.sh" <<'EOF'
#!/usr/bin/env bash
echo "never ran bash scripts/tests/test_spoofed_orphan.sh"
# bash test_unwired_orphan.py
exit 0
EOF
printf '#!/usr/bin/env bash\nexit 0\n' >"$UNWIRED_REPO/scripts/tests/test_unwired_orphan.sh"
printf 'if __name__ == "__main__": pass\n' >"$UNWIRED_REPO/scripts/tests/test_unwired_orphan.py"
printf '#!/usr/bin/env bash\nexit 0\n' >"$UNWIRED_REPO/scripts/tests/test_spoofed_orphan.sh"
git -C "$UNWIRED_REPO" add -A
git -C "$UNWIRED_REPO" commit -q -m "seed unwired fixture"
set +e
UNWIRED_OUT="$("$CHECKER" --script "$UNWIRED_REPO/scripts/agent-test.sh" --repo-root "$UNWIRED_REPO" 2>&1)"
UNWIRED_RC=$?
set -e
if [ "$UNWIRED_RC" -ne 0 ] \
  && grep -qF 'unwired test script scripts/tests/test_unwired_orphan.sh' <<<"$UNWIRED_OUT" \
  && grep -qF 'unwired test script scripts/tests/test_unwired_orphan.py' <<<"$UNWIRED_OUT" \
  && grep -qF 'unwired test script scripts/tests/test_spoofed_orphan.sh' <<<"$UNWIRED_OUT"; then
  pass "mutation: unwired .sh/.py and spoofed-echo scripts/tests/test_* hard-fail reachability"
else
  fail "mutation: unwired .sh/.py and spoofed scripts must hard-fail: rc=$UNWIRED_RC out=$UNWIRED_OUT"
fi

UNASSIGNED="$TMPROOT/agent-test-unassigned.sh"
cp "$AGENT_TEST" "$UNASSIGNED"
sed -i '0,/^[[:space:]]*run_tier_suite fast /s//run_tier_suite neither /' "$UNASSIGNED"
set +e
UNASSIGNED_OUT="$("$CHECKER" --script "$UNASSIGNED" 2>&1)"
UNASSIGNED_RC=$?
set -e
if [ "$UNASSIGNED_RC" -ne 0 ] && grep -qF 'unassigned' <<<"$UNASSIGNED_OUT"; then
  pass "mutation: an unassigned registered suite hard-fails"
else
  fail "mutation: an unassigned registered suite must hard-fail: $UNASSIGNED_OUT"
fi

DUPLICATE="$TMPROOT/agent-test-duplicate.sh"
cp "$AGENT_TEST" "$DUPLICATE"
sed -i '0,/^[[:space:]]*run_tier_suite fast test-release-version-surfaces /s//run_tier_suite fast test-set-version /' "$DUPLICATE"
set +e
DUPLICATE_OUT="$("$CHECKER" --script "$DUPLICATE" 2>&1)"
DUPLICATE_RC=$?
set -e
if [ "$DUPLICATE_RC" -ne 0 ] && grep -qF 'duplicate suite label' <<<"$DUPLICATE_OUT"; then
  pass "mutation: a duplicate suite label in the same tier hard-fails"
else
  fail "mutation: a duplicate suite label in the same tier must hard-fail: $DUPLICATE_OUT"
fi

RAW="$TMPROOT/agent-test-raw-registration.sh"
cp "$AGENT_TEST" "$RAW"
sed -i '/suite_summary_and_exit/i run_suite silently-unassigned true' "$RAW"
set +e
RAW_OUT="$("$CHECKER" --script "$RAW" 2>&1)"
RAW_RC=$?
set -e
if [ "$RAW_RC" -ne 0 ] && grep -qF 'raw run_suite registration' <<<"$RAW_OUT"; then
  pass "mutation: a raw unpartitioned registration hard-fails"
else
  fail "mutation: a raw unpartitioned registration must hard-fail: $RAW_OUT"
fi

INDIRECT="$TMPROOT/agent-test-indirect-registration.sh"
cp "$AGENT_TEST" "$INDIRECT"
sed -i '$a\
indirect_run() {\
  run_suite "$@"\
}\
indirect_run silently-unassigned true' "$INDIRECT"
set +e
INDIRECT_OUT="$("$CHECKER" --script "$INDIRECT" 2>&1)"
INDIRECT_RC=$?
set -e
if [ "$INDIRECT_RC" -ne 0 ] && grep -qF 'raw run_suite registration' <<<"$INDIRECT_OUT"; then
  pass "mutation: a local raw-registration wrapper hard-fails"
else
  fail "mutation: a local raw-registration wrapper must hard-fail: $INDIRECT_OUT"
fi

run_argv() {
  set +e
  ARGV_OUT="$(cd "$REPO_ROOT" && timeout 20 bash scripts/agent-test.sh "$@" 2>&1)"
  ARGV_RC=$?
  set -e
}

run_argv --tier=invalid
if [ "$ARGV_RC" -eq 2 ] && grep -qF 'Usage:' <<<"$ARGV_OUT"; then
  pass "an invalid --tier exits 2 before any suite runs"
else
  fail "an invalid --tier must exit 2 before any suite runs: rc=$ARGV_RC out=$ARGV_OUT"
fi

set +e
VERIFY_OUT="$(cd "$REPO_ROOT" && timeout 20 bash "$AGENT_VERIFY" --tier=invalid 2>&1)"
VERIFY_RC=$?
set -e
if [ "$VERIFY_RC" -eq 2 ] && grep -qF 'Usage:' <<<"$VERIFY_OUT"; then
  pass "agent-verify rejects an invalid tier before any verifier step runs"
else
  fail "agent-verify must reject an invalid tier before any verifier step runs: rc=$VERIFY_RC out=$VERIFY_OUT"
fi

run_argv --tier=fast --exclude-suite=test-set-version
if [ "$ARGV_RC" -eq 2 ] && grep -qF 'cannot combine' <<<"$ARGV_OUT"; then
  pass "a tier gate refuses an exclusion instead of silently omitting a suite"
else
  fail "a tier gate must refuse an exclusion: rc=$ARGV_RC out=$ARGV_OUT"
fi

run_argv --tier=heavy --group=invalid
if [ "$ARGV_RC" -eq 2 ] && grep -qF 'Usage:' <<<"$ARGV_OUT"; then
  pass "an invalid --group exits 2 before any suite runs"
else
  fail "an invalid --group must exit 2 before any suite runs: rc=$ARGV_RC out=$ARGV_OUT"
fi

run_argv --group=rust
if [ "$ARGV_RC" -eq 2 ] && grep -qF 'requires --tier=heavy' <<<"$ARGV_OUT"; then
  pass "--group without --tier=heavy exits 2 before any suite runs"
else
  fail "--group without --tier=heavy must exit 2: rc=$ARGV_RC out=$ARGV_OUT"
fi

run_argv --tier=fast --group=rust
if [ "$ARGV_RC" -eq 2 ] && grep -qF 'requires --tier=heavy' <<<"$ARGV_OUT"; then
  pass "--group with --tier=fast exits 2 before any suite runs"
else
  fail "--group with --tier=fast must exit 2: rc=$ARGV_RC out=$ARGV_OUT"
fi

if grep -qF 'agent_test_tier="all"' "$AGENT_TEST" \
  && grep -qF -- '--tier=fast|heavy|all' "$AGENT_TEST" \
  && grep -qF -- '--group=rust|python|ts|heavy-slices' "$AGENT_TEST"; then
  pass "agent-test defaults to all and documents the stable tier and group interface"
else
  fail "agent-test must default to --tier=all and document fast|heavy|all and --group"
fi

job_block() {
  awk -v job="$1" '
    $0 == "  " job ":" { active = 1; next }
    active && /^  [[:alnum:]_-]+:$/ { exit }
    active { print }
  ' "$CI"
}

verify_fast_block=""
verify_rust_build_block=""
verify_rust_shard_block=""
verify_rust_doctests_block=""
verify_python_block=""
verify_ts_block=""
verify_heavy_slices_block=""
verify_block=""
if [ -f "$CI" ]; then
  verify_fast_block="$(job_block verify-fast)"
  verify_rust_build_block="$(job_block verify-rust-build)"
  verify_rust_shard_block="$(job_block verify-rust-shard)"
  verify_rust_doctests_block="$(job_block verify-rust-doctests)"
  verify_python_block="$(job_block verify-python)"
  verify_ts_block="$(job_block verify-ts)"
  verify_heavy_slices_block="$(job_block verify-heavy-slices)"
  verify_block="$(job_block verify)"
fi
if [ -f "$CI" ] \
  && grep -qF 'bash scripts/agent-verify.sh --tier=fast' <<<"$verify_fast_block" \
  && grep -qF 'scripts/test-rust-workspace.sh --archive' <<<"$verify_rust_build_block" \
  && grep -qF -- '--run-archive' <<<"$verify_rust_shard_block" \
  && grep -qF 'cargo test --locked --workspace --doc' <<<"$verify_rust_doctests_block" \
  && grep -qF 'bash scripts/agent-test.sh --tier=heavy --group=python' <<<"$verify_python_block" \
  && grep -qF 'bash scripts/agent-test.sh --tier=heavy --group=ts' <<<"$verify_ts_block" \
  && grep -qF 'bash scripts/agent-test.sh --tier=heavy --group=heavy-slices' <<<"$verify_heavy_slices_block" \
  && grep -qF -- '- verify-heavy-slices' <<<"$verify_block"; then
  pass "CI runs explicit --tier=fast and split heavy group/nextest jobs gated by verify"
else
  fail "CI must run explicit --tier=fast and split heavy group/nextest jobs gated by verify"
fi

PLAN_INSPECT_SCRIPT="$TMPROOT/agent-test-plan.sh"
ln -s "$REPO_ROOT/scripts/lib" "$TMPROOT/lib"
cp "$AGENT_TEST" "$PLAN_INSPECT_SCRIPT"
sed -i 's/^suite_summary_and_exit$/printf "%s\\n" "${_PLANNED_LABELS[@]:-}"/' "$PLAN_INSPECT_SCRIPT"
expect_group_labels() {
  local group="$1" expected="$2" actual
  actual="$(cd "$REPO_ROOT" && bash "$PLAN_INSPECT_SCRIPT" --tier=heavy --group="$group" | tr '\n' ' ' | sed 's/[[:space:]]*$//')"
  if [ "$actual" = "$expected" ]; then
    pass "--tier=heavy --group=$group dispatches exact registered suites ($actual)"
  else
    fail "--tier=heavy --group=$group expected [$expected] got [$actual]"
  fi
}
expect_group_labels rust "test-rust test-check-low-core-concurrency"
expect_group_labels python "test-python test-python-native-receipt"
expect_group_labels ts "test-ts test-napi-build-hermetic-executable"
expect_group_labels heavy-slices "test-heavy-engine-slice-suites test-heavy-sdk-slice-suites test-slice30-g-cli test-tegra-node-early-cuinit"

if [ "$FAILED" -gt 0 ]; then
  printf '\n%d test(s) failed\n' "$FAILED" >&2
  exit 1
fi
printf '\nall agent-test tier totality tests passed\n'
