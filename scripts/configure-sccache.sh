#!/usr/bin/env bash
# Probe sccache startup before compilation; fail open into GITHUB_ENV if
# Actions cache tokens are absent, denied, or the GHA cache service fails.
set -euo pipefail

if [ "${SCCACHE_GHA_ENABLED:-}" != "true" ]; then
  exit 0
fi

if [ -z "${GITHUB_ENV:-}" ]; then
  printf 'configure-sccache.sh: GITHUB_ENV is required\n' >&2
  exit 2
fi

fail_open() {
  local reason="$1"
  printf '::warning title=sccache fail-open::%s\n' "$reason"
  {
    printf 'SCCACHE_GHA_ENABLED=false\n'
    printf 'RUSTC_WRAPPER=\n'
  } >>"$GITHUB_ENV"
  exit 0
}

if ! command -v sccache >/dev/null 2>&1; then
  fail_open "sccache binary unavailable; disabling RUSTC_WRAPPER"
fi

if [ -z "${ACTIONS_RUNTIME_TOKEN:-}" ] || { [ -z "${ACTIONS_CACHE_URL:-}" ] && [ -z "${ACTIONS_RESULTS_URL:-}" ]; }; then
  fail_open "Actions cache runtime tokens absent; disabling sccache GHA backend"
fi

sccache --stop-server >/dev/null 2>&1 || true
if ! sccache --start-server >/dev/null 2>&1; then
  sccache --stop-server >/dev/null 2>&1 || true
  fail_open "sccache server startup failed against GHA backend; disabling RUSTC_WRAPPER"
fi
