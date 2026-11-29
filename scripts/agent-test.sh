#!/usr/bin/env bash
# Run unit tests across language surfaces.
#
# COLLECT-ALL-THEN-REPORT (0.8.20 R-20-HARNESS, "Slice 39.5"): this script
# runs EVERY registered suite regardless of individual failures, then prints
# a summary and exits non-zero iff any suite failed. See
# scripts/lib/agent-suite-run.sh for the recording wrapper and its header
# for why it is a separate file from scripts/lib/agent-output.sh (run_capped
# itself is unchanged and still fail-fast for its four other callers).
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=lib/agent-output.sh
. "$SCRIPT_DIR/lib/agent-output.sh"
# shellcheck source=lib/agent-suite-run.sh
. "$SCRIPT_DIR/lib/agent-suite-run.sh"
# shellcheck source=lib/agent-python-env.sh
. "$SCRIPT_DIR/lib/agent-python-env.sh"
cd_repo_root
use_checkout_venv_python_path "$PWD"

# ---------------------------------------------------------------------------
# Arg parsing — BEFORE anything runs. The stable tier interface is
# --tier=fast|heavy|all, with all as the ordinary local default. The explicit
# exclusion flag remains a demonstration-only tool; it cannot combine with a
# CI tier because a tier result with exclusions is not a gate result.
# ---------------------------------------------------------------------------
usage() {
  cat >&2 <<'USAGE'
Usage: agent-test.sh [--tier=fast|heavy|all] [--exclude-suite=LABEL ...]

  --tier=fast|heavy|all  Run the requested mechanically-total suite tier.
                         Defaults to all, which runs every registered suite.

  --exclude-suite=LABEL   Exclude the suite registered under LABEL from this
                          run. Repeatable. A demonstration/debugging flag
                          only, NEVER read from an environment variable and
                          NEVER a default — every ordinary run executes
                          every registered suite.

No positional arguments are accepted.
USAGE
}

agent_test_tier="all"
_exclude_args=()
_seen_tier=0
for _arg in "$@"; do
  case "$_arg" in
    --tier=*)
      _val="${_arg#--tier=}"
      if [ "$_seen_tier" -ne 0 ] || { [ "$_val" != "fast" ] && [ "$_val" != "heavy" ] && [ "$_val" != "all" ]; }; then
        usage
        exit 2
      fi
      agent_test_tier="$_val"
      _seen_tier=1
      ;;
    --exclude-suite=*)
      _val="${_arg#--exclude-suite=}"
      if [ -z "$_val" ]; then
        usage
        exit 2
      fi
      _exclude_args+=("$_val")
      ;;
    *)
      usage
      exit 2
      ;;
  esac
done
unset _arg _val _seen_tier

for _label in "${_exclude_args[@]:-}"; do
  [ -z "$_label" ] && continue
  exclude_suite "$_label"
done
unset _label

if [ "${#_exclude_args[@]}" -gt 0 ]; then
  if [ "$agent_test_tier" != "all" ]; then
    printf 'agent-test.sh: --exclude-suite cannot combine with --tier=%s\n' "$agent_test_tier" >&2
    exit 2
  fi
  printf '=== EXCLUDED SUITES: %s ===\n' "${_exclude_args[*]}"
  printf 'EXCLUDED suites were NOT run -- this exit code is NOT a full-tree result.\n'
fi

run_tier_suite() {
  local registration_tier="$1" label="$2"
  shift 2
  case "$registration_tier" in
    fast|heavy) ;;
    *)
      printf 'agent-test.sh: invalid tier registration %s for %s\n' "$registration_tier" "$label" >&2
      exit 2
      ;;
  esac
  if [ "$agent_test_tier" = "all" ] || [ "$agent_test_tier" = "$registration_tier" ]; then
    run_suite "$label" "$@"
  fi
}

run_tier_maybe_suite() {
  local registration_tier="$1" label="$2" skip_reason="$3"
  shift 3
  case "$registration_tier" in
    fast|heavy) ;;
    *)
      printf 'agent-test.sh: invalid tier registration %s for %s\n' "$registration_tier" "$label" >&2
      exit 2
      ;;
  esac
  if [ "$agent_test_tier" = "all" ] || [ "$agent_test_tier" = "$registration_tier" ]; then
    if [ -n "$skip_reason" ]; then
      skip_suite "$label" "$skip_reason"
    elif [ "$#" -gt 0 ]; then
      run_suite "$label" "$@"
    else
      printf 'agent-test.sh: missing command for %s\n' "$label" >&2
      exit 2
    fi
  fi
}

# Scripts (bash): set-version.sh two-axis enforcement.
run_tier_suite fast test-set-version bash scripts/tests/test_set_version.sh
run_tier_suite fast test-scale-ac013-matrix bash scripts/tests/test_scale_ac013_matrix.sh

# Scripts (bash): release-cut fields deliberately outside set-version.sh.
run_tier_suite fast test-release-version-surfaces bash scripts/tests/test_release_version_surfaces.sh
run_tier_suite fast test-platform-capabilities bash scripts/tests/test_platform_capabilities.sh
run_tier_suite fast test-gcp-cuda-lab bash scripts/tests/test_gcp_cuda_lab.sh
run_tier_suite fast test-gcp-lab-remote-driver bash scripts/tests/test_gcp_lab_remote_driver.sh
run_tier_suite fast test-sqlite-dependency-contract bash scripts/tests/test_sqlite_dependency_contract.sh
run_tier_suite fast test-public-doc-truth bash scripts/tests/test_public_doc_truth.sh
run_tier_suite fast test-slice100-checkpoint-operator python3 -m unittest discover \
  -s tests/slice100-checkpoint -p 'test_*.py'
# P-only campaign control uses Linux /proc observations and flock; other
# platforms retain an explicit unsupported-tool disposition, not Linux proof.
slice30_measurement_platform_reason=""
slice30_measurement_host_os="$(uname -s)"
if [ "$slice30_measurement_host_os" != "Linux" ]; then
  slice30_measurement_platform_reason="Slice30 P measurement controller is Linux-only"
fi
run_tier_maybe_suite fast test-slice30-measurement-tools "$slice30_measurement_platform_reason" \
  python3 -m unittest discover -s tests/slice30-measurements -v
agent_remeasure_platform_reason=""
if [ "$slice30_measurement_host_os" != "Linux" ]; then
  agent_remeasure_platform_reason="Agent remeasure controller uses Linux process groups"
fi
run_tier_maybe_suite fast test-agent-remeasure "$agent_remeasure_platform_reason" \
  python3 -m unittest discover -s tests/agent-remeasure/tests -p 'test_*.py'
run_tier_suite fast test-test-targets python3 scripts/tests/test_test_targets.py
run_tier_suite fast check-test-target-coverage python3 scripts/check-test-target-coverage.py
run_tier_suite fast test-napi-build-hermetic python3 scripts/tests/test_napi_build_hermetic.py
run_tier_suite fast test-python-artifact-gate-contract python3 scripts/tests/test_python_artifact_gate_contract.py
run_tier_suite fast test-check-architecture-authority bash scripts/tests/test_check_architecture_authority.sh
run_tier_suite fast test-check-design-lifecycle bash scripts/tests/test_check_design_lifecycle.sh
run_tier_suite fast test-check-dev-hygiene bash scripts/tests/test_check_dev_hygiene.sh
run_tier_suite fast test-slice70-embedding-docs-contract bash scripts/tests/test_slice70_embedding_docs_contract.sh
run_tier_suite fast test-ac036-ptrace-blocker bash scripts/tests/test_ac036_ptrace_blocker.sh
run_tier_suite fast test-security-timeouts bash scripts/tests/test_security_timeouts.sh
run_tier_suite fast test-security-cycle-target-dir bash scripts/tests/test_security_cycle_target_dir.sh
run_tier_suite fast test-agent-verify-markdown-scope bash scripts/tests/test_agent_verify_markdown_scope.sh

# The partition gate itself is intentionally early: if a registration is
# unassigned, there is no point spending time on the rest of the fast tier.
run_tier_suite fast test-agent-test-tiers bash scripts/tests/test_agent_test_tiers.sh

# Scripts (bash): 0.8.20 R-20-HARNESS ("Slice 39.5", no ladder slot) —
# recurrence guard for the collect-all conversion of THIS script: proves
# run_suite/skip_suite record all four states (PASS/FAIL/SKIP/EXCL), a crash
# is FAIL never skipped, the summary names every failure, run_capped's
# return contract is untouched, agent-suite-run.sh is sourced by no other
# script, and the arg-parse usage errors above exit 2 before any suite
# runs. RED-first fixtures + real-entry-point arg-parse arms; nothing here
# writes into this checkout, and no full agent-test.sh run is ever driven
# to completion by this suite.
run_tier_suite fast test-agent-test-collect-all bash scripts/tests/test_agent_test_collect_all.sh

# Scripts (bash): release-time preflight (tag/--check-files/CHANGELOG/metadata).
run_tier_suite fast test-verify-release-gates bash scripts/tests/test_verify_release_gates.sh
run_tier_suite fast test-extract-changelog-section bash scripts/tests/test_extract_changelog_section.sh
run_tier_suite fast test-check-tag-cuda-route bash scripts/tests/test_check_tag_cuda_route.sh
run_tier_suite fast test-configure-tag-cuda-route bash scripts/tests/test_configure_tag_cuda_route.sh
run_tier_suite fast test-check-tegra-pages-route bash scripts/tests/test_check_tegra_pages_route.sh
run_tier_suite fast test-materialize-release-baseline bash scripts/tests/test_materialize_release_baseline.sh
run_tier_suite fast test-verify-release-python-wheel bash scripts/tests/test_verify_release_python_wheel.sh
run_tier_suite fast test-slice50-hook-inventory python3 scripts/tests/test_slice50_hook_inventory.py
run_tier_suite fast test-wait-for-registry-visibility python3 scripts/tests/test_wait_for_registry_visibility.py
run_tier_suite fast test-native-artifact-receipts python3 scripts/tests/test_native_artifact_receipts.py
run_tier_suite fast test-slice50-evidence-matrix python3 scripts/tests/test_slice50_evidence_matrix.py
run_tier_suite fast test-dependency-policy bash scripts/tests/test_check_dependency_policy.sh
run_tier_suite fast test-module-boundary-gate bash scripts/tests/test_module_boundary_gate.sh
run_tier_suite heavy test-slice140-test-seam-boundary python3 scripts/tests/test_slice140_test_seam_boundary.py

# Exact Rust, npm, actionlint, and dispatch-tag alignment between local
# prework and the release workflow.
run_tier_suite fast test-runtime-release-alignment bash scripts/tests/test_runtime_release_alignment.sh
run_tier_suite fast test-cuda-package-rehearsal bash scripts/tests/test_cuda_package_rehearsal.sh
run_tier_suite fast test-cuda-reranker-producer-contract bash scripts/tests/test_cuda_reranker_producer_contract.sh
run_tier_suite fast test-cuda-reranker-forced-harness python3 scripts/tests/test_cuda_reranker_forced_harness.py
run_tier_suite fast test-cuda-cpu-nonuse python3 -m unittest discover -s scripts/tests -p "test_cuda_cpu_nonuse*.py"

# Scripts (bash): offline fake-Cargo coverage for every release Rust tier. The
# helper executes Cargo dry-runs for the three leaf crates and explicitly skips
# the four dependent crates whose sibling registry dependencies cannot resolve
# until real preceding tiers publish.
run_tier_suite fast test-cargo-publish-if-new bash scripts/tests/test_cargo_publish_if_new.sh

# Scripts (bash): 0.8.20 Slice 39 (R-20-DOC) — the license type + license-
# SHIPPING gate (scripts/check-license-consistency.sh). Closes an 0.8.x-long
# silent drift: the repo-root LICENSE said MIT, all four publishable manifests
# said Apache-2.0, and NO artifact carried a license file at all — measured with
# `cargo package --list` and `npm pack --dry-run`. crates.io versions are
# IMMUTABLE, so tagging that would have been unfixable rather than merely wrong.
# RED-first fixtures under mktemp -d plus two real-repo regression arms; no real
# manifest, LICENSE or lockfile is ever written.
#
# ⚠ HISTORICAL NOTE — why this entry sits here, not at the end of the
# `scripts/` block. Before 0.8.20 R-20-HARNESS, this file ran under
# `set -euo pipefail` with BARE `run_capped` calls and aborted at the FIRST
# failing suite. `test-check-governed-surface-pin` (below) FAILS on the tree
# as of 0.8.20 Slice 39 — its pin's `git_blob_sha1` provenance claim is
# stale — so everything registered after it was UNREACHABLE and would have
# been a vacuous pass; this entry had to sit ahead of that abort point to
# ever run at all.
#
# That abort is GONE: every suite now runs through `run_suite`
# (scripts/lib/agent-suite-run.sh), which records each outcome and always
# returns 0, so `set -e` can no longer stop the run partway through — a
# failing test-check-governed-surface-pin no longer hides anything
# downstream (test-agent-test-collect-all, right above, proves this: it is
# registered after several suites and asserts it actually ran). Registration
# order is therefore now about REPORT READABILITY (grouping related suites,
# reading top-to-bottom in the summary), not REACHABILITY. This entry is
# left in its historical position rather than moved, since moving it is not
# required by anything and the note above records why it was here.
#
# CI wiring (.github/) is Slice 40's exclusive territory this release and has
# been handed to it explicitly.
run_tier_suite fast test-check-license-consistency bash scripts/tests/test_check_license_consistency.sh

# Scripts (bash): TC-RUBRIC-5 landing guard — preflight.sh --landing must HARD-fail
# in the primary checkout and pass in a linked worktree. Builds its own throwaway
# repo + worktree under mktemp -d; never git-writes into this checkout.
run_tier_suite fast test-preflight-landing bash scripts/tests/test_preflight_landing.sh
run_tier_suite fast test-preflight-release-state python3 scripts/tests/test_preflight_release_state.py
run_tier_suite fast test-slice73-windows-napi-ci python3 scripts/tests/test_slice73_windows_napi_ci.py

# Scripts (bash): status-board-currency-enforcement items 2+3 — the shared
# scripts/check-board-currency.sh predicate plus its --landing wiring in
# preflight.sh. Builds its own throwaway repos + worktrees under mktemp -d;
# never git-writes into this checkout.
run_tier_suite fast test-check-board-currency bash scripts/tests/test_check_board_currency.sh

# Scripts (bash): DOC-HYGIENE-2 T1b — the shared scripts/check-ledgers.sh
# predicate (sidecar == max(seq); seq contiguous), its --landing wiring in
# preflight.sh, and a static assertion that its CI job is always-on. Fixture
# roots are plain dirs under mktemp -d (plus throwaway git repos for the
# preflight arms); no real .jsonl / .jsonl.seq is ever touched.
run_tier_suite fast test-check-ledgers bash scripts/tests/test_check_ledgers.sh

# Scripts (bash): DOC-HYGIENE-3 TC-88 — scripts/check-staged-ledger-sidecars.sh,
# the COMMIT-TIME half of the same invariant. check-ledgers.sh reads the WORKING
# TREE, which is consistent on the machine that stages a `.jsonl` without its
# `.seq` sidecar — only the COMMIT is torn, so both existing homes went green for
# the author and red for everyone downstream (41a81c17, 3e660f95). This gate
# reads the INDEX and reuses check-ledgers.sh --root over a materialised staged
# tree, so the two predicates cannot diverge. Fixtures are throwaway git repos
# under mktemp -d; no real ledger is ever touched.
run_tier_suite fast test-staged-ledger-sidecar bash scripts/tests/test_staged_ledger_sidecar.sh

# Scripts (bash): DOC-HYGIENE-2 T1e — the shared scripts/check-governed-surface-pin.sh
# predicate (content hash + member lists + counts + REQ-054 against
# scripts/governed-surface-pin.json), its --landing wiring in preflight.sh, and a
# static assertion that its CI job is always-on. Fixtures are COPIES of the
# allowlist under mktemp -d (plus throwaway git repos for the preflight arms);
# src/conformance/governed-surface-allowlist.json is never written.
run_tier_suite fast test-check-governed-surface-pin bash scripts/tests/test_check_governed_surface_pin.sh

# 0.8.26 Slice 55: the companion canonical-operation map must flatten exactly
# to the unchanged signed allowlist and reject one-sided removal/addition,
# misspelling, duplicate mapping, reserved-as-live, and incomplete-live
# mutations through the production predicate.
run_tier_suite fast test-check-sdk-surface-parity python3 scripts/tests/test_check_sdk_surface_parity.py

# 0.8.32 Slice 10 (R32-07): failure diagnostics across SDK parity, governed-
# surface pin, and module-boundary gates must name exact owner config/policy
# files while preserving existing diagnostic substrings.
run_tier_suite fast test-gate-diagnostics-0832 bash scripts/tests/test_gate_diagnostics_0832.sh

# 0.8.21 Slice 40: an offline GitHub-advisory snapshot and recorded
# no-override evidence make a root npm override fail the moment it becomes
# vulnerable, obsolete, or undocumented. The fixture includes the historical
# js-yaml@4.2.0 regression and malformed-input fail-closed arms.
run_tier_suite fast test-check-pinned-override-rot bash scripts/tests/test_check_pinned_override_rot.sh

# 0.8.28 Slice 31 (AC31-07): exactly one cudarc 0.19 in the graph, the
# registry fork crate cudarc-fathomdb, with no concrete CUDA version feature.
# Fixture arms run offline against directory-source stand-ins; the real-tree
# arm fills the registry cache with `cargo fetch --locked` first.
run_tier_suite fast test-check-single-cudarc bash scripts/tests/test_check_single_cudarc.sh

# 0.8.28 Slice 31 (AC31-14, D-16): the Linux-normal closure of cudarc-fathomdb
# must equal the set the cudarc fork recorded for this Cargo.lock
# (scripts/cudarc-fathomdb-lock-set.json). Hermetic arms use hand-minimal
# cargo metadata; the real-tree arm runs cargo metadata offline.
run_tier_suite fast test-check-cudarc-fathomdb-lock-set bash scripts/tests/test_check_cudarc_fathomdb_lock_set.sh

# 0.8.28 Slice 31 (R-CODE-4): the embedder's CUDA features pin cudarc-fathomdb
# exactly to the locked version (the Candle fork crates require it only as a
# caret requirement), and `embed-cuda`/`rerank-cuda` imply `tegra-pool` in
# every crate (design § 14.3, Q37). Both read cargo metadata offline.
run_tier_suite fast test-embedder-pins-cudarc-fathomdb bash scripts/tests/test_embedder_pins_cudarc_fathomdb.sh
run_tier_suite fast test-tegra-pool-implied-by-cuda-features bash scripts/tests/test_tegra_pool_implied_by_cuda_features.sh

# 0.8.28 Slice 31 (R-CODE-4): check-tegra-pool-registry-build.sh refuses full
# mode with exit 2, before any work, on a host that cannot run (b) and (c).
run_tier_suite fast test-check-tegra-pool-registry-build bash scripts/tests/test_check_tegra_pool_registry_build.sh

# 0.8.28 Slice 31 (T-CUDA-COMPAT C1, AC31-15): the PTX driver-floor checker
# (PTX ISA <= 8.5 for the 12.6 artifact's driver floor; .target equal to the
# contract compute capability). Fixture arms only; the real build output is
# checked on windchill3 (sm_75) and the Orin (sm_87).
run_tier_suite fast test-check-ptx-driver-floor bash scripts/tests/test_check_ptx_driver_floor.sh

# 0.8.28 Slice 31 (Q26): the cuBLAS/cuRAND symbols the embedder requires before
# building a CUDA device equal the sys functions cudarc's result layers call,
# and neither Candle nor FathomDB calls a sys function directly.
run_tier_suite fast test-check-cuda-required-symbols bash scripts/tests/test_check_cuda_required_symbols.sh

# 0.8.28 Slice 30 (R30-10): the CUDA pool study's environment variables and
# report lines stay out of tracked files outside dev/.
run_tier_suite fast test-pool-study-scaffolding-removed bash scripts/tests/test_pool_study_scaffolding_removed.sh

# 0.8.23 Slice 80.1 (AC80-1/AC80-2/R80-2): glibc-floor gate for the native
# .node/.abi3.so artifacts. objdump/readelf are stubbed in fixtures so the
# suite runs identically regardless of host architecture; fails closed when
# neither inspection tool is present.
# Slice 80.6 (D-80.6-5, AC80-26) adds the per-artifact-family contract arms:
# manylinux 2.28 (unchanged), tegra 2.35, the bare GLIBC_FLOOR still 2.28 for
# every pre-80.6 call site, and an undeclared family failing closed rather
# than resolving to an empty --floor. check-glibc-floor.sh itself is
# deliberately unchanged — it already takes an arbitrary --floor X.Y.
run_tier_suite fast test-check-glibc-floor bash scripts/tests/test_check_glibc_floor.sh

# 0.8.23 Slice 80.1 (AC80-9): docs/compatibility/index.md's glibc-floor claim
# must match scripts/release/glibc-floor-contract.sh, so the two cannot
# drift apart the way the pre-80.1 npm claim did.
# Slice 80.6 (AC80-26) restructures this gate: the doc now carries two
# per-family markered claims, and the pre-80.6 `grep -m1` shape would have
# checked only the first — letting a wrong Tegra floor pass silently. The
# suite's load-bearing case is a doc whose first claim is right and whose
# second is wrong; it passed the old gate with exit 0.
run_tier_suite fast test-check-glibc-floor-doc-truth bash scripts/tests/test_check_glibc_floor_doc_truth.sh

# Scripts (bash): R-20-H7 — the shared scripts/check-c1-conformance.sh predicate
# (contract content pin + clause-registry bijection + pinned counts + the 26
# CHECKABLE clause assertions against as-built code), its --landing wiring in
# preflight.sh, and a static assertion that its CI job is always-on. Fixtures are
# COPIES of the contract, of the pin and of the source root under mktemp -d (plus
# throwaway git repos for the preflight arms); neither the ratified contract nor
# the real src/ tree is ever written.
run_tier_suite fast test-check-c1-conformance bash scripts/tests/test_check_c1_conformance.sh

# Scripts (bash): TC-86 transcript hygiene — the ONE shared agent-state pattern
# (scripts/lib/agent-state-paths.sh), the capture-time filter folded into
# dev/agent-tools/codex-nostdin.sh, and the shared
# scripts/check-transcript-hygiene.sh predicate with both of its wirings
# (`preflight.sh --landing` and an always-on CI job). Guards against a codex §9
# transcript carrying another project's raw Claude Code session JSONL into this
# PUBLIC repo, which happened once (caught pre-land; reachability in history is
# ZERO). Dirty fixtures and throwaway repos live under mktemp -d; no real
# transcript under dev/plans/runs/** is ever written.
run_tier_suite fast test-check-transcript-hygiene bash scripts/tests/test_check_transcript_hygiene.sh

# Scripts (bash): agent-seat-hardening ASH-B — the PreToolUse write-path guard
# .claude/hooks/seat-path-guard.sh, which enforces dev/design/orchestration.md
# § 1.2 (coordinating seats must never write src/**, engine/** or test sources;
# the implementer seat must never be blocked). The hook ships UNWIRED and arm 16
# asserts that; wiring it is an HITL-gated Phase-2 act. Pure stdin->stdout
# function under test — the suite feeds synthetic PreToolUse payloads and never
# touches the filesystem beyond one mktemp -d fixture.
run_tier_suite fast test-seat-path-guard bash scripts/tests/test_seat_path_guard.sh

# Scripts (bash): sibling-package co-tagging assert (AC-052). Offline via
# python3 -m http.server fixture; never hits crates.io.
run_tier_suite fast test-assert-co-tagging bash scripts/tests/test_assert_co_tagging.sh

# Scripts (bash): Axis-E published-API drift guard (prevents the v0.8.9
# partial-publish — embedder-api surface moved without an Axis-E bump).
# Offline via a fixture http router; never hits crates.io.
run_tier_suite fast test-embedder-api-no-drift bash scripts/tests/test_verify_embedder_api_no_drift.sh

# Scripts (bash): structural shape of the post-publish smoke scripts.
# NOT integration — see test header for why behavior is exercised at tag
# time by the release workflow, not here.
run_tier_suite fast test-smoke-scripts bash scripts/tests/test_smoke_scripts.sh

# Scripts (bash): 0.8.18 Slice 20 (#11-full publish) — static release.yml scope
# assertions (matrix gated to x86_64-linux, tiered ordering, non-latest npm
# dist-tag). Pure python3+PyYAML parse; never runs the workflow.
run_tier_suite fast test-release-workflow-scope bash scripts/tests/test_release_workflow_scope.sh
run_tier_suite fast test-npm-promotion python3 scripts/tests/test_npm_promotion.py
run_tier_suite fast test-public-smoke-recovery python3 scripts/tests/test_public_smoke_recovery.py
run_tier_suite fast test-check-agents-md-paths python3 scripts/tests/test_check_agents_md_paths.py
run_tier_suite fast test-pypi-smoke-shell bash scripts/tests/test_pypi_smoke_shell.sh

# Fast mutation coverage for the manifest-derived release-ready native matrix.
# This standard-library checker guards matrix, package, smoke, and promotion
# drift without interpreting public documentation.
run_tier_suite fast test-release-contract-truth bash scripts/tests/test_release_contract_truth.sh

# Slice 0 (0.8.23): CPU CI checks the CUDA feature/build/preflight seam
# statically; the real build and smoke remain restricted to the release runner.
# Slice 80.4 added the compute-capability axis and Slice 80.6 (D-80.6-4,
# AC80-8) the rest of the per-target toolchain axis plus the host-native Tegra
# wheel wrapper. The x86_64 arms are unchanged in strength; the new arms reject
# a Tegra build that drops the measured cudart link path, selects the x86_64
# compute capability, hard-codes its glibc floor, or publishes anything
# (D-80.6-1), and reject a contract that splits the shared nvcc pin or
# re-points an x86_64 selector at the Tegra axis.
run_tier_suite fast test-cuda-release-contract bash scripts/tests/test_cuda_release_contract.sh
run_tier_suite fast test-tegra-wheel-linkage bash scripts/tests/test_tegra_wheel_linkage.sh
# The Jetson Tegra N-API wrapper fails closed off its pinned host and never
# publishes; its separately named platform package is never injected as an
# optional dependency (ADR-0.8.27-jetson-tegra-node-addon-distribution).
run_tier_suite fast test-tegra-napi-build-contract bash scripts/tests/test_tegra_napi_build_contract.sh
run_tier_suite fast test-slice130-build-modes bash scripts/tests/test_slice130_build_modes.sh
# The installed Tegra Node package smoke never reports a skipped, missing or
# CPU-fallback row as a pass; its verdict runs here against evidence fixtures.
run_tier_suite fast test-tegra-node-package-smoke bash scripts/tests/test_tegra_node_package_smoke.sh
# The driverless ARM64 import of the Tegra Node package refuses any host but a
# driverless non-Tegra AArch64 one; its verdict runs here against fixtures.
run_tier_suite fast test-tegra-node-driverless-smoke bash scripts/tests/test_tegra_node_driverless_smoke.sh
# The documented optionalDependency form for the Tegra Pages tarball installs
# on every host and is selected only on a confirmed Jetson; offline fixtures.
run_tier_suite fast test-tegra-node-optional-dependency-install bash scripts/tests/test_tegra_node_optional_dependency_install.sh
run_tier_suite fast test-cuda-unmerged-candidate-provenance bash scripts/tests/test_cuda_unmerged_candidate_provenance.sh
run_tier_suite fast test-cuda-preflight-witness bash scripts/tests/test_cuda_preflight_witness.sh

# 0.8.23 Slice 80.6.5: FATHOMDB_CANDIDATE_SHA lets cuda-preflight.sh resolve
# its candidate SHA without git, for the no-.git x86_64 CUDA transfer target
# (dev/design/0.8.23-aarch64-tegra.md § 7 "80.6.5"). Proves unset->git
# fallback, a valid 40-hex value used verbatim, and fail-closed rejection of
# empty/short/non-hex/uppercase/over-long values -- never a silent fallback.
run_tier_suite fast test-cuda-candidate-sha bash scripts/tests/test_cuda_candidate_sha.sh

# 0.8.23 Slice 80.5 (AC80-18): the Tegra GPU allocation witness verifier is
# fixture-driven, so its fail-closed arms — zero/negative/below-floor delta,
# ordinal and UUID correlation, every missing field — run on GPU-less CI
# against a record a real Jetson Orin produced.
run_tier_suite fast test-tegra-gpu-witness python3 scripts/tests/test_tegra_gpu_witness.py

# 0.8.23 Slice 50: Gitleaks staged-index and reachable-history guards must
# reject synthetic credentials without exposing them in diagnostics.
run_tier_suite fast test-gitleaks-guards bash scripts/tests/test_gitleaks_guards.sh
run_tier_suite fast test-gitleaks-history-classifier python3 scripts/tests/test_gitleaks_history_classifier.py
run_tier_suite fast test-gitleaks-history-environment bash scripts/tests/test_gitleaks_history_environment.sh

# 0.8.23 Slice 30 preparation: keep the warmed real-engine CI witness across
# Rust, Python, and TypeScript bindings.
run_tier_suite fast test-default-embedder-ci-contract bash scripts/tests/test_default_embedder_ci_contract.sh

# 0.8.23 Slice 60: retain the first-party Windows x64 cross-process SQLite
# WAL diagnosis job, its fail-closed cargo result, and its diagnostic artifact.
run_tier_suite fast test-windows-wal-diagnosis-ci-job bash scripts/tests/test_windows_wal_diagnosis_ci_job.sh

# Slice 65: retain the hosted Windows real-SQLite owned-vs-external WAL
# attribution controls and their redacted diagnostic artifact.
run_tier_suite fast test-windows-wal-attribution-ci-job bash scripts/tests/test_windows_wal_attribution_ci_job.sh

# 0.8.23 Slice 80: the real Tegra CUDA proof is a manual-only self-hosted
# runner route. This static mutation suite retains its exact runner identity,
# immutable candidate checkout, nonpublishing boundary, and package payload.
run_tier_suite fast test-jetson-tegra-cuda-evidence-ci-job bash scripts/tests/test_jetson_tegra_cuda_evidence_ci_job.sh
run_tier_suite fast test-jetson-tegra-label-oracle bash scripts/tests/test_jetson_tegra_label_oracle.sh
run_tier_suite fast test-stage-tegra-pages-payload bash scripts/tests/test_stage_tegra_pages_payload.sh
run_tier_suite fast test-tegra-pages-publisher-ci-job bash scripts/tests/test_tegra_pages_publisher_ci_job.sh
run_tier_suite fast test-tegra-publication-operator-path bash scripts/tests/test_tegra_publication_operator_path.sh
run_tier_suite fast test-tegra-pages-index bash scripts/tests/test_tegra_pages_index.sh
run_tier_suite fast test-pages-site bash scripts/tests/test_pages_site.sh
run_tier_suite fast test-generated-public-docs python3 scripts/tests/test_generated_public_docs.py
run_tier_suite fast test-pages-source-currency python3 scripts/tests/test_pages_source_currency.py
run_tier_suite fast test-tegra-pages-retention bash scripts/tests/test_tegra_pages_retention.sh
run_tier_suite fast test-tegra-pages-live-verification bash scripts/tests/test_tegra_pages_live_verification.sh
run_tier_suite fast test-tegra-pages-retention-live bash scripts/tests/test_tegra_pages_retention_live.sh
run_tier_suite fast test-tegra-pages-release-version bash scripts/tests/test_tegra_pages_release_version.sh

# Slice 15: each release-ready runner must consume its locally built wheel and
# matching N-API platform package before the later registry smoke gate.
run_tier_suite fast test-native-artifact-runtime-validation bash scripts/tests/test_native_artifact_runtime_validation.sh

# Slice 40 / seq-234: Linux x86_64 is the 0.8.20 native-artifact scope.
# Static assertions here complement actionlint's workflow syntax/schema check.
run_tier_suite fast test-linux-first-platform-scope bash scripts/tests/test_linux_first_platform_scope.sh
run_tier_suite fast test-linux-aarch64-release-artifacts bash scripts/tests/test_linux_aarch64_release_artifacts.sh

# Slice 40: the CI verify job must leave enough time for its clean bootstrap
# plus the same full agent-verify gate required locally.
run_tier_suite fast test-verify-ci-timeout-budget bash scripts/tests/test_verify_ci_timeout_budget.sh

# Slice 40: generic TypeScript prework skips only the seven network-gated arms;
# the warmed default-embedder CI job must own their complementary live and
# release-surface coverage.
run_tier_suite fast test-ts-cache-coverage-split bash scripts/tests/test_ts_cache_coverage_split.sh

# Scripts (bash): coordinated-publish resilience (R-REL-4b/4c) — REAL npm
# local-registry round-trip (publish -> query-no-op -> install -> loader) +
# crates.io SIMULATED (real crates registry infeasible in-harness). node-only.
run_tier_suite fast test-idempotent-republish bash scripts/tests/test_idempotent_republish.sh

# Scripts (bash): REAL PyPI round-trip (R-REL-4b) — genuine twine upload to a
# minimal local index -> query-sees-it -> re-run no-op. Self-provisions twine<6
# (twine 6 blocks --skip-existing on non-prod repos); SKIPS loudly if it cannot.
run_tier_suite fast test-pypi-publish-roundtrip bash scripts/tests/test_pypi_publish_roundtrip.sh

# Scripts (bash): Fix-1 publish-registry SAFETY — a staging/test run can never
# publish to prod (npm publish --registry $BASE; twine upload --repository-url).
run_tier_suite fast test-publish-registry-safety bash scripts/tests/test_publish_registry_safety.sh

# Scripts (bash): poll-for-resolvability guard that replaced the fixed 60s
# index-propagation sleep (R-REL-4c). Offline fixture http server.
run_tier_suite fast test-wait-for-crate-version bash scripts/tests/test_wait_for_crate_version.sh

# Scripts (bash): publish-time npm optionalDependencies injection (R-REL-4f) —
# napi per-platform split. Pure filesystem fixture; no registry.
run_tier_suite fast test-npm-inject-optional-deps bash scripts/tests/test_npm_inject_optional_deps.sh

# actionlint binary present + rejects deliberately-broken fixture.
run_tier_suite fast test-actionlint-fixture bash scripts/tests/test_actionlint_fixture.sh
run_tier_suite fast test-paths-filter-oracle bash scripts/tests/test_paths_filter_oracle.sh
run_tier_suite fast test-ci-proportional-routing python3 scripts/tests/test_ci_proportional_routing.py
run_tier_suite fast test-ci-skip-message-warning bash scripts/tests/test_ci_skip_message_warning.sh
run_tier_suite fast test-ci-long-job-efficiency bash scripts/tests/test_ci_long_job_efficiency.sh
run_tier_suite fast test-bootstrap-heavy bash scripts/tests/test_bootstrap_heavy.sh
run_tier_suite fast test-bootstrap-venv-ownership bash scripts/tests/test_bootstrap_ownership_order.sh venv
run_tier_suite fast test-bootstrap-module-ownership bash scripts/tests/test_bootstrap_ownership_order.sh modules
run_tier_suite fast test-owned-python-tools-only bash scripts/tests/test_setup_python_owned.sh tools-only
run_tier_suite fast test-owned-python-bootstrap bash scripts/tests/test_setup_python_owned.sh bootstrap
run_tier_suite fast test-owned-python-stale bash scripts/tests/test_setup_python_owned.sh stale
run_tier_suite fast test-owned-python-missing bash scripts/tests/test_setup_python_owned.sh missing
run_tier_suite fast test-owned-python-banner bash scripts/tests/test_setup_python_owned.sh banner
run_tier_suite fast test-owned-python-foreign bash scripts/tests/test_setup_python_owned.sh foreign
run_tier_suite fast test-owned-python-default bash scripts/tests/test_setup_python_owned.sh default
run_tier_suite fast test-owned-python-cuda bash scripts/tests/test_setup_python_owned.sh cuda
run_tier_suite fast test-owned-python-observer bash scripts/tests/test_setup_python_owned.sh observer
run_tier_suite fast test-owned-python-refusal bash scripts/tests/test_setup_python_owned.sh refusal

# Go-installed actionlint prefixes its exact version with `v`; bootstrap and
# agent-lint must normalize that conventional form without accepting drift.
run_tier_suite fast test-actionlint-go-install-version bash scripts/tests/test_actionlint_go_install_version.sh

# Local lint preflight must use CI's exact Ruff version rather than reporting a
# false green from an older environment. Fixture provides only a stale Ruff and
# asserts the wrapper fails before attempting any other lint leg.
run_tier_suite fast test-agent-lint-ruff-version bash scripts/tests/test_agent_lint_ruff_version.sh
run_tier_suite fast test-agent-lint-actionlint-version bash scripts/tests/test_agent_lint_actionlint_version.sh
run_tier_suite fast test-agent-typecheck-pyright-version bash scripts/tests/test_agent_typecheck_pyright_version.sh
run_tier_suite fast test-pyright-pin-consistency bash scripts/tests/test_pyright_pin_consistency.sh
run_tier_suite fast test-ci-run-hygiene bash scripts/tests/test_ci_run_hygiene.sh
run_tier_suite fast test-ci-run-hygiene-ci-env bash scripts/tests/test_ci_run_hygiene_ci_env.sh

# Shell lint (0.8.21 Slice 30). The version guard mirrors the ruff/actionlint
# ones; the gate suite is the red-first proof that agent-lint.sh rejects the
# masked-return and early-exiting-consumer shapes and that both ratchets can
# only shrink.
run_tier_suite fast test-agent-lint-shellcheck-version bash scripts/tests/test_agent_lint_shellcheck_version.sh
run_tier_suite fast test-agent-lint-shellcheck-gate bash scripts/tests/test_agent_lint_shellcheck_gate.sh
run_tier_suite fast test-install-shellcheck bash scripts/tests/test_install_shellcheck.sh

# 0.8.23 Slice 80.3: bootstrap.sh must create .venv with a real Python >=3.11
# interpreter (stdlib tomllib, needed by several gates below), not whatever
# too-old python3 the OS ships (3.10 on Ubuntu 22.04 / every Jetson).
run_tier_suite fast test-select-python-for-venv bash scripts/tests/test_select_python_for_venv.sh
run_tier_suite fast test-create-venv-with-selected-python bash scripts/tests/test_create_venv_with_selected_python.sh
run_tier_suite fast test-dev-environment-tools bash scripts/tests/test_dev_environment_tools.sh
run_tier_suite fast test-dev-environment-tools-contract bash scripts/tests/test_dev_environment_tools_contract.sh

# Shell lint in CI (0.8.21 Slice 35). Pins the `shell-lint` job's ALWAYS-ON shape
# (no if:/needs:), its minimal setup, that it GATES rather than advises, and the
# workflow concurrency group's `main` carve-out — plus the behavioural half: the
# job's ACTUAL command rejects the Slice 25 `cmd | head` shape, mutant-proven
# against a stub gate that accepts the same fixture.
run_tier_suite fast test-shell-lint-ci-job bash scripts/tests/test_shell_lint_ci_job.sh

# CI observability (0.8.21 Slice 45): every collect-all result, including a
# green run's status/timing, reaches the GitHub step summary; failed suites
# annotate the run; and the otherwise-ephemeral spill logs are artifacted only
# after redaction. The fixture test executes the real harness and collector.
run_tier_suite fast test-ci-verify-observability bash scripts/tests/test_ci_verify_observability.sh

# TC-37 recurrence guard: agent-lint-md.sh must HARD-fail (not skip_notice/exit 0)
# when markdownlint-cli2 is genuinely unresolvable. Builds its own throwaway
# fixture repo under mktemp -d; never touches this checkout's node_modules.
run_tier_suite fast test-lint-md-hard-fail-on-missing-linter bash scripts/tests/test_lint_md_hard_fail_on_missing_linter.sh

# T3/9: dev/plans/*.md must carry a valid `status:` frontmatter value (recurrence
# guard for archival banners drifting silently). RED-fixture proven inline.
run_tier_suite fast test-plans-status-frontmatter bash scripts/tests/test_plans_status_frontmatter.sh

# T1d: recurrence guard for the ACTIVE-plan line-anchor ban AND — the arm that
# carries the weight — for the mandatory symbol-existence check. Mutation-proven:
# stubbing the existence check to always succeed turns this suite red, so a green
# here is not vacuous. RED fixtures built inline under mktemp -d.
run_tier_suite fast test-lint-plan-anchors bash scripts/tests/test_lint_plan_anchors.sh

# Performance-program Track Runner: proves the coordinator/worker/reviewer
# control is present in both agent-facing and harness-facing entry points, and
# that an absent scoped agent binding fails rather than silently degrading.
run_tier_suite fast test-track-runner bash scripts/tests/test_track_runner.sh

# T2a: recurrence guard for the single-writer release-state file and its
# marker-delimited generated views — regenerate-and-diff, marker well-formedness,
# the orphan-marker confinement rule, and the TC-37 zero-blocks hard fail. RED
# fixtures built inline under mktemp -d; also asserts the CI job is always-on.
run_tier_suite fast test-check-release-state-views bash scripts/tests/test_check_release_state_views.sh

# T3a: recurrence guard for the stateless Steward cold-start briefing — the
# <=4096-byte cap, "writes no file", the zero-result hard fail, the release being
# derived from the LIVE BOARD FILENAME (not a hardcoded version), the SIBLING
# <root>-worktrees/ resolution, and the board-CLOSED predicate being SHARED with
# check-board-currency.sh. Mutation-proven four ways: neutering the zero-result
# guard reddens 7 arms; narrowing the shared window to `head -n 5`, resolving the
# worktrees dir as a child, and hardcoding the release each redden their own arm.

# T3b: recurrence guard for the generated commission manifest — the arms that
# carry the weight are "a cited path does not exist" and "zero citations
# emitted" (TC-37), both of which must HARD-fail rather than emit a brief with a
# dead pointer in it. Also asserts the real 0.8.20 Slice-20 manifest still
# resolves end to end. RED fixtures built inline under mktemp -d.

# Markdown generators (shell): context-clarity.sh / memory-clarity.sh emit
# gate-compliant markdown. Their output trees (and the dev/plans/runs/** reports
# from the Python generators) are markdownlint-ignored, so the normal md gate never
# sees a regenerated report. The Python generators (aggregate / m1_verdict_run /
# s15a_embedder_probe) are guarded by src/python/tests/test_md_generator_hygiene.py
# in the pytest step below.
run_tier_suite fast test-md-generators bash scripts/tests/test_md_generators.sh

# AC-051a / AC-051b: cross-ecosystem version-skew resolver fixtures.
run_tier_suite fast test-cargo-skew bash dev/release/tests/cargo_skew.sh
run_tier_suite fast test-pip-skew bash dev/release/tests/pip_skew.sh

# Scripts (bash): temporary TC-74 evidence control. The canonical runner owns
# the exact Cargo invocation, so the local agent loop and every gated Rust CI
# leg use the same serial mode.
run_tier_suite fast test-rust-workspace-gate bash scripts/tests/test_rust_workspace_gate.sh
run_tier_suite fast test-ci-rust-workspace-gate bash scripts/tests/test_ci_rust_workspace_gate.sh

# Rust
#
# TC-20 invariant: this line must NEVER reach `eu7_real_corpus_ac_validation`,
# a ~1.5h real-corpus embed measurement. Do NOT add `--all-features` here.
# Three gates keep it out, in order of what a change is most likely to break:
#   1. `required-features = ["operator"]` on the test target — not built at all
#      under the workspace default feature set (`default = []`);
#   2. file-level `#![cfg(feature = "default-embedder")]` — compiles to zero
#      tests even when `operator` IS on (e.g. the engine's operator suite);
#   3. `#[ignore]` on the test itself — holds no matter which features are
#      selected, so `--all-features` still would not run the body.
# Verify by inspection only (`-- --list --ignored`), never by running it.
run_tier_suite fast test-aarch64-candle-feature-closure bash scripts/tests/test_aarch64_candle_feature_closure.sh
run_tier_suite fast test-aarch64-candle-cpu bash scripts/tests/test_aarch64_candle_cpu.sh
run_tier_suite heavy test-rust bash scripts/test-rust-workspace.sh --serial
run_tier_suite heavy test-check-low-core-concurrency bash scripts/tests/test_check_low_core_concurrency.sh
run_tier_suite heavy test-slice130-pool-observation cargo test --locked --release --jobs 1 \
  -p fathomdb-engine --no-default-features --features cuda-pool-observer --lib \
  cuda_pool_observation::tests:: -- --test-threads=1
# Cargo's default example handling compiles examples but does not select their
# unit assertions. Execute the bounded real-store adapter contracts explicitly.
run_tier_suite heavy test-slice30-measurement-adapter cargo test --locked --release \
  --jobs 1 -p fathomdb-sdk --example slice30_measure -- --test-threads=1 --nocapture
run_tier_suite heavy test-slice50-paired-measurement cargo test --locked --release --jobs 1 \
  -p fathomdb-engine --no-default-features --features slice50-measurement,slice30-observer \
  --lib search::paired50_tests:: -- --test-threads=1 --nocapture
run_tier_suite heavy test-slice50-paired-adapter cargo test --locked --release --jobs 1 \
  -p fathomdb-sdk --no-default-features --features slice50-measurement,slice30-observer \
  --example slice30_measure -- --test-threads=1 --nocapture
run_tier_suite heavy test-slice30-g-observer cargo test --locked --release --jobs 1 \
  -p fathomdb-engine --features slice30-observer,test-hooks --test slice30_g_observer \
  -- --test-threads=1 --nocapture
run_tier_suite heavy test-slice30-d-transport cargo test --locked --release --jobs 1 \
  -p fathomdb-engine --no-default-features --features slice30-observer,test-hooks --lib \
  slice30_observer::transport_tests:: -- --test-threads=1
run_tier_suite heavy test-slice30-d-native cargo test --locked --release --jobs 1 \
  -p fathomdb-engine --no-default-features --features slice30-observer,test-hooks \
  --test slice30_d_observer --test slice30_d_state --test slice30_d_commit \
  --test slice30_d_overlap --test slice30_d_seed --example slice30_d_measure \
  -- --test-threads=1
slice30_g_platform_reason=""
slice30_g_host_os="$(uname -s)"
if [ "$slice30_g_host_os" != "Linux" ]; then
  slice30_g_platform_reason="Slice30 G diagnostic tooling is Linux-only"
fi
run_tier_maybe_suite heavy test-slice30-g-cli "$slice30_g_platform_reason" \
  bash scripts/test-slice30-g-cli.sh
slice30_g_live_reason="$slice30_g_platform_reason"
if [ "${AGENT_SLICE30_LIVE_CONTROLS:-0}" != "1" ]; then
  slice30_g_live_reason="live private-cgroup controls require explicit AGENT_SLICE30_LIVE_CONTROLS=1; ordinary gate does not claim live coverage"
fi
run_tier_maybe_suite heavy test-slice30-g-control "$slice30_g_live_reason" \
  bash scripts/test-slice30-g-control.sh

slice30_m_platform_reason=""
if [ "$slice30_g_host_os" != "Linux" ]; then
  slice30_m_platform_reason="Slice30 M private-helper source tests require Linux"
fi
run_tier_maybe_suite heavy test-slice30-m-cli "$slice30_m_platform_reason" \
  bash scripts/test-slice30-m-cli.sh
slice30_m_control_reason="$slice30_m_platform_reason"
if [ "${AGENT_SLICE30_LIVE_CONTROLS:-0}" != "1" ]; then
  slice30_m_control_reason="explicit live controls not selected (AGENT_SLICE30_LIVE_CONTROLS=1)"
fi
run_tier_maybe_suite heavy test-slice30-m-control "$slice30_m_control_reason" \
  bash scripts/test-slice30-m-control.sh
slice30_d_control_reason=""
if [ "$slice30_g_host_os" != "Linux" ]; then
  slice30_d_control_reason="Slice30 D live guardian controls require Linux"
elif [ "${AGENT_SLICE30_LIVE_CONTROLS:-0}" != "1" ]; then
  slice30_d_control_reason="explicit live controls not selected (AGENT_SLICE30_LIVE_CONTROLS=1)"
fi
run_tier_maybe_suite heavy test-slice30-d-control "$slice30_d_control_reason" \
  bash scripts/test-slice30-d-control.sh
run_tier_suite heavy test-slice30-g-feature-boundary \
  python3 scripts/tests/test_slice30_g_feature_boundary.py

# Python
python_bin=""
if [ -x .venv/bin/python ]; then
  python_bin=".venv/bin/python"
elif command -v python3 >/dev/null 2>&1; then
  python_bin="$(command -v python3)"
fi

python_suite_skip_reason=""
python_suite_command=()
python_receipt_skip_reason="candidate receipt requires a checkout-owned .venv"
python_receipt_path="$PWD/.cache/0.8.27-python-test-hooks-receipt.json"
python_receipt_nonce="agent-test-$BASHPID"
if [ -n "$python_bin" ] && "$python_bin" -c 'import pytest' >/dev/null 2>&1 && [ -d src/python/tests ]; then
  # The installed production binding has no `test-hooks` surface, so
  # `tests/conftest.py` may build a non-editable candidate wheel in disposable
  # scratch and install its extension into this checkout's ignored source path.
  # The repo's sanctioned gate authorizes that operation only when the selected
  # interpreter is the `.venv` INSIDE this checkout. If we fell back to a system
  # `python3` — or to any environment that is not ours — we stay
  # silent and conftest degrades to visibly SKIPPING the hook-dependent tests
  # rather than mutating a shared checkout. conftest re-checks venv ownership
  # and atomically writes a nonce-bound candidate/module/SHA receipt. Scope the
  # source path to pytest and its children so all import that same candidate,
  # rather than the separate installed production wheel. The generic loop also
  # skips network-hitting Python model fixtures; the cache-owning
  # default-embedder CI job runs those after warming the model cache.
  if [ "$python_bin" = ".venv/bin/python" ]; then
    python_suite_command=(env PYTHONPATH="$PWD/src/python" FATHOMDB_SKIP_NETWORK_TESTS=1 FATHOMDB_TESTS_ALLOW_REBUILD=1 FATHOMDB_TESTS_RECEIPT="$python_receipt_path" FATHOMDB_TESTS_RECEIPT_NONCE="$python_receipt_nonce" "$python_bin" -m pytest -q src/python/tests)
    python_receipt_skip_reason=""
  else
    python_suite_command=(env FATHOMDB_SKIP_NETWORK_TESTS=1 "$python_bin" -m pytest -q src/python/tests)
  fi
else
  python_suite_skip_reason="pytest not installed or no tests dir"
fi
run_tier_maybe_suite heavy test-python "$python_suite_skip_reason" "${python_suite_command[@]}"
run_tier_maybe_suite heavy test-python-native-receipt "$python_receipt_skip_reason" python3 scripts/tests/verify_python_test_hook_receipt.py "$python_receipt_path" "$python_receipt_nonce"

# PROGRAM Track Runner exercises the current LOCOMO/Mem0 harnesses directly:
# their typed configs must retain the right track identifier through each arm
# and the final comparison receipt. Keep this small suite outside src/python/
# so its durable-experiment tests run in the ordinary agent loop too.
experiment_track_runner_skip_reason=""
experiment_track_runner_command=()
if [ -n "$python_bin" ] && "$python_bin" -c 'import pytest' >/dev/null 2>&1; then
  experiment_track_runner_command=(env PYTHONPATH=. "$python_bin" -m pytest -q
    tests/experiments/test_answer_01.py
    tests/experiments/test_fathomdb_test_setup.py
    tests/experiments/test_tc5_gpu_v2.py
    tests/experiments/test_scale_02.py
    tests/experiments/test_fathomdb_locomo.py
    tests/experiments/test_mem0_oss.py
    tests/experiments/test_mem0_comparison.py
    tests/experiments/test_perf_gauntlet.py
    tests/experiments/test_perf_gauntlet_adapters.py
    tests/experiments/test_perf_gauntlet_cells.py)
else
  experiment_track_runner_skip_reason="pytest not installed"
fi
run_tier_maybe_suite fast test-program-experiment-harness "$experiment_track_runner_skip_reason" "${experiment_track_runner_command[@]}"

# ledgerwatch (dev/agent-tools): pure-stdlib pytest suite, no fathomdb binding
# needed, so it runs under whichever interpreter was resolved above without the
# maturin-rebuild dance. Wired in by DOC-HYGIENE-2 T1b — the suite existed but
# no harness ran it, so its --project arms (fold-to-latest-per-id, and the
# "unfoldable (no id)" bucket that the deleted readme recipe crashed on) would
# otherwise never have been exercised in CI.
ledgerwatch_skip_reason=""
ledgerwatch_command=()
if [ -n "$python_bin" ] && "$python_bin" -c 'import pytest' >/dev/null 2>&1; then
  ledgerwatch_command=("$python_bin" -m pytest -q dev/agent-tools/ledgerwatch)
else
  ledgerwatch_skip_reason="pytest not installed"
fi
run_tier_maybe_suite fast test-ledgerwatch "$ledgerwatch_skip_reason" "${ledgerwatch_command[@]}"

# TypeScript
ts_suite_skip_reason=""
ts_suite_command=()
napi_execute_skip_reason="src/ts/node_modules not installed"
napi_execute_command=()
if [ -d src/ts/node_modules ]; then
  # The seven default-embedder TypeScript arms remain part of this ordinary
  # prework gate, but skip their live-model bodies here.  CI's
  # default-embedder-tests job owns the same suite after warming the BGE cache
  # and enables its release-surface arm there.
  ts_suite_command=(env FATHOMDB_SKIP_NETWORK_TESTS=1 bash -c 'cd src/ts && npm test --silent')
  napi_execute_skip_reason=""
  napi_execute_command=(python3 scripts/tests/test_napi_build_hermetic.py --execute)
else
  ts_suite_skip_reason="src/ts/node_modules not installed"
fi
run_tier_maybe_suite heavy test-ts "$ts_suite_skip_reason" "${ts_suite_command[@]}"
run_tier_maybe_suite heavy test-napi-build-hermetic-executable "$napi_execute_skip_reason" "${napi_execute_command[@]}"
# Jetson only: forced CUDA in a heap-heavy Node process that imported fathomdb
# first. It needs FATHOMDB_TEGRA_NODE_PACKAGE (a CUDA-built package) and the
# measured AGX Orin 64 GB, and prints SKIP with the reason elsewhere.
run_tier_suite heavy test-tegra-node-early-cuinit bash scripts/tests/test_tegra_node_early_cuinit.sh

# The release-surface test executes from tsc's `dist/tests` layout. Keep its
# repository-root calculation pinned independently so its opt-in CI arm cannot
# fail after the native debug build has already run.
run_tier_suite fast test-release-surface-repo-root bash scripts/tests/test_release_surface_repo_root.sh
run_tier_suite fast test-release-surface-native-api bash scripts/tests/test_release_surface_native_api.sh
run_tier_suite fast test-ts-cache-coverage-no-rg bash scripts/tests/test_ts_cache_coverage_split_no_rg.sh

# SIGPIPE / fail-open guards over the shell gates (0.8.21 Slice 25, from
# dev/design/ci-verify-robustness-review.md §3.1.2-§3.1.3). Deterministic: each
# arm shims only the PRODUCER with a megabyte-scale one, so the pipe-buffer race
# that the real sites lose intermittently is lost every single time.
run_tier_suite fast test-shell-pipefail-guards bash scripts/tests/test_shell_pipefail_guards.sh

# Collect-all summary — the deliverable. Prints every suite's outcome (full
# table on any FAIL or AGENT_VERBOSE=1; a one-line summary otherwise) and
# exits: 0 iff zero FAILs, 1 if any FAIL, 2 for a harness usage error (an
# --exclude-suite label that matched no registration). MUST be the last
# executable line — nothing registered after it could ever run.
suite_summary_and_exit
