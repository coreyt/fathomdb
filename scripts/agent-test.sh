#!/usr/bin/env bash
# Run unit tests across language surfaces.
#
# COLLECT-ALL-THEN-REPORT (0.8.20 R-20-HARNESS, "Slice 39.5"): this script
# runs EVERY registered suite regardless of individual failures, then prints
# a summary and exits non-zero iff any suite failed. See
# scripts/lib/agent-suite-run.sh for the recording wrapper and bounded parallel
# fast-tier execution (AGENT_FAST_JOBS, default 8; heavy suites stay serial).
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
Usage: agent-test.sh [--tier=fast|heavy|all] [--group=rust|python|ts|heavy-slices] [--exclude-suite=LABEL ...]

  --tier=fast|heavy|all              Run the requested mechanically-total suite tier.
                                     Defaults to all, which runs every registered suite.

  --group=rust|python|ts|heavy-slices
                                     Run only the named partition of --tier=heavy
                                     (requires --tier=heavy; cannot combine with --exclude-suite).

  --exclude-suite=LABEL              Exclude the suite registered under LABEL from this
                                     run. Repeatable. A demonstration/debugging flag
                                     only, NEVER read from an environment variable and
                                     NEVER a default — every ordinary run executes
                                     every registered suite.

No positional arguments are accepted.
USAGE
}

agent_test_tier="all"
agent_test_heavy_group="all"
_AGENT_NEXT_SUITE_GROUP=""
_exclude_args=()
_seen_tier=0
_seen_group=0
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
    --group=*)
      _val="${_arg#--group=}"
      if [ "$_seen_group" -ne 0 ]; then
        usage
        exit 2
      fi
      case "$_val" in
        rust|python|ts|heavy-slices) ;;
        *)
          usage
          exit 2
          ;;
      esac
      agent_test_heavy_group="$_val"
      _seen_group=1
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
unset _arg _val _seen_tier _seen_group

if [ "$agent_test_heavy_group" != "all" ] && [ "$agent_test_tier" != "heavy" ]; then
  printf 'agent-test.sh: --group=%s requires --tier=heavy\n' "$agent_test_heavy_group" >&2
  exit 2
fi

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

_consume_registration_group() {
  local _cg_tier="$1" _cg_label="$2" _cg_out_var="$3"
  local _cg_group="${_AGENT_NEXT_SUITE_GROUP:-}"
  _AGENT_NEXT_SUITE_GROUP=""
  case "$_cg_tier" in
    fast)
      if [ -n "$_cg_group" ]; then
        printf 'agent-test.sh: fast tier suite %s must not carry heavy group %s\n' "$_cg_label" "$_cg_group" >&2
        exit 2
      fi
      ;;
    heavy)
      case "$_cg_group" in
        rust|python|ts|heavy-slices) ;;
        *)
          printf 'agent-test.sh: heavy tier suite %s requires valid heavy group (got %s)\n' "$_cg_label" "$_cg_group" >&2
          exit 2
          ;;
      esac
      ;;
    *)
      printf 'agent-test.sh: invalid tier registration %s for %s\n' "$_cg_tier" "$_cg_label" >&2
      exit 2
      ;;
  esac
  printf -v "$_cg_out_var" '%s' "$_cg_group"
}

_should_run_registration() {
  local registration_tier="$1" registration_group="$2"
  if [ "$agent_test_tier" = "all" ]; then
    return 0
  fi
  if [ "$agent_test_tier" != "$registration_tier" ]; then
    return 1
  fi
  if [ "$registration_tier" = "heavy" ] && [ "$agent_test_heavy_group" != "all" ] && [ "$agent_test_heavy_group" != "$registration_group" ]; then
    return 1
  fi
  return 0
}

run_tier_suite() {
  local registration_tier="$1" label="$2" registration_group=""
  shift 2
  _consume_registration_group "$registration_tier" "$label" registration_group
  if _should_run_registration "$registration_tier" "$registration_group"; then
    _AGENT_NEXT_SUITE_TIER="$registration_tier"
    run_suite "$label" "$@"
  fi
}

run_tier_maybe_suite() {
  local registration_tier="$1" label="$2" skip_reason="$3" registration_group=""
  shift 3
  _consume_registration_group "$registration_tier" "$label" registration_group
  if _should_run_registration "$registration_tier" "$registration_group"; then
    if [ -n "$skip_reason" ]; then
      _AGENT_NEXT_SUITE_TIER="$registration_tier"
      skip_suite "$label" "$skip_reason"
    elif [ "$#" -gt 0 ]; then
      _AGENT_NEXT_SUITE_TIER="$registration_tier"
      run_suite "$label" "$@"
    else
      printf 'agent-test.sh: missing command for %s\n' "$label" >&2
      exit 2
    fi
  fi
}

# ===========================================================================
# FAST TIER — scheduled longest-first for optimal AGENT_FAST_JOBS parallelism.
# ===========================================================================

# Longest fast suites start first so they overlap behind the worker pool.
slice30_measurement_platform_reason=""
slice30_measurement_host_os="$(uname -s)"
if [ "$slice30_measurement_host_os" != "Linux" ]; then
  slice30_measurement_platform_reason="Slice30 P measurement controller is Linux-only"
fi
run_tier_maybe_suite fast test-slice30-measurement-tools "$slice30_measurement_platform_reason" \
  python3 -m unittest discover -s tests/slice30-measurements -v

run_tier_suite fast test-release-publish-and-smoke bash scripts/lib/run-script-batch.sh \
  scripts/tests/test_verify_release_gates.sh \
  scripts/tests/test_extract_changelog_section.sh \
  scripts/tests/test_materialize_release_baseline.sh \
  scripts/tests/test_verify_release_python_wheel.sh \
  scripts/tests/test_slice50_hook_inventory.py \
  scripts/tests/test_wait_for_registry_visibility.py \
  scripts/tests/test_native_artifact_receipts.py \
  scripts/tests/test_slice50_evidence_matrix.py \
  scripts/tests/test_check_license_consistency.sh \
  scripts/tests/test_preflight_landing.sh \
  scripts/tests/test_preflight_release_state.py \
  scripts/tests/test_check_board_currency.sh \
  scripts/tests/test_assert_co_tagging.sh \
  scripts/tests/test_verify_embedder_api_no_drift.sh \
  scripts/tests/test_smoke_scripts.sh \
  scripts/tests/test_release_workflow_scope.sh \
  scripts/tests/test_npm_promotion.py \
  scripts/tests/test_public_smoke_recovery.py \
  scripts/tests/test_pypi_smoke_shell.sh \
  scripts/tests/test_release_contract_truth.sh \
  scripts/tests/test_native_artifact_runtime_validation.sh \
  scripts/tests/test_idempotent_republish.sh \
  scripts/tests/test_pypi_publish_roundtrip.sh \
  scripts/tests/test_publish_registry_safety.sh \
  scripts/tests/test_wait_for_crate_version.sh \
  scripts/tests/test_npm_inject_optional_deps.sh \
  scripts/tests/test_platform_capabilities.sh \
  scripts/tests/test_sqlite_dependency_contract.sh \
  scripts/tests/test_release_current.sh \
  dev/release/tests/cargo_skew.sh \
  dev/release/tests/pip_skew.sh

run_tier_suite fast test-worktree-consolidator bash scripts/lib/run-script-batch.sh --pytest scripts/tests/test_worktree_consolidator.py
run_tier_suite fast test-windows-wal-attribution-ci-job bash scripts/tests/test_windows_wal_attribution_ci_job.sh
run_tier_suite fast test-gitleaks-guards bash scripts/tests/test_gitleaks_guards.sh

# Pinned standalone fast suites (asserted by exact registration/label tests).
run_tier_suite fast test-set-version bash scripts/tests/test_set_version.sh
run_tier_suite fast test-release-version-surfaces bash scripts/tests/test_release_version_surfaces.sh
run_tier_suite fast test-agent-test-tiers bash scripts/tests/test_agent_test_tiers.sh
run_tier_suite fast test-agent-test-collect-all bash scripts/tests/test_agent_test_collect_all.sh
run_tier_suite fast test-cargo-publish-if-new bash scripts/tests/test_cargo_publish_if_new.sh
run_tier_suite fast test-check-architecture-authority bash scripts/tests/test_check_architecture_authority.sh
run_tier_suite fast test-check-c1-conformance bash scripts/tests/test_check_c1_conformance.sh
run_tier_suite fast test-check-transcript-hygiene bash scripts/tests/test_check_transcript_hygiene.sh
run_tier_suite fast test-ci-skip-message-warning bash scripts/tests/test_ci_skip_message_warning.sh
run_tier_suite fast test-staged-ledger-sidecar bash scripts/tests/test_staged_ledger_sidecar.sh
run_tier_suite fast test-slice73-windows-napi-ci python3 scripts/tests/test_slice73_windows_napi_ci.py
run_tier_suite fast check-test-target-coverage python3 scripts/check-test-target-coverage.py
run_tier_suite fast test-test-targets python3 scripts/tests/test_test_targets.py
run_tier_suite fast test-track-runner bash scripts/tests/test_track_runner.sh
run_tier_suite fast test-check-release-state-views bash scripts/tests/test_check_release_state_views.sh
run_tier_suite fast test-slice130-build-modes bash scripts/tests/test_slice130_build_modes.sh
run_tier_suite fast test-rust-workspace-gate bash scripts/tests/test_rust_workspace_gate.sh
run_tier_suite fast test-ci-rust-workspace-gate bash scripts/tests/test_ci_rust_workspace_gate.sh
run_tier_suite fast test-default-embedder-ci-contract bash scripts/tests/test_default_embedder_ci_contract.sh
run_tier_suite fast test-python-artifact-gate-contract python3 scripts/tests/test_python_artifact_gate_contract.py

# Other standalone fast suites.
run_tier_suite fast test-windows-wal-diagnosis-ci-job bash scripts/tests/test_windows_wal_diagnosis_ci_job.sh
run_tier_suite fast test-md-generators bash scripts/tests/test_md_generators.sh
run_tier_suite fast test-bootstrap-heavy bash scripts/tests/test_bootstrap_heavy.sh
run_tier_suite fast test-napi-build-hermetic python3 scripts/tests/test_napi_build_hermetic.py
run_tier_suite fast test-cuda-cpu-nonuse python3 -m unittest discover -s scripts/tests -p "test_cuda_cpu_nonuse*.py"
run_tier_suite fast test-python-wheel-contents bash scripts/lib/run-script-batch.sh --pytest scripts/tests/test_python_wheel_contents.py
run_tier_suite fast test-slice100-checkpoint-operator python3 -m unittest discover \
  -s tests/slice100-checkpoint -p 'test_*.py'
run_tier_suite fast test-postgres-pgvector-parity-offline python3 scripts/tests/test_postgres_pgvector_parity.py --offline-only

agent_remeasure_platform_reason=""
if [ "$slice30_measurement_host_os" != "Linux" ]; then
  agent_remeasure_platform_reason="Agent remeasure controller uses Linux process groups"
fi
run_tier_maybe_suite fast test-agent-remeasure "$agent_remeasure_platform_reason" \
  python3 -m unittest discover -s tests/agent-remeasure/tests -p 'test_*.py'

# Consolidated domain fast suites (every member script explicitly enumerated).
run_tier_suite fast test-setup-python-owned bash scripts/lib/run-script-batch.sh \
  --mode-script scripts/tests/test_setup_python_owned.sh \
  tools-only bootstrap stale missing banner foreign default cuda observer refusal

run_tier_suite fast test-bootstrap-venv-selection bash -c '
  rc=0
  bash scripts/lib/run-script-batch.sh --mode-script scripts/tests/test_bootstrap_ownership_order.sh venv modules || rc=1
  bash scripts/lib/run-script-batch.sh \
    scripts/tests/test_select_python_for_venv.sh \
    scripts/tests/test_create_venv_with_selected_python.sh || rc=1
  exit "$rc"
'

run_tier_suite fast test-toolchain-pins bash scripts/lib/run-script-batch.sh \
  scripts/tests/test_actionlint_go_install_version.sh \
  scripts/tests/test_agent_lint_ruff_version.sh \
  scripts/tests/test_agent_lint_actionlint_version.sh \
  scripts/tests/test_agent_typecheck_pyright_version.sh \
  scripts/tests/test_pyright_pin_consistency.sh \
  scripts/tests/test_agent_lint_shellcheck_version.sh

run_tier_suite fast test-shell-and-env-gates bash scripts/lib/run-script-batch.sh \
  scripts/tests/test_install_shellcheck.sh \
  scripts/tests/test_agent_lint_shellcheck_gate.sh \
  scripts/tests/test_shell_lint_ci_job.sh \
  scripts/tests/test_dev_environment_tools.sh \
  scripts/tests/test_dev_environment_tools_contract.sh \
  scripts/tests/test_ci_run_hygiene.sh \
  scripts/tests/test_ci_run_hygiene_ci_env.sh \
  scripts/tests/test_shell_pipefail_guards.sh

run_tier_suite fast test-cuda-toolchain-locks bash scripts/lib/run-script-batch.sh \
  scripts/tests/test_check_pinned_override_rot.sh \
  scripts/tests/test_qualified_fork_pins.py \
  scripts/tests/test_check_single_cudarc.sh \
  scripts/tests/test_check_cudarc_fathomdb_lock_set.sh \
  scripts/tests/test_embedder_pins_cudarc_fathomdb.sh \
  scripts/tests/test_tegra_pool_implied_by_cuda_features.sh \
  scripts/tests/test_check_tegra_pool_registry_build.sh \
  scripts/tests/test_check_tegra_pool_registry_build.py \
  scripts/tests/test_check_ptx_driver_floor.sh \
  scripts/tests/test_check_cuda_required_symbols.sh \
  scripts/tests/test_pool_study_scaffolding_removed.sh \
  scripts/tests/test_agent_lint_tegra_pool_arm.sh \
  scripts/tests/test_slice31_retired_cudarc_references.sh

run_tier_suite fast test-cuda-release-contracts bash scripts/lib/run-script-batch.sh \
  scripts/tests/test_cuda_release_contract.sh \
  scripts/tests/test_cuda_package_rehearsal.sh \
  scripts/tests/test_cuda_reranker_producer_contract.sh \
  scripts/tests/test_cuda_reranker_forced_harness.py \
  scripts/tests/test_cuda_unmerged_candidate_provenance.sh \
  scripts/tests/test_cuda_preflight_witness.sh \
  scripts/tests/test_cuda_preflight_witness_v2.py \
  scripts/tests/test_cuda_preflight_capture_boundaries.py \
  scripts/tests/test_cuda_candidate_sha.sh \
  scripts/tests/test_runtime_release_alignment.sh \
  scripts/tests/test_gcp_cuda_lab.sh \
  scripts/tests/test_gcp_lab_remote_driver.sh \
  scripts/tests/test_check_tag_cuda_route.sh \
  scripts/tests/test_configure_tag_cuda_route.sh \
  scripts/tests/test_tag_cuda_route.sh \
  scripts/tests/test_cuda_artifact_linkage_inspector.py \
  scripts/tests/test_cuda_auditwheel_boundary.sh \
  scripts/tests/test_cuda_preflight_hardening.sh \
  scripts/tests/test_cuda_provisioning_contract.sh \
  scripts/tests/test_cuda_rustup_bootstrap_contract.sh

run_tier_suite fast test-tegra-artifact-contracts bash scripts/lib/run-script-batch.sh \
  scripts/tests/test_tegra_wheel_linkage.sh \
  scripts/tests/test_tegra_napi_build_contract.sh \
  scripts/tests/test_tegra_node_package_smoke.sh \
  scripts/tests/test_tegra_node_driverless_smoke.sh \
  scripts/tests/test_tegra_node_optional_dependency_install.sh \
  scripts/tests/test_tegra_gpu_witness.py \
  scripts/tests/test_aarch64_candle_feature_closure.sh \
  scripts/tests/test_aarch64_candle_cpu.sh \
  scripts/tests/test_linux_first_platform_scope.sh \
  scripts/tests/test_linux_aarch64_release_artifacts.sh

run_tier_suite fast test-tegra-pages-contracts bash scripts/lib/run-script-batch.sh \
  scripts/tests/test_stage_tegra_pages_payload.sh \
  scripts/tests/test_tegra_publication_operator_path.sh \
  scripts/tests/test_tegra_pages_index.sh \
  scripts/tests/test_pages_site.sh \
  scripts/tests/test_tegra_pages_retention.sh \
  scripts/tests/test_tegra_pages_live_verification.sh \
  scripts/tests/test_tegra_pages_retention_live.sh \
  scripts/tests/test_tegra_pages_release_version.sh \
  scripts/tests/test_check_tegra_pages_route.sh \
  scripts/tests/test_tegra_pages_route.sh \
  scripts/tests/test_smoke_tegra_pages_wheel.sh

run_tier_suite fast test-jetson-pages-ci-shape bash scripts/lib/run-script-batch.sh \
  scripts/tests/test_jetson_tegra_cuda_evidence_ci_job.sh \
  scripts/tests/test_jetson_tegra_label_oracle.sh \
  scripts/tests/test_tegra_pages_publisher_ci_job.sh \
  scripts/tests/test_pages_source_currency.py

run_tier_suite fast test-ci-workflow-contracts bash scripts/lib/run-script-batch.sh \
  scripts/tests/test_actionlint_fixture.sh \
  scripts/tests/test_paths_filter_oracle.sh \
  scripts/tests/test_ci_proportional_routing.py \
  scripts/tests/test_ci_long_job_efficiency.sh \
  scripts/tests/test_verify_ci_timeout_budget.sh \
  scripts/tests/test_ci_verify_observability.sh \
  scripts/tests/test_ts_cache_coverage_split.sh \
  scripts/tests/test_ts_cache_coverage_split_no_rg.sh \
  scripts/tests/test_release_surface_repo_root.sh \
  scripts/tests/test_release_surface_native_api.sh

run_tier_suite fast test-docs-and-plan-contracts bash scripts/lib/run-script-batch.sh \
  scripts/tests/test_public_doc_truth.sh \
  scripts/tests/test_generated_public_docs.py \
  scripts/tests/test_check_design_lifecycle.sh \
  scripts/tests/test_check_dev_hygiene.sh \
  scripts/tests/test_slice70_embedding_docs_contract.sh \
  scripts/tests/test_check_agents_md_paths.py \
  scripts/tests/test_agent_verify_markdown_scope.sh \
  scripts/tests/test_lint_md_hard_fail_on_missing_linter.sh \
  scripts/tests/test_plans_status_frontmatter.sh \
  scripts/tests/test_design_status_frontmatter.sh \
  scripts/tests/test_lint_plan_anchors.sh \
  scripts/tests/test_check_glibc_floor.sh \
  scripts/tests/test_check_glibc_floor_doc_truth.sh

run_tier_suite fast test-governance-pins bash scripts/lib/run-script-batch.sh \
  scripts/tests/test_check_ledgers.sh \
  scripts/tests/test_check_governed_surface_pin.sh \
  scripts/tests/test_check_sdk_surface_parity.py \
  scripts/tests/test_gate_diagnostics_0832.sh \
  scripts/tests/test_check_dependency_policy.sh \
  scripts/tests/test_module_boundary_gate.sh \
  scripts/tests/test_seat_path_guard.sh

run_tier_suite fast test-security-self-tests bash scripts/lib/run-script-batch.sh \
  scripts/tests/test_ac036_ptrace_blocker.sh \
  scripts/tests/test_security_timeouts.sh \
  scripts/tests/test_security_cycle_target_dir.sh \
  scripts/tests/test_gitleaks_history_classifier.py \
  scripts/tests/test_gitleaks_history_environment.sh \
  scripts/tests/test_ast_scan.sh \
  scripts/tests/test_removal_detect.sh \
  scripts/tests/test_sealed_worktree_guard.sh

run_tier_suite fast test-infra-policy-self-tests bash scripts/lib/run-script-batch.sh \
  scripts/tests/test_check_property_test_scaffolds.sh \
  scripts/tests/test_check_traceability_contracts.sh \
  scripts/tests/test_hosted_cancellation_probe.py \
  scripts/tests/test_rust_source_lex.py

run_tier_suite fast test-perf-harness-guards bash scripts/lib/run-script-batch.sh \
  scripts/tests/test_scale_ac013_matrix.sh \
  scripts/tests/test_scale_ac013_fixn3.sh \
  scripts/tests/test_scale_ac013_fixn4.sh \
  scripts/tests/test_slice80_ac072_campaign_stop.sh \
  scripts/tests/test_slice80_ac072_competitor_census.sh

# Isolated compile-surface & native MCP boundary suites (each owns its own
# CARGO_TARGET_DIR; placed in fast tier so CI `verify` keeps >=8m headroom
# under its 60-minute budget while `verify-fast` stays well under 45m).
run_tier_suite fast test-slice140-test-seam-boundary python3 scripts/tests/test_slice140_test_seam_boundary.py
run_tier_suite fast test-module-boundary-gate-qualification bash scripts/tests/test_module_boundary_gate_qualification.sh
slice30_m_platform_reason=""
slice30_m_host_os="$(uname -s)"
if [ "$slice30_m_host_os" != "Linux" ]; then
  slice30_m_platform_reason="Slice30 M private-helper source tests require Linux"
fi
run_tier_maybe_suite fast test-slice30-m-cli "$slice30_m_platform_reason" \
  bash scripts/test-slice30-m-cli.sh
run_tier_suite fast test-slice30-g-feature-boundary \
  python3 scripts/tests/test_slice30_g_feature_boundary.py

# Resolve checkout Python interpreter for pytest-based suites.
python_bin=""
if [ -x .venv/bin/python ]; then
  python_bin=".venv/bin/python"
elif command -v python3 >/dev/null 2>&1; then
  python_bin="$(command -v python3)"
fi

# ===========================================================================
# HEAVY TIER — strictly serial (never parallelized by AGENT_FAST_JOBS).
# ===========================================================================

# Rust workspace serial gate (canonical runner; TC-20 invariant holds).
_AGENT_NEXT_SUITE_GROUP="rust"
run_tier_suite heavy test-rust bash scripts/test-rust-workspace.sh --serial
_AGENT_NEXT_SUITE_GROUP="rust"
run_tier_suite heavy test-check-low-core-concurrency bash scripts/tests/test_check_low_core_concurrency.sh

# Heavy release-profile engine/SDK measurement & observation suites (parallel
# --no-run precompile followed by serial --jobs 1 -- --test-threads=1 execution).
_AGENT_NEXT_SUITE_GROUP="heavy-slices"
run_tier_suite heavy test-heavy-engine-slice-suites bash -c '
  set -euo pipefail
  cargo test --locked --release --no-run -p fathomdb-engine --no-default-features --features cuda-pool-observer --lib
  cargo test --locked --release --jobs 1 -p fathomdb-engine --no-default-features --features cuda-pool-observer --lib cuda_pool_observation::tests:: -- --test-threads=1
  cargo test --locked --release --no-run -p fathomdb-engine --no-default-features --features slice50-measurement,slice30-observer --lib
  cargo test --locked --release --jobs 1 -p fathomdb-engine --no-default-features --features slice50-measurement,slice30-observer --lib search::paired50_tests:: -- --test-threads=1 --nocapture
  cargo test --locked --release --no-run -p fathomdb-engine --features slice30-observer,test-hooks --test slice30_g_observer
  cargo test --locked --release --jobs 1 -p fathomdb-engine --features slice30-observer,test-hooks --test slice30_g_observer -- --test-threads=1 --nocapture
  cargo test --locked --release --no-run -p fathomdb-engine --no-default-features --features slice30-observer,test-hooks --lib --test slice30_d_observer --test slice30_d_state --test slice30_d_commit --test slice30_d_overlap --test slice30_d_seed --example slice30_d_measure
  cargo test --locked --release --jobs 1 -p fathomdb-engine --no-default-features --features slice30-observer,test-hooks --lib slice30_observer::transport_tests:: -- --test-threads=1
  cargo test --locked --release --jobs 1 -p fathomdb-engine --no-default-features --features slice30-observer,test-hooks --test slice30_d_observer --test slice30_d_state --test slice30_d_commit --test slice30_d_overlap --test slice30_d_seed --example slice30_d_measure -- --test-threads=1
'

_AGENT_NEXT_SUITE_GROUP="heavy-slices"
run_tier_suite heavy test-heavy-sdk-slice-suites bash -c '
  set -euo pipefail
  cargo test --locked --release --no-run -p fathomdb-sdk --example slice30_measure
  cargo test --locked --release --jobs 1 -p fathomdb-sdk --example slice30_measure -- --test-threads=1 --nocapture
  cargo test --locked --release --no-run -p fathomdb-sdk --no-default-features --features slice50-measurement,slice30-observer --example slice30_measure
  cargo test --locked --release --jobs 1 -p fathomdb-sdk --no-default-features --features slice50-measurement,slice30-observer --example slice30_measure -- --test-threads=1 --nocapture
'

slice30_g_platform_reason=""
slice30_g_host_os="$(uname -s)"
if [ "$slice30_g_host_os" != "Linux" ]; then
  slice30_g_platform_reason="Slice30 G diagnostic tooling is Linux-only"
fi
_AGENT_NEXT_SUITE_GROUP="heavy-slices"
run_tier_maybe_suite heavy test-slice30-g-cli "$slice30_g_platform_reason" \
  bash scripts/test-slice30-g-cli.sh

# Python
python_suite_skip_reason=""
python_suite_command=()
python_receipt_skip_reason="candidate receipt requires a checkout-owned .venv"
python_receipt_path="$PWD/.cache/0.8.27-python-test-hooks-receipt.json"
python_receipt_nonce="agent-test-$BASHPID"
if [ -n "$python_bin" ] && "$python_bin" -c 'import pytest' >/dev/null 2>&1 && [ -d src/python/tests ]; then
  python_pytest_args=(-m pytest -q)
  if "$python_bin" -c 'import xdist' >/dev/null 2>&1; then
    python_pytest_args+=(-n auto)
  fi
  if [ "$python_bin" = ".venv/bin/python" ]; then
    if [ -n "${FATHOMDB_TESTS_PREBUILT_WHEEL:-}" ]; then
      python_suite_command=(env PYTHONPATH="$PWD/src/python" FATHOMDB_SKIP_NETWORK_TESTS=1 FATHOMDB_TESTS_PREBUILT_WHEEL="$FATHOMDB_TESTS_PREBUILT_WHEEL" FATHOMDB_TESTS_RECEIPT="$python_receipt_path" FATHOMDB_TESTS_RECEIPT_NONCE="$python_receipt_nonce" "$python_bin" "${python_pytest_args[@]}" src/python/tests)
    else
      python_suite_command=(env PYTHONPATH="$PWD/src/python" FATHOMDB_SKIP_NETWORK_TESTS=1 FATHOMDB_TESTS_ALLOW_REBUILD=1 FATHOMDB_TESTS_RECEIPT="$python_receipt_path" FATHOMDB_TESTS_RECEIPT_NONCE="$python_receipt_nonce" "$python_bin" "${python_pytest_args[@]}" src/python/tests)
    fi
    python_receipt_skip_reason=""
  else
    python_suite_command=(env FATHOMDB_SKIP_NETWORK_TESTS=1 "$python_bin" "${python_pytest_args[@]}" src/python/tests)
  fi
else
  python_suite_skip_reason="pytest not installed or no tests dir"
fi
_AGENT_NEXT_SUITE_GROUP="python"
run_tier_maybe_suite heavy test-python "$python_suite_skip_reason" "${python_suite_command[@]}"
_AGENT_NEXT_SUITE_GROUP="python"
run_tier_maybe_suite heavy test-python-native-receipt "$python_receipt_skip_reason" python3 scripts/tests/verify_python_test_hook_receipt.py "$python_receipt_path" "$python_receipt_nonce"

# PROGRAM Track Runner exercises the current LOCOMO/Mem0 harnesses directly.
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

# ledgerwatch (dev/agent-tools): pure-stdlib pytest suite.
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
  if [ "${FATHOMDB_NAPI_PREBUILT_DEBUG:-0}" = "1" ]; then
    ts_suite_command=(env FATHOMDB_SKIP_NETWORK_TESTS=1 bash -c 'cd src/ts && npm run test:prebuilt --silent')
  else
    ts_suite_command=(env FATHOMDB_SKIP_NETWORK_TESTS=1 bash -c 'cd src/ts && npm test --silent')
  fi
  napi_execute_skip_reason=""
  napi_execute_command=(python3 scripts/tests/test_napi_build_hermetic.py --execute)
else
  ts_suite_skip_reason="src/ts/node_modules not installed"
fi
_AGENT_NEXT_SUITE_GROUP="ts"
run_tier_maybe_suite heavy test-ts "$ts_suite_skip_reason" "${ts_suite_command[@]}"
_AGENT_NEXT_SUITE_GROUP="ts"
run_tier_maybe_suite heavy test-napi-build-hermetic-executable "$napi_execute_skip_reason" "${napi_execute_command[@]}"
_AGENT_NEXT_SUITE_GROUP="heavy-slices"
run_tier_suite heavy test-tegra-node-early-cuinit bash scripts/tests/test_tegra_node_early_cuinit.sh

# Collect-all summary — the deliverable. MUST be the last executable line.
suite_summary_and_exit
