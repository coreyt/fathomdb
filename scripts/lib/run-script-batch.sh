#!/usr/bin/env bash
# scripts/lib/run-script-batch.sh — collect-all domain-suite batch runner for
# scripts/agent-test.sh. Executes each member script, collects every failure
# with clear per-member boundaries, and fails closed on empty/vacuous pytest
# modules (TC-37).
set -euo pipefail

usage() {
  cat >&2 <<'USAGE'
Usage:
  run-script-batch.sh <script.sh|script.py> [...]
  run-script-batch.sh --pytest <test_module.py> [...]
  run-script-batch.sh --mode-script <script.sh> <mode1> [mode2 ...]
USAGE
}

if [ "$#" -lt 1 ]; then
  usage
  exit 2
fi

case "$1" in
  --pytest)
    shift
    if [ "$#" -lt 1 ]; then
      usage
      exit 2
    fi
    if ! python3 -c 'import pytest' >/dev/null 2>&1; then
      printf 'FAIL run-script-batch: pytest is not installed for %s\n' "$*" >&2
      exit 1
    fi
    # pytest exits 5 when 0 tests are collected (fail closed, never vacuous green).
    exec python3 -m pytest -q "$@"
    ;;
  --mode-script)
    shift
    if [ "$#" -lt 2 ]; then
      usage
      exit 2
    fi
    target="$1"
    shift
    if [ ! -f "$target" ]; then
      printf 'FAIL run-script-batch: missing mode script %s\n' "$target" >&2
      exit 2
    fi
    failed=0
    failed_modes=()
    for mode in "$@"; do
      printf '==> %s %s\n' "$target" "$mode"
      set +e
      bash "$target" "$mode"
      rc=$?
      set -e
      if [ "$rc" -ne 0 ]; then
        printf 'FAIL %s %s (exit=%d)\n' "$target" "$mode" "$rc" >&2
        failed=$((failed + 1))
        failed_modes+=("$mode")
      fi
    done
    if [ "$failed" -gt 0 ]; then
      printf 'run-script-batch: %d mode(s) failed for %s: %s\n' \
        "$failed" "$target" "${failed_modes[*]}" >&2
      exit 1
    fi
    exit 0
    ;;
  --*)
    usage
    exit 2
    ;;
esac

failed=0
failed_scripts=()
for item in "$@"; do
  if [ ! -f "$item" ]; then
    printf 'FAIL run-script-batch: missing script %s\n' "$item" >&2
    failed=$((failed + 1))
    failed_scripts+=("$item")
    continue
  fi
  printf '==> %s\n' "$item"
  case "$item" in
    *.sh)
      set +e
      bash "$item"
      rc=$?
      set -e
      ;;
    *.py)
      if ! grep -qE '__name__[[:space:]]*==[[:space:]]*["'\'']__main__["'\'']' "$item"; then
        printf 'FAIL run-script-batch: %s has no __main__ entry point; invoke with --pytest instead\n' "$item" >&2
        rc=2
      else
        set +e
        python3 "$item"
        rc=$?
        set -e
      fi
      ;;
    *)
      printf 'FAIL run-script-batch: unsupported script type %s\n' "$item" >&2
      rc=2
      ;;
  esac
  if [ "$rc" -ne 0 ]; then
    printf 'FAIL %s (exit=%d)\n' "$item" "$rc" >&2
    failed=$((failed + 1))
    failed_scripts+=("$item")
  fi
done

if [ "$failed" -gt 0 ]; then
  printf 'run-script-batch: %d/%d member(s) failed: %s\n' \
    "$failed" "$#" "${failed_scripts[*]}" >&2
  exit 1
fi
exit 0
