#!/usr/bin/env bash
# Standalone manual runner for Slice 30 live guardian controls (G, M, D).
# Moved out of scripts/agent-test.sh so ordinary CI/local runs carry zero
# unconditional skips. Requires Linux and AGENT_SLICE30_LIVE_CONTROLS=1.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(git -C "$SCRIPT_DIR/.." rev-parse --show-toplevel)"
cd "$REPO_ROOT"

host_os="$(uname -s)"
if [ "$host_os" != "Linux" ]; then
  printf 'run-slice30-live-controls: Linux host required.\n' >&2
  exit 2
fi
if [ "${AGENT_SLICE30_LIVE_CONTROLS:-0}" != "1" ]; then
  printf 'run-slice30-live-controls: set AGENT_SLICE30_LIVE_CONTROLS=1 to run live guardian controls.\n' >&2
  exit 2
fi

bash "$SCRIPT_DIR/test-slice30-g-control.sh"
bash "$SCRIPT_DIR/test-slice30-m-control.sh"
bash "$SCRIPT_DIR/test-slice30-d-control.sh"
