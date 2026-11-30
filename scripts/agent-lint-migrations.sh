#!/usr/bin/env bash
# Rust-backed migration linter (`SM-AC-15`): validates the actual macro-expanded
# `MIGRATIONS` and `UPGRADE_STEPS` arrays in `fathomdb-schema` plus 1:1
# exhaustiveness against `fathomdb-engine::migration_runner::ENGINE_STEPS`.
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$REPO_ROOT"

cargo test --locked -q -p fathomdb-schema --test migration_lint
cargo test --locked -q -p fathomdb-engine --lib migration_runner::tests::engine_steps_bijection_with_schema_upgrade_steps
echo "ok    agent-lint-migrations: schema lint + engine bijection verified"
