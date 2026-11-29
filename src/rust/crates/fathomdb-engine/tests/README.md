# `fathomdb-engine` Integration Tests

Integration tests in this directory use two layouts to balance fast Cargo
linking (`93` engine binaries instead of `323+`) against process-level
isolation:

## Where to put a new integration test

1. **Default — grouped crate (`tests/<group>/main.rs`):** Add new pure engine
   integration tests as a module inside the matching `tests/<group>/` crate
   (e.g. `default_core`, `default_slices`, `test_hooks_core`, `op_hooks_suite`,
   `migration_hooks_suite`). Grouping avoids compiling and linking a separate
   binary for every file.
2. **Exception — standalone binary (`tests/<name>.rs`):** Create a top-level
   `tests/<name>.rs` file **only** if the test mutates process-global state or
   requires its own OS process boundary:
   - Mutating environment variables (`std::env::set_var`, `std::env::remove_var`)
   - Calling `configure_runtime(...)` (process-wide runtime singleton)
   - Mutating process working directory (`std::env::set_current_dir`)
   - Unfiltered `current_exe()` self-spawning, `VmRSS` memory assertions,
     subreaper/GDB hooks, or close-reopen `flock` isolation across sibling spawns

`scripts/check-test-target-coverage.py` statically checks all grouped crates
under `tests/*/` (excluding `tests/support/` and `tests/fixtures/`) and fails
if a grouped module calls `set_var`, `remove_var`, `configure_runtime`, or
`set_current_dir`.

## Running a single test

```bash
# Standalone binary (tests/foo.rs):
cargo test -p fathomdb-engine --test foo

# Grouped module (tests/<group>/<module>.rs):
cargo test -p fathomdb-engine --test <group> <module>::

# Specific test function inside a grouped module:
cargo test -p fathomdb-engine --test default_core <module>::<test_fn> -- --exact
```
