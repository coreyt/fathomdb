#!/usr/bin/env bash
# Slice 65: protects the hosted Windows attribution witness and its redacted
# retained artifact from a later Linux-only edit.
# Delegates to single-process scripts/tests/windows_wal_attribution_ci_job.py
# while preserving the HOOK_CONTRACT contract anchors checked by
# scripts/tests/test_slice50_hook_inventory.py ("installed-wheel hook contract is complete").
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/../.." && pwd)"
export HOOK_CONTRACT="${HOOK_CONTRACT:-$REPO_ROOT/scripts/release/smoke/python-test-hooks-v1.json}"

exec python3 "$SCRIPT_DIR/windows_wal_attribution_ci_job.py" "$@"
