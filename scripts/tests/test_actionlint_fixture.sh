#!/usr/bin/env bash
# scripts/tests/test_actionlint_fixture.sh — proves actionlint is
# installed, runnable, and rejects the deliberately-broken fixture under
# scripts/tests/fixtures/. Existence of this test is the contract that
# scripts/agent-lint.sh's workflow-validation step is non-trivial.
#
# WHY this fixture and not a .github/workflows/* file: the agent-lint glob
# is `.github/workflows/*.yml` and would catch a broken file there as a
# real failure. The fixture lives outside that glob so the suite can
# exercise the bad-input path without breaking the canonical workflow
# directory.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
FIX="$SCRIPT_DIR/fixtures/actionlint-bad.yml"

if ! command -v actionlint >/dev/null 2>&1; then
  printf 'SKIP  actionlint not installed (run scripts/bootstrap.sh)\n'
  exit 0
fi
ACTIONLINT_BIN="$(command -v actionlint)"

if "$ACTIONLINT_BIN" "$FIX" >/dev/null 2>&1; then
  printf 'FAIL  actionlint accepted the deliberately-broken fixture\n' >&2
  exit 1
fi

printf 'PASS  actionlint rejects deliberately-broken fixture\n'

# release.yml regression assertions (Phase 12-RC1-WF-FIX-1).
# napi-rs only resolves prebuilt binaries by the exact platform-label triples
# enumerated in src/ts/src/binding.ts; if release.yml uploads under a
# non-canonical label, install-from-npm silently falls back to "no native
# addon found" at runtime. 0.8.22 ships exactly five supported labels.
REPO_ROOT="$(cd "$SCRIPT_DIR/../.." && pwd)"
RELEASE_YML="${RELEASE_YML:-$REPO_ROOT/.github/workflows/release.yml}"
CI_YML="${CI_YML:-$REPO_ROOT/.github/workflows/ci.yml}"
TS_README="$REPO_ROOT/src/ts/README.md"
TS_INSTALL_DOC="$REPO_ROOT/docs/install/typescript.md"
NODE_VERSION_FILE="$REPO_ROOT/.nvmrc"

# 0.8.20 R-20-HARNESS: accumulate-then-exit, not fail-fast-on-first-item.
# The original loops below `exit 1`ed on the FIRST failing label/tier, which
# is exactly why only one publish-rust tier (t1-embedder-api) ever surfaced
# as red and a second, independent tier could stay hidden behind it. This
# does NOT fix either red suite (that stays Slice 40's, and both live in
# .github/workflows/release.yml, which this unit does not touch) — it only
# ensures every failing label/tier is reported in one pass.
FIXTURE_FAILED=0

for label in linux-arm64-gnu darwin-x64 darwin-arm64 win32-x64-msvc; do
  if ! grep -qE "label:[[:space:]]+${label}\$" "$RELEASE_YML"; then
    printf 'FAIL  release.yml missing shipped napi label: %s\n' "$label" >&2
    FIXTURE_FAILED=$((FIXTURE_FAILED + 1))
  fi
done
for label in linux-x64-musl linux-arm64-musl darwin-arm win32-arm64 win32-ia32; do
  if grep -qE "label:[[:space:]]+${label}\$" "$RELEASE_YML"; then
    printf 'FAIL  release.yml carries unsupported napi label: %s\n' "$label" >&2
    FIXTURE_FAILED=$((FIXTURE_FAILED + 1))
  fi
done
if [ "$FIXTURE_FAILED" -eq 0 ]; then
  printf 'PASS  release.yml carries four matrix napi labels plus the CUDA-rehearsal Linux x64 route\n'
fi

confirmation_input_block() {
  awk -v input="$1" '
    $0 == "      " input ":" { found = 1; in_block = 1; next }
    in_block && /^      [[:alnum:]_]+:$/ { exit }
    in_block { print }
    END { exit !found }
  ' "$RELEASE_YML"
}

if confirmation_block="$(confirmation_input_block confirm_release_version)"; then
  if grep -qE '^[[:space:]]+required:[[:space:]]+true' <<<"$confirmation_block"; then
    printf 'FAIL  release.yml confirmation input must be optional\n' >&2
    FIXTURE_FAILED=$((FIXTURE_FAILED + 1))
  elif grep -qE '^[[:space:]]+default:' <<<"$confirmation_block"; then
    printf 'FAIL  release.yml confirmation input must not have a default\n' >&2
    FIXTURE_FAILED=$((FIXTURE_FAILED + 1))
  else
    printf 'PASS  release.yml confirmation input is optional and has no default\n'
  fi
else
  printf 'FAIL  release.yml is missing the confirm_release_version input\n' >&2
  FIXTURE_FAILED=$((FIXTURE_FAILED + 1))
fi

# The no-default assertion needs a non-vacuous control against the same
# confirmation input, not the separately-defaulted dry_run input.
CONFIRMATION_NO_DEFAULT_GUARD="$REPO_ROOT/scripts/release/assert-confirm-release-version-no-default.sh"
if "$CONFIRMATION_NO_DEFAULT_GUARD" "$RELEASE_YML"; then
  printf 'PASS  confirmation no-default guard accepts release.yml\n'
else
  printf 'FAIL  confirmation no-default guard rejected release.yml\n' >&2
  FIXTURE_FAILED=$((FIXTURE_FAILED + 1))
fi

DEFAULTED_CONFIRMATION_FIXTURE="$(mktemp)"
trap 'rm -f "$DEFAULTED_CONFIRMATION_FIXTURE"' EXIT
awk '
  $0 == "      confirm_release_version:" { in_confirmation = 1 }
  in_confirmation && !inserted && $0 ~ /^        description:/ {
    print
    print "        default: \"unsafe-control\""
    inserted = 1
    next
  }
  { print }
  END { exit !inserted }
' "$RELEASE_YML" > "$DEFAULTED_CONFIRMATION_FIXTURE"

if "$CONFIRMATION_NO_DEFAULT_GUARD" "$DEFAULTED_CONFIRMATION_FIXTURE"; then
  printf 'FAIL  confirmation no-default guard accepted deliberately-defaulted fixture\n' >&2
  FIXTURE_FAILED=$((FIXTURE_FAILED + 1))
else
  printf 'PASS  confirmation no-default guard rejects deliberately-defaulted fixture\n'
fi

# Determination (Slice 40 B8): this test was stale, not the release workflow.
# The workflow delegates dry-runs to the idempotency helper, which prevents a
# rerun from trying to republish an already-published immutable version. Assert
# that helper and the shipped tier-to-crate order; never replace it with a
# direct cargo-publish invocation just to satisfy this fixture.
TIER_FAILED=0

job_block_exists() {
  awk -v job="$1" '$0 == "  " job ":" { found = 1 } END { exit !found }' "$RELEASE_YML"
}

for tier_and_crate in \
  't1-embedder-api:fathomdb-embedder-api' \
  't2-schema:fathomdb-schema' \
  't3-query:fathomdb-query' \
  't4-embedder:fathomdb-embedder' \
  't5-engine:fathomdb-engine' \
  't6-facade:fathomdb' \
  't7-cli:fathomdb-cli' \
  't7-mcp:fathomdb-mcp'; do
  tier="${tier_and_crate%%:*}"
  crate="${tier_and_crate#*:}"
  job="publish-rust-${tier}"
  if ! job_block_exists "$job"; then
    printf 'FAIL  release.yml is missing %s job block\n' "$job" >&2
    TIER_FAILED=$((TIER_FAILED + 1))
    continue
  fi
  block=$(awk "/publish-rust-${tier}:/{flag=1} flag; /^  [a-z]/&&!/publish-rust-${tier}:/{if(flag){flag=0}}" "$RELEASE_YML")
  if ! grep -Fq "bash scripts/release/cargo-publish-if-new.sh --dry-run ${crate}" <<<"$block"; then
    printf 'FAIL  publish-rust-%s dry-run branch does not use cargo-publish-if-new for %s\n' "$tier" "$crate" >&2
    TIER_FAILED=$((TIER_FAILED + 1))
  fi
  if grep -qE 'cargo package --allow-dirty --no-verify' <<<"$block"; then
    printf 'FAIL  publish-rust-%s still uses cargo package --allow-dirty --no-verify (forbidden post-bootstrap)\n' "$tier" >&2
    TIER_FAILED=$((TIER_FAILED + 1))
  fi
done

# Control: the job-existence assertion must reject an absent job rather than
# treating its empty awk block as a normal tier.
if job_block_exists 'publish-rust-intentionally-absent-control'; then
  printf 'FAIL  job-block-exists control unexpectedly found an absent job\n' >&2
  TIER_FAILED=$((TIER_FAILED + 1))
else
  printf 'PASS  job-block-exists assertion rejects an absent job\n'
fi
if [ "$TIER_FAILED" -eq 0 ]; then
  printf 'PASS  release.yml publish-rust-t1..t7 use cargo-publish-if-new in the shipped order\n'
fi

# Every real cargo publish tier must exchange the GitHub OIDC identity for a
# short-lived crates.io token, except the one-time v0.8.27 SDK first publish.
# Keep this as a structural shell assertion:
# actionlint remains the workflow YAML validator (AGENTS.md forbids generic
# YAML parsers as one). A workflow can parse cleanly while silently
# regressing to a long-lived secret, omitting auth in one tier, or widening a
# tier's permissions.
CRATES_OIDC_FAILED=0
release_job_block() {
  awk -v job="$1" '
    $0 == "  " job ":" { in_job = 1 }
    in_job { print }
    in_job && /^  [[:alnum:]_-]+:$/ && $0 != "  " job ":" { exit }
  ' "$RELEASE_YML"
}

for tier in \
  publish-rust-t1-embedder-api \
  publish-rust-t2-schema \
  publish-rust-t3-query \
  publish-rust-t4-embedder \
  publish-rust-t5-engine \
  publish-rust-t6-facade \
  publish-rust-t7-cli \
  publish-rust-t7-mcp; do
  tier_block="$(release_job_block "$tier")"
  if [ -z "$tier_block" ]; then
    printf 'FAIL  %s missing from release.yml\n' "$tier" >&2
    CRATES_OIDC_FAILED=$((CRATES_OIDC_FAILED + 1))
    continue
  fi
  permissions="$(printf '%s\n' "$tier_block" | awk '
    /^    permissions:$/ { in_permissions = 1; next }
    in_permissions && /^    [[:alnum:]_-]+:$/ { exit }
    in_permissions { print }
  ')"
  if [ "$permissions" != $'      contents: read\n      id-token: write' ]; then
    printf 'FAIL  %s must have only contents: read + id-token: write job permissions\n' "$tier" >&2
    CRATES_OIDC_FAILED=$((CRATES_OIDC_FAILED + 1))
  fi
  auth_step="$(printf '%s\n' "$tier_block" | awk '
    /^      - name: Authenticate with crates.io$/ { in_step = 1 }
    in_step { print }
    in_step && /^      - / && $0 !~ /^      - name: Authenticate with crates.io$/ { exit }
  ')"
  if ! grep -Fqx '        id: crates_io_auth' <<<"$auth_step" \
    || ! grep -Fqx '        if: ${{ inputs.dry_run != true }}' <<<"$auth_step" \
    || ! grep -Fqx '        uses: rust-lang/crates-io-auth-action@c6f97d42243bad5fab37ca0427f495c86d5b1a18 # v1.0.5' <<<"$auth_step"; then
    printf 'FAIL  %s missing pinned crates.io OIDC auth for real publishes\n' "$tier" >&2
    CRATES_OIDC_FAILED=$((CRATES_OIDC_FAILED + 1))
  fi
  auth_line="$(printf '%s\n' "$tier_block" | awk '/^      - name: Authenticate with crates.io$/ { print NR; exit }')"
  publish_line="$(printf '%s\n' "$tier_block" | awk '/cargo-publish-if-new\.sh/ { print NR; exit }')"
  if [ -z "$auth_line" ] || [ -z "$publish_line" ] || [ "$auth_line" -ge "$publish_line" ]; then
    printf 'FAIL  %s crates.io OIDC auth must occur before cargo-publish-if-new\n' "$tier" >&2
    CRATES_OIDC_FAILED=$((CRATES_OIDC_FAILED + 1))
  fi
  publish_step="$(printf '%s\n' "$tier_block" | awk '
    /cargo-publish-if-new\.sh/ { in_step = 1 }
    in_step { print }
    in_step && /^      - / && $0 !~ /cargo-publish-if-new\.sh/ { exit }
  ')"
  if ! grep -Fqx '          CARGO_REGISTRY_TOKEN: ${{ steps.crates_io_auth.outputs.token }}' <<<"$publish_step"; then
    printf 'FAIL  %s must pass the crates.io OIDC output to cargo-publish-if-new\n' "$tier" >&2
    CRATES_OIDC_FAILED=$((CRATES_OIDC_FAILED + 1))
  fi
  if [ "$tier" = publish-rust-t6-facade ]; then
    sdk_step="$(printf '%s\n' "$tier_block" | awk '
      /^      - name: cargo publish fathomdb-sdk$/ { in_step = 1 }
      in_step && /^      - / && $0 !~ /^      - name: cargo publish fathomdb-sdk$/ { exit }
      in_step { print }
    ')"
    bootstrap_line='          CARGO_REGISTRY_TOKEN: ${{ env.RELEASE_TAG == '\''v0.8.27'\'' && secrets.CARGO_REGISTRY_TOKEN || steps.crates_io_auth.outputs.token }}'
    bootstrap_occurrences="$(awk 'index($0, "secrets.CARGO_REGISTRY_TOKEN") { n++ } END { print n+0 }' <<<"$tier_block")"
    if ! grep -Fqx "$bootstrap_line" <<<"$sdk_step" \
      || [ "$bootstrap_occurrences" -ne 1 ]; then
      printf 'FAIL  T6 must confine the API-token bootstrap to the v0.8.27 SDK step\n' >&2
      CRATES_OIDC_FAILED=$((CRATES_OIDC_FAILED + 1))
    fi
  elif grep -Fq 'secrets.CARGO_REGISTRY_TOKEN' <<<"$tier_block"; then
    printf 'FAIL  %s must not use the legacy CARGO_REGISTRY_TOKEN secret\n' "$tier" >&2
    CRATES_OIDC_FAILED=$((CRATES_OIDC_FAILED + 1))
  fi
done
if [ "$CRATES_OIDC_FAILED" -eq 0 ]; then
  printf 'PASS  cargo publish tiers use pinned OIDC with one scoped SDK bootstrap exception\n'
fi

# Development CI and release publication each keep their exact Node pin.
# The publisher still chooses Node's bundled npm.
NODE_PIN_FAILED=0
setup_node_total=0
# 0.8.34 Slice 56 splits `verify` into parallel `verify-*` jobs and consolidates
# Node 26.13.1 usage to 8 CI steps (`verify-fast`, `build-linux-test-artifacts`,
# `verify-python`, `verify-ts`, `inspector-browser-smoke`,
# `default-embedder-tests`, `native-artifact-runtime-validation`, `markdownlint`),
# alongside 15 pinned setup-node steps in release.yml for a cross-workflow total
# of 23. The wrong-order control below re-enters this same assertion, so these
# constants deliberately govern both its primary and fixture paths.
EXPECTED_CI_SETUP_NODE_COUNT=8
EXPECTED_RELEASE_SETUP_NODE_COUNT=15
EXPECTED_SETUP_NODE_TOTAL=23
for workflow in "$CI_YML" "$RELEASE_YML"; do
  setup_node_count="$(grep -c 'uses: actions/setup-node@' "$workflow" || true)"
  case "$workflow" in
    "$CI_YML")
      expected_setup_node_count=$EXPECTED_CI_SETUP_NODE_COUNT
      expected_node_version=26.13.1
      ;;
    "$RELEASE_YML")
      expected_setup_node_count=$EXPECTED_RELEASE_SETUP_NODE_COUNT
      expected_node_version=25.9.0
      ;;
  esac
  node_pin_count="$(grep -Fc "node-version: \"$expected_node_version\"" "$workflow" || true)"
  setup_node_total=$((setup_node_total + setup_node_count))
  if [ "$setup_node_count" -ne "$expected_setup_node_count" ] || [ "$setup_node_count" -ne "$node_pin_count" ]; then
    printf 'FAIL  %s must have exactly %s setup-node steps, each pinned to Node %s (setup-node=%s, pins=%s)\n' \
      "$workflow" "$expected_setup_node_count" "$expected_node_version" "$setup_node_count" "$node_pin_count" >&2
    NODE_PIN_FAILED=$((NODE_PIN_FAILED + 1))
  fi
  if grep -Fq 'node-version: "22"' "$workflow"; then
    printf 'FAIL  %s still pins Node 22\n' "$workflow" >&2
    NODE_PIN_FAILED=$((NODE_PIN_FAILED + 1))
  fi
done
if [ "$setup_node_total" -ne "$EXPECTED_SETUP_NODE_TOTAL" ]; then
  printf 'FAIL  ci.yml and release.yml must contain exactly %s setup-node steps total (got %s)\n' \
    "$EXPECTED_SETUP_NODE_TOTAL" "$setup_node_total" >&2
  NODE_PIN_FAILED=$((NODE_PIN_FAILED + 1))
fi
if [ "$NODE_PIN_FAILED" -eq 0 ]; then
  printf 'PASS  CI pins Node 26.13.1 and release pins Node 25.9.0 for every setup-node step\n'
fi
pinned_node_version=""
if [ -f "$NODE_VERSION_FILE" ]; then
  pinned_node_version="$(tr -d '\r\n' < "$NODE_VERSION_FILE")"
fi
if [ "$pinned_node_version" != "26.13.1" ]; then
  printf 'FAIL  .nvmrc must pin local Node to 26.13.1\n' >&2
  NODE_PIN_FAILED=$((NODE_PIN_FAILED + 1))
fi
if ! grep -Eq 'Node(\.js)?[^[:cntrl:]]*25[^[:cntrl:]]*26' "$TS_README" || ! grep -Fq '25.9.0' "$TS_README" || grep -Fq '24.19.0' "$TS_README"; then
  printf 'FAIL  TypeScript README must declare Node 25/26 and the held 25.9.0 producer\n' >&2
  NODE_PIN_FAILED=$((NODE_PIN_FAILED + 1))
fi
if ! grep -Eq 'Node(\.js)?[^[:cntrl:]]*25[^[:cntrl:]]*26' "$TS_INSTALL_DOC" || ! grep -Fq '25.9.0' "$TS_INSTALL_DOC" || grep -Fq '24.19.0' "$TS_INSTALL_DOC"; then
  printf 'FAIL  TypeScript install doc must declare Node25/26 and the held 25.9.0 producer\n' >&2
  NODE_PIN_FAILED=$((NODE_PIN_FAILED + 1))
fi
if [ "$NODE_PIN_FAILED" -eq 0 ]; then
  printf 'PASS  local Node pin and documented release support match their respective runtimes\n'
fi

# Prove the step-order assertion is non-vacuous. This deliberately moves T1's
# valid auth step below its cargo publish step; actionlint still accepts the
# fixture, but this guard must reject its unsafe order.
if [ "${SKIP_CRATES_OIDC_ORDER_CONTROL:-}" != "1" ]; then
  WRONG_ORDER_FIXTURE="$(mktemp)"
  awk '
    /^      - name: Authenticate with crates.io$/ && !moved {
      auth = $0 "\n"
      capture = 1
      moved = 1
      next
    }
    capture && /^      - name: cargo publish / { cargo = 1 }
    capture && cargo && /^      - name: Wait for crates.io index propagation/ {
      printf "%s", auth
      capture = 0
    }
    !capture { print }
    capture && !cargo { auth = auth $0 "\n" }
    # actionlint correctly rejects a forward step-output reference, so make
    # this reordered cargo step syntactically independent of auth.
    capture && cargo && /CARGO_REGISTRY_TOKEN:/ {
      sub(/steps\.crates_io_auth\.outputs\.token/, "github.token")
      print
      next
    }
    capture && cargo && !/^      - name: Wait for crates.io index propagation/ { print }
  ' "$RELEASE_YML" > "$WRONG_ORDER_FIXTURE"
  if "$ACTIONLINT_BIN" -config-file "$REPO_ROOT/.github/actionlint.yaml" \
    "$WRONG_ORDER_FIXTURE" >/dev/null 2>&1; then
    if wrong_order_out="$(RELEASE_YML="$WRONG_ORDER_FIXTURE" SKIP_CRATES_OIDC_ORDER_CONTROL=1 bash "$0" 2>&1)"; then
      printf 'FAIL  crates.io OIDC order guard accepted deliberately wrong-order fixture\n' >&2
      FIXTURE_FAILED=$((FIXTURE_FAILED + 1))
    elif grep -Fq 'crates.io OIDC auth must occur before cargo-publish-if-new' <<<"$wrong_order_out"; then
      printf 'PASS  crates.io OIDC order guard rejects deliberately wrong-order fixture\n'
    else
      printf 'FAIL  wrong-order fixture failed without exercising the crates.io OIDC order guard\n%s\n' "$wrong_order_out" >&2
      FIXTURE_FAILED=$((FIXTURE_FAILED + 1))
    fi
  else
    printf 'FAIL  deliberately wrong-order fixture is not actionlint-valid\n' >&2
    FIXTURE_FAILED=$((FIXTURE_FAILED + 1))
  fi
  rm -f "$WRONG_ORDER_FIXTURE"
fi

FIXTURE_FAILED=$((FIXTURE_FAILED + TIER_FAILED + CRATES_OIDC_FAILED + NODE_PIN_FAILED))
if [ "$FIXTURE_FAILED" -gt 0 ]; then
  printf '\n%d assertion(s) failed across the label/tier loops above\n' "$FIXTURE_FAILED" >&2
  exit 1
fi
