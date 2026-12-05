#!/usr/bin/env bash
# Run the Rust workspace with an explicit, reviewable concurrency mode.
# AGENT_LONG may select long-running test variants, but callers must still pass
# one explicit mode; it never selects serial or parallel execution itself.
set -euo pipefail

usage() {
  cat >&2 <<'USAGE'
Usage: test-rust-workspace.sh --serial|--parallel-report|--nextest|--archive <path>|--run-archive <path> --partition <spec> [--workspace-remap <dir>]

  --serial                     Run the release-gating Rust workspace suite serially.
  --parallel-report            Run the equivalent parallel diagnostic suite.
  --nextest                    Run local workspace tests via cargo-nextest plus doc-tests.
  --archive <path>             Build workspace test binaries into a nextest archive (no doc-tests).
  --run-archive <path>         Execute a partition from a nextest archive (no doc-tests).
  --partition <spec>           Partition selector required with --run-archive (e.g. hash:1/4).
  --workspace-remap <dir>      Workspace remap directory for --run-archive (default: repo root).

AGENT_LONG=1 is passed through to Cargo's test processes when callers need
the broader long-running variants. It does not select a mode.
USAGE
}

mode=""
archive_path=""
partition=""
workspace_remap=""

while [ "$#" -gt 0 ]; do
  case "$1" in
    --serial)
      if [ -n "$mode" ]; then
        usage
        exit 2
      fi
      mode="serial"
      shift
      ;;
    --parallel-report)
      if [ -n "$mode" ]; then
        usage
        exit 2
      fi
      mode="parallel-report"
      shift
      ;;
    --nextest)
      if [ -n "$mode" ]; then
        usage
        exit 2
      fi
      mode="nextest"
      shift
      ;;
    --archive)
      if [ -n "$mode" ] || [ "$#" -lt 2 ] || [ -z "$2" ]; then
        usage
        exit 2
      fi
      mode="archive"
      archive_path="$2"
      shift 2
      ;;
    --run-archive)
      if [ -n "$mode" ] || [ "$#" -lt 2 ] || [ -z "$2" ]; then
        usage
        exit 2
      fi
      mode="run-archive"
      archive_path="$2"
      shift 2
      ;;
    --partition)
      if [ -n "$partition" ] || [ "$#" -lt 2 ] || [ -z "$2" ]; then
        usage
        exit 2
      fi
      partition="$2"
      shift 2
      ;;
    --workspace-remap)
      if [ -n "$workspace_remap" ] || [ "$#" -lt 2 ] || [ -z "$2" ]; then
        usage
        exit 2
      fi
      workspace_remap="$2"
      shift 2
      ;;
    *)
      usage
      exit 2
      ;;
  esac
done

if [ -z "$mode" ]; then
  usage
  exit 2
fi

if [ "$mode" != "run-archive" ] && { [ -n "$partition" ] || [ -n "$workspace_remap" ]; }; then
  usage
  exit 2
fi

if [ "$mode" = "run-archive" ] && [ -z "$partition" ]; then
  usage
  exit 2
fi

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(git -C "$SCRIPT_DIR/.." rev-parse --show-toplevel)"
cd "$REPO_ROOT"

case "$mode" in
  serial)
    cargo test --workspace --quiet --no-run
    exec cargo test --workspace --quiet --no-fail-fast --jobs 1 -- --test-threads=1
    ;;
  parallel-report)
    exec cargo test --workspace --quiet --no-fail-fast
    ;;
  nextest)
    cargo nextest run --no-pager --locked --workspace
    exec cargo test --locked --workspace --doc
    ;;
  archive)
    mkdir -p "$(dirname "$archive_path")"
    exec cargo nextest archive --no-pager --locked --workspace --archive-file "$archive_path"
    ;;
  run-archive)
    [ -n "$workspace_remap" ] || workspace_remap="$REPO_ROOT"
    exec cargo nextest run --no-pager --profile ci \
      --archive-file "$archive_path" \
      --extract-to "$workspace_remap" \
      --extract-overwrite \
      --workspace-remap "$workspace_remap" \
      --partition "$partition" \
      -E 'not (binary(compile_fail_provenance) | test(slice55_explanation_hook_surface) | test(ac32_fuzz_01_shipping_crates_have_zero_fuzz_dependencies))'
    ;;
esac
