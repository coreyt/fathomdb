# Contributor source map

Generated from tracked source; do not edit this page by hand.
Regenerate with `python3 scripts/generate-public-docs.py --write`.

Sources: [Cargo.toml](https://github.com/fathomadb/fathomdb/blob/release/0.8.34/Cargo.toml).

This index lists workspace owners and typed developer entry points.
For TDD, worktree isolation, verification, and release-state guidance,
see [Contributing](../contributing/index.md). Package versions are omitted.

## Rust workspace

| Package | Manifest |
| --- | --- |
| `fathomdb-inspector` | [src/inspector/Cargo.toml](https://github.com/fathomadb/fathomdb/blob/release/0.8.34/src/inspector/Cargo.toml) |
| `fathomdb` | [src/rust/crates/fathomdb/Cargo.toml](https://github.com/fathomadb/fathomdb/blob/release/0.8.34/src/rust/crates/fathomdb/Cargo.toml) |
| `fathomdb-cli` | [src/rust/crates/fathomdb-cli/Cargo.toml](https://github.com/fathomadb/fathomdb/blob/release/0.8.34/src/rust/crates/fathomdb-cli/Cargo.toml) |
| `fathomdb-embedder` | [src/rust/crates/fathomdb-embedder/Cargo.toml](https://github.com/fathomadb/fathomdb/blob/release/0.8.34/src/rust/crates/fathomdb-embedder/Cargo.toml) |
| `fathomdb-embedder-api` | [src/rust/crates/fathomdb-embedder-api/Cargo.toml](https://github.com/fathomadb/fathomdb/blob/release/0.8.34/src/rust/crates/fathomdb-embedder-api/Cargo.toml) |
| `fathomdb-engine` | [src/rust/crates/fathomdb-engine/Cargo.toml](https://github.com/fathomadb/fathomdb/blob/release/0.8.34/src/rust/crates/fathomdb-engine/Cargo.toml) |
| `fathomdb-mcp` | [src/rust/crates/fathomdb-mcp/Cargo.toml](https://github.com/fathomadb/fathomdb/blob/release/0.8.34/src/rust/crates/fathomdb-mcp/Cargo.toml) |
| `fathomdb-napi` | [src/rust/crates/fathomdb-napi/Cargo.toml](https://github.com/fathomadb/fathomdb/blob/release/0.8.34/src/rust/crates/fathomdb-napi/Cargo.toml) |
| `fathomdb-py` | [src/rust/crates/fathomdb-py/Cargo.toml](https://github.com/fathomadb/fathomdb/blob/release/0.8.34/src/rust/crates/fathomdb-py/Cargo.toml) |
| `fathomdb-query` | [src/rust/crates/fathomdb-query/Cargo.toml](https://github.com/fathomadb/fathomdb/blob/release/0.8.34/src/rust/crates/fathomdb-query/Cargo.toml) |
| `fathomdb-schema` | [src/rust/crates/fathomdb-schema/Cargo.toml](https://github.com/fathomadb/fathomdb/blob/release/0.8.34/src/rust/crates/fathomdb-schema/Cargo.toml) |
| `fathomdb-sdk` | [src/rust/crates/fathomdb-sdk/Cargo.toml](https://github.com/fathomadb/fathomdb/blob/release/0.8.34/src/rust/crates/fathomdb-sdk/Cargo.toml) |
| `fathomdb-tc5-benchmark` | [src/rust/crates/fathomdb-tc5-benchmark/Cargo.toml](https://github.com/fathomadb/fathomdb/blob/release/0.8.34/src/rust/crates/fathomdb-tc5-benchmark/Cargo.toml) |

## Python and TypeScript packages

| Language | Package | Manifest |
| --- | --- | --- |
| Python | `fathomdb` | [src/python/pyproject.toml](https://github.com/fathomadb/fathomdb/blob/release/0.8.34/src/python/pyproject.toml) |
| Python | `fathomdb-cli` | [src/python-cli/pyproject.toml](https://github.com/fathomadb/fathomdb/blob/release/0.8.34/src/python-cli/pyproject.toml) |
| Python | `fathomdb-mcp` | [src/python-mcp/pyproject.toml](https://github.com/fathomadb/fathomdb/blob/release/0.8.34/src/python-mcp/pyproject.toml) |
| TypeScript | `fathomdb` | [src/ts/package.json](https://github.com/fathomadb/fathomdb/blob/release/0.8.34/src/ts/package.json) |

## Typed developer entry points

| Verb | Script |
| --- | --- |
| `build` | [scripts/agent-build.sh](https://github.com/fathomadb/fathomdb/blob/release/0.8.34/scripts/agent-build.sh) |
| `lint` | [scripts/agent-lint.sh](https://github.com/fathomadb/fathomdb/blob/release/0.8.34/scripts/agent-lint.sh) |
| `typecheck` | [scripts/agent-typecheck.sh](https://github.com/fathomadb/fathomdb/blob/release/0.8.34/scripts/agent-typecheck.sh) |
| `test` | [scripts/agent-test.sh](https://github.com/fathomadb/fathomdb/blob/release/0.8.34/scripts/agent-test.sh) |
| `verify` | [scripts/agent-verify.sh](https://github.com/fathomadb/fathomdb/blob/release/0.8.34/scripts/agent-verify.sh) |

<!-- source-sha256: scripts/agent-build.sh bae6ec55fe6cd875141e56df1c4386a3ef6e99caf2ede309642cc30294eb1f94 -->
<!-- source-sha256: scripts/agent-lint.sh 2787b7f2fd867f0206d2f8b501ac8f5971d7a7803e253f6214b33c928de90591 -->
<!-- source-sha256: scripts/agent-typecheck.sh 69fb70dd1eb5bc161e543e094d02e5b0f8e83b6e1207d0a4aecbada5fdde98f0 -->
<!-- source-sha256: scripts/agent-test.sh 5094edb1977754f538004b00c8d2b2714784122a5bc407a709c5ffcc8da50600 -->
<!-- source-sha256: scripts/agent-verify.sh 276e66a9d721ae80dd854040838a50cb4364c9330f261cd6fdeca25fec3106d0 -->
