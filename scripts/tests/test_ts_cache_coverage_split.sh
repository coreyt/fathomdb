#!/usr/bin/env bash
# Static contract for the cache-aware TypeScript test split.  The ordinary
# agent loop must remain local/preworkable by setting the network skip gate;
# the default-embedder CI job owns the same seven network-gated files after it
# has warmed (or deliberately failed to warm) the BGE cache.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="${REPO_ROOT:-$(cd "$SCRIPT_DIR/../.." && pwd)}"
AGENT_TEST="$REPO_ROOT/scripts/agent-test.sh"
CI="$REPO_ROOT/.github/workflows/ci.yml"

FAILED=0
pass() { printf 'PASS  %s\n' "$1"; }
fail() { printf 'FAIL  %s\n' "$1" >&2; FAILED=$((FAILED + 1)); }

# Line number (1-based, within $2) of the first line containing fixed string
# $1; EMPTY when there is genuinely no match.
#
# This replaces `grep -nF … | head -n1 | cut -d: -f1 || true`. That idiom has
# two defects and the `|| true` is the worse one: `head -n1` closes the pipe
# while grep is still scanning, so grep can be SIGPIPEd, and `|| true` then
# converts that crash into an EMPTY STRING — indistinguishable from "the CI job
# does not warm the cache". The ordering assertions downstream simply skip
# themselves on an empty value, so a broken pipe would report a silent
# non-result. A wrong answer is worse than an abort.
#
# Here `grep -m1` stops the producer itself (nothing exits early, so there is
# nothing to race) and the rc is read explicitly: 0 = match, 1 = no match, and
# anything else is a real failure that returns non-zero and, under `set -e`,
# aborts loudly instead of being laundered into "".
first_match_line_no() {
  local needle="$1" haystack="$2" hit rc
  set +e
  hit="$(grep -nF -m1 -e "$needle" <<<"$haystack")"
  rc=$?
  set -e
  case "$rc" in
    0) printf '%s' "${hit%%:*}" ;;
    1) : ;;
    *)
      printf 'test_ts_cache_coverage_split: grep failed (rc=%d) searching for `%s`\n' \
        "$rc" "$needle" >&2
      return "$rc"
      ;;
  esac
}

if [ ! -f "$AGENT_TEST" ] || [ ! -f "$CI" ]; then
  fail "agent-test.sh and ci.yml must exist"
  exit 1
fi

# These are every and only TypeScript test files whose bodies honor the shared
# network gate.  Keep the set explicit: a new network-gated file must be
# consciously routed through the dedicated cache-owning CI job too.
expected_gated_files=(
  src/ts/tests/embed-batch-cls.test.ts
  src/ts/tests/embedder-event-narrowing.test.ts
  src/ts/tests/functional-embed.test.ts
  src/ts/tests/release-surface.test.ts
  src/ts/tests/slice20c-flush-barrier.test.ts
  src/ts/tests/slice40-wp40d.test.ts
  src/ts/tests/tc67-unsupported-vector-kind-report.test.ts
  src/ts/tests/use-default-embedder.test.ts
)
mapfile -t actual_gated_files < <(
  cd "$REPO_ROOT"
  find src/ts/tests -type f -name '*.test.ts' -exec grep -l 'FATHOMDB_SKIP_NETWORK_TESTS' {} + | sort
)
if [ "${actual_gated_files[*]}" = "${expected_gated_files[*]}" ]; then
  pass "exactly the eight audited TypeScript files honor the network gate"
else
  fail "network-gated TypeScript files drifted: expected [${expected_gated_files[*]}], got [${actual_gated_files[*]}]"
fi

# The generic heavy tier owns all TypeScript tests, but must make the seven
# network-dependent arms skip rather than require a live model download. Keep
# the command in its array: run_tier_maybe_suite distinguishes an absent local
# node_modules directory from a passing test suite.
if grep -qxE "[[:space:]]*ts_suite_command=\(env FATHOMDB_SKIP_NETWORK_TESTS=1 bash -c 'cd src/ts && npm run test:prebuilt --silent'\)" "$AGENT_TEST" \
  && grep -qxE "[[:space:]]*ts_suite_command=\(env FATHOMDB_SKIP_NETWORK_TESTS=1 bash -c 'cd src/ts && npm test --silent'\)" "$AGENT_TEST" \
  && grep -qxE '[[:space:]]*run_tier_maybe_suite heavy test-ts "\$ts_suite_skip_reason" "\$\{ts_suite_command\[@\]\}"' "$AGENT_TEST"; then
  pass "generic heavy test tier routes TypeScript (prebuilt and build modes) through the network skip gate"
else
  fail "generic heavy test-ts must set FATHOMDB_SKIP_NETWORK_TESTS=1 in both modes and register through run_tier_maybe_suite"
fi
if grep -q 'RELEASE_SURFACE_TESTS' "$AGENT_TEST"; then
  fail "generic agent-test must not enable the dedicated release-surface suite"
else
  pass "generic agent-test leaves release-surface coverage to its dedicated job"
fi

default_embedder_block="$(awk '
  /^  default-embedder-tests:$/ { in_job = 1; next }
  in_job && /^  [[:alnum:]_-]+:$/ { exit }
  in_job { print }
' "$CI")"
if [ -z "$default_embedder_block" ]; then
  fail "ci.yml must retain default-embedder-tests"
else
  if grep -qE '^[[:space:]]*timeout-minutes:[[:space:]]*60[[:space:]]*$' <<<"$default_embedder_block"; then
    pass "default-embedder CI job has the cache plus full TypeScript budget"
  else
    fail "default-embedder CI job must allow 60 minutes"
  fi
  if grep -q 'actions/setup-node@48b55a011bda9f5d6aeb4c2d9c7362e8dae4041e' <<<"$default_embedder_block" && \
    grep -qE '^[[:space:]]*node-version: "26\.13\.1"[[:space:]]*$' <<<"$default_embedder_block"; then
    pass "default-embedder CI job pins Node 26.13.1"
  else
    fail "default-embedder CI job must set up pinned Node 26.13.1"
  fi
  if grep -qE '^[[:space:]]*run: cd src/ts && npm ci[[:space:]]*$' <<<"$default_embedder_block"; then
    pass "default-embedder CI job installs the locked TypeScript dependencies"
  else
    fail "default-embedder CI job must run npm ci in src/ts"
  fi
  if grep -q 'fathomdb.linux-test-artifacts/v1' <<<"$default_embedder_block" \
    && grep -qF 'actions/download-artifact@3e5f45b2cfb9172054b4087a40e8e0b5a5461e7c' <<<"$default_embedder_block" \
    && ! grep -qF 'npm run build:native:debug' <<<"$default_embedder_block"; then
    pass "default-embedder CI job reuses the verified prebuilt debug N-API binding"
  else
    fail "default-embedder CI job must reuse and verify the prebuilt debug N-API artifact without rebuilding"
  fi
  if grep -qE '^[[:space:]]*run: cd src/ts && npm exec -- tsc -p tsconfig.json[[:space:]]*$' <<<"$default_embedder_block"; then
    pass "default-embedder CI job emits the TypeScript test files"
  else
    fail "default-embedder CI job must emit TypeScript tests with tsc"
  fi

  expected_emitted_files=(
    dist/tests/embed-batch-cls.test.js
    dist/tests/embedder-event-narrowing.test.js
    dist/tests/functional-embed.test.js
    dist/tests/release-surface.test.js
    dist/tests/slice20c-flush-barrier.test.js
    dist/tests/slice40-wp40d.test.js
    dist/tests/tc67-unsupported-vector-kind-report.test.js
    dist/tests/use-default-embedder.test.js
  )
  mapfile -t actual_emitted_files < <(grep -oE 'dist/tests/[[:alnum:]_.-]+\.test\.js' <<<"$default_embedder_block" | sort -u)
  if [ "${actual_emitted_files[*]}" = "${expected_emitted_files[*]}" ]; then
    pass "default-embedder CI job runs exactly the eight audited emitted TypeScript files"
  else
    fail "dedicated emitted TypeScript files drifted: expected [${expected_emitted_files[*]}], got [${actual_emitted_files[*]}]"
  fi
  if grep -qE 'xargs -r -n1 -P 2 env RELEASE_SURFACE_TESTS=1 node --test' <<<"$default_embedder_block" \
    && grep -qE 'RELEASE_SURFACE_TESTS=1[[:space:]]+node[[:space:]]+--test dist/tests/release-surface\.test\.js' <<<"$default_embedder_block"; then
    pass "default-embedder CI job bounds BGE Node suites (-P 2) and isolates release-surface.test.js sequentially"
  else
    fail "default-embedder CI job must bound BGE Node suites (-P 2) and run release-surface.test.js sequentially"
  fi
  if grep -qE '(^|[[:space:]])npm[[:space:]]+test([[:space:]]|$)' <<<"$default_embedder_block"; then
    fail "dedicated default-embedder job must not rerun the full npm test suite"
  else
    pass "default-embedder CI job does not rerun the generic full npm test suite"
  fi
  if grep -qE 'FATHOMDB_SKIP_NETWORK_TESTS=1[[:space:]]+(npm|bash)' <<<"$default_embedder_block"; then
    fail "dedicated default-embedder test command must not force network tests to skip"
  else
    pass "dedicated default-embedder test inherits only the warm-cache failure gate"
  fi

  warm_line="$(first_match_line_no 'Warm BGE embedder cache' "$default_embedder_block")"
  stage_napi_line="$(first_match_line_no 'Verify prebuilt debug N-API artifact and stage into src/ts' "$default_embedder_block")"
  npm_ci_line="$(first_match_line_no 'npm ci' "$default_embedder_block")"
  tsc_line="$(first_match_line_no 'npm exec -- tsc -p tsconfig.json' "$default_embedder_block")"
  bge_line="$(first_match_line_no 'xargs -r -n1 -P 2 env RELEASE_SURFACE_TESTS=1 node --test' "$default_embedder_block")"
  release_surface_line="$(first_match_line_no 'RELEASE_SURFACE_TESTS=1 node --test dist/tests/release-surface.test.js' "$default_embedder_block")"
  if [ -n "$warm_line" ] && [ -n "$stage_napi_line" ] && [ -n "$npm_ci_line" ] && \
    [ -n "$tsc_line" ] && [ -n "$bge_line" ] && [ -n "$release_surface_line" ] && \
    [ "$warm_line" -lt "$stage_napi_line" ] && [ "$stage_napi_line" -lt "$npm_ci_line" ] && \
    [ "$npm_ci_line" -lt "$tsc_line" ] && [ "$tsc_line" -lt "$bge_line" ] && [ "$bge_line" -lt "$release_surface_line" ]; then
    pass "cache warm precedes N-API verification/staging, npm ci, tsc, bounded BGE run, and isolated release-surface run"
  else
    fail "default-embedder ordering must be warm cache -> stage N-API -> npm ci -> tsc -> bounded BGE -> sequential release-surface"
  fi
fi

if [ "$FAILED" -gt 0 ]; then
  printf '\n%d test(s) failed\n' "$FAILED" >&2
  exit 1
fi
printf '\nTypeScript cache-coverage split test passed\n'
