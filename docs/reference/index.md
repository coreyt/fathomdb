# Reference

Reference for FathomDB **0.8.34** (publication pending; newest published
release: `0.8.32`). Field spellings and type-level details are
authoritative in the interface specs (`dev/interfaces/README.md`, shared
capability contracts under `dev/interfaces/contracts/`, and language/surface
deltas `dev/interfaces/{python,typescript,rust-sdk,rust,cli,mcp,mcp-tools,wire}.md`);
this section is the client-facing view.

- [Python API](python-api.md) — `Engine`, `admin`, governed reads,
  data-plane additions, data shapes, and instrumentation methods.
- [TypeScript API](typescript-api.md) — Promise-based `Engine`, `admin`,
  governed reads, data-plane additions, data shapes, and instrumentation.
- [Rust SDK](rust-sdk.md) — `fathomdb-sdk`, the Rust peer of the Python and
  TypeScript SDKs (`0.8.34`).
- [Rust API](rust-api.md) — facade model, Engine methods, public carrier
  families, feature boundary, and links to generated rustdoc.
- [CLI](cli.md) — `fathomdb doctor` + `fathomdb recover` + `fathomdb migrate` +
  `fathomdb export` / `fathomdb import` verbs, flag spelling, exit-code classes,
  JSON output shape.
- [MCP Server](mcp.md) — `fathomdb-mcp` stdio launch, JSON config, `SC-01`–`SC-10`
  startup conflict matrix, 7/9-tool surface, error classes, and Rust `Adapter` API.
- [Errors](errors.md) — the shared typed error taxonomy, base class,
  triggers, structured payloads, and recovery hint codes.
- [Config](config.md) — `EngineConfig` knobs (Python snake_case + TS
  camelCase column).

Item-level Rust API documentation is published at `docs.rs/fathomdb`; the page
above explains how that generated surface maps to FathomDB's governed facade.

## Known limitations

These are documented gaps in the release surface:

- Published performance evidence is not a general latency SLA; see
  [compatibility § performance posture](../compatibility/index.md).
- `SearchFilter.status` has only an empty-string projected sentinel; `status=""`
  can match those rows while nonempty status values cannot. Missing vector
  metadata fails status/time predicates. Time is inclusive projection time.
- Caller-supplied engine embedders are unsupported before 1.x across all SDKs;
  production admission selects the pinned built-in default provider or none.

The generated [SDK operation map](../generated/sdk-operation-map.md) indexes
matching names and owners across the three languages. Detailed signatures,
options, results and errors remain in the reference pages above.
