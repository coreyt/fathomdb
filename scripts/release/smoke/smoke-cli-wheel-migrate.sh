#!/usr/bin/env bash
# scripts/release/smoke/smoke-cli-wheel-migrate.sh — SM-AC-14 packaged
# fathomdb-cli wheel golden-matrix migration & Day-2 smoke (Linux/macOS).
#
# Usage:
#   scripts/release/smoke/smoke-cli-wheel-migrate.sh <wheel_dir_or_file> [fixtures_dir]
set -euo pipefail

if [ "$#" -lt 1 ] || [ "$#" -gt 2 ]; then
  printf 'usage: %s <wheel_dir_or_file> [fixtures_dir]\n' "$0" >&2
  exit 2
fi

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/../../.." && pwd)"
WHEEL_INPUT="$1"
FIXTURES_DIR="${2:-$REPO_ROOT/dev/fixtures}"

if [ -d "$WHEEL_INPUT" ]; then
  shopt -s nullglob
  wheels=("$WHEEL_INPUT"/fathomdb_cli-*.whl)
  shopt -u nullglob
  if [ "${#wheels[@]}" -ne 1 ]; then
    printf 'smoke-cli-wheel-migrate: expected exactly 1 fathomdb_cli-*.whl in %s, found %s\n' \
      "$WHEEL_INPUT" "${#wheels[@]}" >&2
    exit 1
  fi
  WHEEL_PATH="${wheels[0]}"
elif [ -f "$WHEEL_INPUT" ]; then
  WHEEL_PATH="$WHEEL_INPUT"
else
  printf 'smoke-cli-wheel-migrate: wheel path not found: %s\n' "$WHEEL_INPUT" >&2
  exit 1
fi

WORK="$(mktemp -d)"
smoke_complete=0
cleanup() {
  local status=$? cleanup_status=0
  trap - EXIT
  rm -rf "$WORK" || cleanup_status=$?
  if [ "$status" -eq 0 ]; then
    if [ "$smoke_complete" -ne 1 ]; then status=1; else status=$cleanup_status; fi
  fi
  exit "$status"
}
trap cleanup EXIT

python3 -m venv "$WORK/venv"
VENV_PY="$WORK/venv/bin/python"
"$VENV_PY" -m pip install --quiet --no-deps --no-index "$WHEEL_PATH"

if [ ! -x "$WORK/venv/bin/fathomdb" ]; then
  printf 'smoke-cli-wheel-migrate: expected fathomdb binary in %s/venv/bin\n' "$WORK" >&2
  exit 1
fi

# Strip cargo/rustc completely by restricting PATH strictly to the isolated venv bin.
unset PYTHONPATH
PATH="$WORK/venv/bin" "$VENV_PY" "$SCRIPT_DIR/cli_wheel_migrate_smoke.py" "$FIXTURES_DIR"

smoke_complete=1
