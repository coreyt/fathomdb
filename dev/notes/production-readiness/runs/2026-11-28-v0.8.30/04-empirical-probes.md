---
title: FathomDB 0.8.30 Empirical Probe Execution Log
status: SNAPSHOT
date: 2026-11-28
target_version: 0.8.30
target_commit: 2d0132a1b
---

# Empirical Probe Execution Log (`0.8.30`, `2d0132a1b`)

Executed directly on `main` (`2d0132a1b1d9643fe4cdf75d7750df9dee5a8ba1`) on 2026-11-28 in a read-only/sandboxed shell (`--offline`, no checkout mutation).

## Commands Executed

```bash
# 1. Lexical tokenization & FTS5 literal property tests
cargo test -p fathomdb-query --offline --quiet

# 2. Core engine rubric probes (crash/corruption open, schema compat, FTS5 injection,
#    GDPR raw-byte erasure, pre-KNN filter recall, frozen pagination, constrained graph,
#    SIGKILL + SQLITE_FULL fault injection, WAL truncation, write boundary atomicity)
cargo test -p fathomdb-engine --offline --features "operator test-hooks" \
  --test durability_open_path \
  --test compatibility \
  --test fts5_injection_safety \
  --test erasure_completeness \
  --test pr_g10_filtered_knn \
  --test slice45_pagination \
  --test slice60_graph_expand \
  --test slice135_robustness_first \
  --test truncate_wal \
  --test write_boundary_atomicity \
  --quiet

# 3. SDK shared conformance, MCP read-only/admission, and CLI integrity/recovery
cargo test -p fathomdb-sdk --offline --test slice55_shared_behavior --test behavior --quiet
cargo test -p fathomdb-mcp --offline --test readonly --test admission --quiet
cargo test -p fathomdb-cli --offline --test slice30_operator_integrity_cli --test recovery_cli --quiet
```

## Results Summary

| Crate | Test Suites | Passed | Failed | Ignored | Notes |
| :--- | :--- | ---: | ---: | ---: | :--- |
| `fathomdb-query` | Unit + proptest | 30 | 0 | 0 | 0.07s |
| `fathomdb-engine` | 10 integration suites (`operator test-hooks`) | 110 | 0 | 3 | `compatibility`: 9, `durability_open_path`: 13 (+1 ignored), `erasure_completeness`: 11, `fts5_injection_safety`: 2, `pr_g10_filtered_knn`: 6, `slice135_robustness_first`: 5 (+2 ignored), `slice45_pagination`: 15, `slice60_graph_expand`: 19, `truncate_wal`: 15, `write_boundary_atomicity`: 15 |
| `fathomdb-sdk` | `behavior`, `slice55_shared_behavior` | 32 | 0 | 0 | 29 + 3 |
| `fathomdb-mcp` | `admission`, `readonly` | 31 | 0 | 0 | 30 + 1 |
| `fathomdb-cli` | `recovery_cli`, `slice30_operator_integrity_cli` | 30 | 0 | 7 | 16 (+7 CLI placeholder `#[ignore]`) + 14 |
| **Total** | **17 targeted probe suites** | **233** | **0** | **10** | Exit code `0` on all commands |

## Additional Environment Observations

- `.venv/bin/python` in the main checkout carried an older compiled `_fathomdb.abi3.so` missing `CudaContextLostError` (`ImportError` on `import fathomdb`); Python binding probes were therefore audited from source (`src/python/`) and CI/release receipts rather than mutating `.venv`.
- Latest commit on `main` (`2d0132a1b`, 2026-11-22) placed logical export and repo hygiene/hotspot splits into future `dev/plans/0.8.32`–`0.8.35` planning docs.
