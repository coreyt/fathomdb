#!/usr/bin/env bash
# Regression guard for the real-engine default-embedder SDK evidence job.
set -euo pipefail

ci_file=".github/workflows/ci.yml"
job_body="$(awk '
  /^  default-embedder-tests:$/ { in_job = 1; next }
  in_job && /^  [A-Za-z0-9_-]+:$/ { exit }
  in_job { print }
' "$ci_file")"

if [ -z "$job_body" ]; then
  printf 'FAIL default-embedder-tests CI job is absent\n' >&2
  exit 1
fi

require() {
  local needle="$1" description="$2"
  if [[ "$job_body" == *"$needle"* ]]; then
    printf 'PASS %s\n' "$description"
  else
    printf 'FAIL %s\n' "$description" >&2
    return 1
  fi
}

job_code="$(grep -vE '^[[:space:]]*(#|- name:)' <<<"$job_body" || true)"

require 'cargo test -p fathomdb-engine --features default-embedder' \
  'Rust real-engine default-embedder test runs after cache warming'
require 'fathomdb.linux-test-artifacts/v1' \
  'TypeScript real-engine suite verifies prebuilt debug N-API artifact manifest'
require 'shutil.copy2(node_file, pathlib.Path("src/ts") / node_file.name)' \
  'TypeScript real-engine suite stages verified debug N-API addon'
require "uv pip install --python .venv/bin/python -e 'src/python[dev]'" \
  'Python binding is installed from this checkout in shipped parity mode'
if [[ "$job_code" == *"npm run build:native:debug"* ]]; then
  printf 'FAIL default-embedder-tests must reuse prebuilt debug N-API instead of rebuilding\n' >&2
  exit 1
fi
printf 'PASS default-embedder-tests avoids redundant debug N-API rebuild\n'
if [[ "$job_code" == *"test-hooks"* ]]; then
  printf 'FAIL default-embedder-tests must keep shipped Python parity without test-hooks\n' >&2
  exit 1
fi
printf 'PASS default-embedder-tests preserves shipped Python parity (no test-hooks)\n'
require 'src/python/tests/test_use_default_embedder.py' \
  'Python default-embedder open contract runs against the warmed cache'
require 'src/python/tests/test_embed.py' \
  'Python default-embedder inference contract runs against the warmed cache'
require 'src/python/tests/test_functional_graph_arm.py::test_edge_body_enables_edge_fact_seeding' \
  'Python edge-body graph-arm seeding runs against the warmed cache'
require 'src/python/tests/test_slice20c_flush_barrier.py::test_a_no_embedder_session_leaves_an_enrolled_kinds_write_recoverable' \
  'Python no-embedder recovery runs against the warmed cache'

agent_python_block="$(awk '
  /^# Python$/ { in_python = 1 }
  in_python && /^# ledgerwatch / { exit }
  in_python { print }
' scripts/agent-test.sh)"
if [[ "$agent_python_block" == *'FATHOMDB_SKIP_NETWORK_TESTS=1'* ]]; then
  printf 'PASS generic heavy Python suite skips network-hitting model fixtures\n'
else
  printf 'FAIL generic heavy Python suite must set FATHOMDB_SKIP_NETWORK_TESTS=1\n' >&2
  exit 1
fi
