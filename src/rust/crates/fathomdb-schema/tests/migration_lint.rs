//! Rust-backed migration linter (`SM-AC-15`).
//!
//! Invoked directly by `scripts/agent-lint-migrations.sh` over the actual
//! macro-expanded `MIGRATIONS` and `UPGRADE_STEPS` arrays in `fathomdb-schema`.

use fathomdb_schema::{
    compute_step_checksum_sha256, lint_migrations, Migration, MigrationTier, StepMetadata,
    MIGRATIONS, SCHEMA_VERSION, UPGRADE_STEPS,
};

#[test]
fn live_migrations_and_upgrade_steps_pass_all_lint_invariants() {
    lint_migrations(MIGRATIONS, UPGRADE_STEPS)
        .unwrap_or_else(|errs| panic!("migration lint failed:\n{}", errs.join("\n")));
}

#[test]
fn linter_rejects_bad_checksum_non_contiguity_accretion_and_unannotated_insert_select() {
    // 1. Bad checksum
    let bad_sha = [StepMetadata {
        from_version: SCHEMA_VERSION - 1,
        to_version: SCHEMA_VERSION,
        id: "S-BAD-SHA",
        tier: MigrationTier::TierA,
        sql: "DROP TABLE IF EXISTS tmp_x;",
        rust_apply_version_tag: "v1",
        step_checksum_sha256: "0000000000000000000000000000000000000000000000000000000000000000",
        needs_projection_rebuild: false,
    }];
    let errs = lint_migrations(MIGRATIONS, &bad_sha).unwrap_err();
    assert!(errs.iter().any(|e| e.contains("step_checksum_sha256 mismatch")), "{errs:?}");

    // 2. Unannotated INSERT...SELECT on step > 39
    let bad_sql =
        "DROP TABLE IF EXISTS _old; INSERT INTO _fathomdb_open_state(key, value) SELECT 'k', 'v';";
    let bad_insert_sha = compute_step_checksum_sha256("S-BAD-INS", bad_sql, "v1");
    let bad_insert_sha_leaked: &'static str = Box::leak(bad_insert_sha.into_boxed_str());
    let bad_insert = [StepMetadata {
        from_version: SCHEMA_VERSION - 1,
        to_version: SCHEMA_VERSION,
        id: "S-BAD-INS",
        tier: MigrationTier::TierA,
        sql: bad_sql,
        rust_apply_version_tag: "v1",
        step_checksum_sha256: bad_insert_sha_leaked,
        needs_projection_rebuild: false,
    }];
    let errs = lint_migrations(MIGRATIONS, &bad_insert).unwrap_err();
    assert!(errs.iter().any(|e| e.contains("MIGRATION-INSERT-SELECT-ALLOW")), "{errs:?}");

    // 3. Annotated INSERT...SELECT on step > 39 is accepted (per-statement comment)
    let ok_sql = "DROP TABLE IF EXISTS _old;\n-- MIGRATION-INSERT-SELECT-ALLOW: intentional Tier-A reshape\nINSERT INTO _fathomdb_open_state(key, value) SELECT 'k', 'v';";
    let ok_sha = compute_step_checksum_sha256("S-OK-INS", ok_sql, "v1");
    let ok_sha_leaked: &'static str = Box::leak(ok_sha.into_boxed_str());
    let ok_insert = [StepMetadata {
        from_version: SCHEMA_VERSION - 1,
        to_version: SCHEMA_VERSION,
        id: "S-OK-INS",
        tier: MigrationTier::TierA,
        sql: ok_sql,
        rust_apply_version_tag: "v1",
        step_checksum_sha256: ok_sha_leaked,
        needs_projection_rebuild: false,
    }];
    lint_migrations(MIGRATIONS, &ok_insert).expect("annotated INSERT...SELECT must pass");

    // 4. Accretion violator in MIGRATIONS
    let mut bad_migrations = MIGRATIONS.to_vec();
    bad_migrations[SCHEMA_VERSION as usize - 1] = Migration {
        step_id: SCHEMA_VERSION,
        sql: "CREATE TABLE rogue_accretion(id INTEGER PRIMARY KEY);",
    };
    let errs = lint_migrations(&bad_migrations, UPGRADE_STEPS).unwrap_err();
    assert!(
        errs.iter().any(|e| e.contains("accretion") || e.contains("MIGRATIONS[step")),
        "{errs:?}"
    );
}
