//! Opaque authenticated resume cursor (`DataPlaneIntegrityCursorV1`) and
//! snapshot-drift fingerprint for `doctor data-plane-integrity --resume` /
//! `--unbounded` (`PR-04`).

use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::data_plane_integrity::{
    DataPlaneIntegrityCheckV1, DataPlaneIntegrityErrorReasonV1, DataPlaneIntegrityErrorV1,
};
use crate::errors::EngineError;
use crate::frozen_read::{hex_decode, hex_encode};

const CURSOR_PREFIX: &str = "fdbdpi1";
const CURSOR_VERSION: u32 = 1;
const CURSOR_MAX_BYTES: usize = 4 * 1024;
const CURSOR_MAC_DOMAIN: &[u8] = b"fathomdb.data-plane-integrity-cursor.v1\0";

/// Deterministic resume position across all 5 data-plane integrity checks.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) struct CursorPosition {
    /// Index into the sorted `request.checks` list.
    pub(crate) ci: u32,
    /// Subphase index within the active check.
    pub(crate) sp: u32,
    /// Last integer key (`write_cursor` or `rowid`).
    pub(crate) li: i64,
    /// Secondary integer hint (e.g. monotonic FTS5 `hint_rowid` for O(N) merge).
    #[serde(default)]
    pub(crate) li2: i64,
    /// First string key (`scope` or `entity_class`).
    pub(crate) ls1: String,
    /// Second string key (`dependency_id` or `attr_name`).
    pub(crate) ls2: String,
    /// Sub-item index within a row (e.g. receipt cursor array or edge endpoint).
    pub(crate) si: u32,
}

/// Snapshot fingerprint bound into every resume cursor so any mutation
/// (canonical write, `purge_inner`, `projection_worker` commit, or
/// `recompute_mean`) fails closed with `SnapshotDrifted`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) struct SnapshotFingerprint {
    pub(crate) observed_write_boundary: u64,
    pub(crate) dependency_generation: u64,
    pub(crate) projection_generation_id: String,
    pub(crate) visibility_generation: i64,
    pub(crate) visibility_state_nonce: String,
    pub(crate) global_struct_gen: i64,
    pub(crate) projection_cursor: i64,
    pub(crate) registry_digest: String,
    pub(crate) mean_vec_digest: String,
}

/// Canonical JSON payload authenticated inside `fdbdpi1.<hex>.<hex>`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) struct DataPlaneIntegrityCursorV1 {
    pub(crate) v: u32,
    pub(crate) db: String,
    pub(crate) checks: u32,
    pub(crate) eff: i64,
    pub(crate) fp: SnapshotFingerprint,
    pub(crate) pos: CursorPosition,
}

/// Compute a stable bitmask for the sorted requested check set.
pub(crate) fn checks_bitmask(checks: &[DataPlaneIntegrityCheckV1]) -> u32 {
    let mut mask = 0u32;
    for check in checks {
        let bit = match check {
            DataPlaneIntegrityCheckV1::DependencyChain => 1 << 0,
            DataPlaneIntegrityCheckV1::ActiveSearchableOrphans => 1 << 1,
            DataPlaneIntegrityCheckV1::ProjectionGeneration => 1 << 2,
            DataPlaneIntegrityCheckV1::MutationReadiness => 1 << 3,
            DataPlaneIntegrityCheckV1::EdgeEndpointIntegrity => 1 << 4,
        };
        mask |= bit;
    }
    mask
}

/// Load `(_fathomdb_database_id, _fathomdb_read_context_key)` from `_fathomdb_open_state`.
///
/// Fails closed if either row is missing or empty so cursors are never HMAC-keyed
/// with empty auth material.
pub(crate) fn load_cursor_auth_material(
    conn: &Connection,
) -> Result<(String, String), EngineError> {
    let db_id: String = conn
        .query_row(
            "SELECT value FROM _fathomdb_open_state WHERE key='_fathomdb_database_id'",
            [],
            |row| row.get(0),
        )
        .optional()
        .map_err(|_| EngineError::Storage)?
        .filter(|s: &String| !s.is_empty())
        .ok_or(EngineError::Storage)?;
    let key: String = conn
        .query_row(
            "SELECT value FROM _fathomdb_open_state WHERE key='_fathomdb_read_context_key'",
            [],
            |row| row.get(0),
        )
        .optional()
        .map_err(|_| EngineError::Storage)?
        .filter(|s: &String| !s.is_empty())
        .ok_or(EngineError::Storage)?;
    Ok((db_id, key))
}

/// Compute the full snapshot-drift fingerprint on the active read transaction.
pub(crate) fn compute_snapshot_fingerprint(
    conn: &Connection,
    observed_write_boundary: u64,
    dependency_generation: u64,
    projection_generation_id: &str,
) -> Result<SnapshotFingerprint, EngineError> {
    let (visibility_generation, visibility_state_nonce, global_struct_gen): (i64, String, i64) =
        conn.query_row(
            "SELECT generation, state_nonce, global_struct_gen \
             FROM _fathomdb_read_visibility_state WHERE singleton=1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()
        .map_err(|_| EngineError::Storage)?
        .unwrap_or((0, String::new(), 0));

    let projection_cursor = crate::projection_commit::load_projection_cursor(conn)
        .map_err(|_| EngineError::Storage)? as i64;

    let mut reg_hasher = Sha256::new();
    let mut stmt = conn
        .prepare(
            "SELECT name, roles, fts_tokenizer, vector_embedder, vector_declared, \
                    source, entity_class, vector_kinds \
             FROM _fathomdb_projection_registry \
             ORDER BY entity_class, name",
        )
        .map_err(|_| EngineError::Storage)?;
    let mut rows = stmt.query([]).map_err(|_| EngineError::Storage)?;
    while let Some(row) = rows.next().map_err(|_| EngineError::Storage)? {
        for idx in 0..8 {
            let val: Option<String> = match row.get_ref(idx).map_err(|_| EngineError::Storage)? {
                rusqlite::types::ValueRef::Null => None,
                rusqlite::types::ValueRef::Text(bytes) => {
                    Some(String::from_utf8_lossy(bytes).into_owned())
                }
                rusqlite::types::ValueRef::Integer(i) => Some(i.to_string()),
                rusqlite::types::ValueRef::Real(f) => Some(f.to_bits().to_string()),
                rusqlite::types::ValueRef::Blob(b) => Some(hex_encode(b)),
            };
            if let Some(s) = val {
                reg_hasher.update(s.as_bytes());
            }
            reg_hasher.update(b"\0");
        }
        reg_hasher.update(b"\n");
    }
    let registry_digest = hex_encode(reg_hasher.finalize().as_slice());

    let mut mean_hasher = Sha256::new();
    let mut stmt = conn
        .prepare(
            "SELECT name, revision, mean_vec FROM _fathomdb_embedder_profiles \
             ORDER BY name, revision",
        )
        .map_err(|_| EngineError::Storage)?;
    let mut rows = stmt.query([]).map_err(|_| EngineError::Storage)?;
    while let Some(row) = rows.next().map_err(|_| EngineError::Storage)? {
        let name: String = row.get(0).map_err(|_| EngineError::Storage)?;
        let rev: String = row.get(1).map_err(|_| EngineError::Storage)?;
        let mean: Option<Vec<u8>> = row.get(2).map_err(|_| EngineError::Storage)?;
        mean_hasher.update(name.as_bytes());
        mean_hasher.update(b"\0");
        mean_hasher.update(rev.as_bytes());
        mean_hasher.update(b"\0");
        if let Some(bytes) = mean {
            mean_hasher.update(&bytes);
        }
        mean_hasher.update(b"\n");
    }
    let mean_vec_digest = hex_encode(mean_hasher.finalize().as_slice());

    Ok(SnapshotFingerprint {
        observed_write_boundary,
        dependency_generation,
        projection_generation_id: projection_generation_id.to_string(),
        visibility_generation,
        visibility_state_nonce,
        global_struct_gen,
        projection_cursor,
        registry_digest,
        mean_vec_digest,
    })
}

/// Compute standard RFC 2104 HMAC-SHA256 over `domain || "\0" || payload_bytes`.
fn compute_cursor_mac(read_context_key: &str, payload_bytes: &[u8]) -> String {
    const BLOCK_SIZE: usize = 64;
    let key_bytes = read_context_key.as_bytes();
    let mut key_block = [0u8; BLOCK_SIZE];
    if key_bytes.len() > BLOCK_SIZE {
        let digest = Sha256::digest(key_bytes);
        key_block[..digest.len()].copy_from_slice(&digest);
    } else {
        key_block[..key_bytes.len()].copy_from_slice(key_bytes);
    }
    let mut ipad = [0x36u8; BLOCK_SIZE];
    let mut opad = [0x5cu8; BLOCK_SIZE];
    for i in 0..BLOCK_SIZE {
        ipad[i] ^= key_block[i];
        opad[i] ^= key_block[i];
    }
    let mut inner = Sha256::new();
    inner.update(ipad);
    inner.update(CURSOR_MAC_DOMAIN);
    inner.update(b"\0");
    inner.update(payload_bytes);
    let inner_digest = inner.finalize();

    let mut outer = Sha256::new();
    outer.update(opad);
    outer.update(inner_digest);
    hex_encode(outer.finalize().as_slice())
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

/// Encode and authenticate a [`DataPlaneIntegrityCursorV1`] into an opaque token.
pub(crate) fn encode_cursor(
    cursor: &DataPlaneIntegrityCursorV1,
    read_context_key: &str,
) -> Result<String, EngineError> {
    let payload_bytes = serde_json::to_vec(cursor).map_err(|_| EngineError::Storage)?;
    let mac = compute_cursor_mac(read_context_key, &payload_bytes);
    let hex_payload = hex_encode(&payload_bytes);
    Ok(format!("{CURSOR_PREFIX}.{hex_payload}.{mac}"))
}

fn malformed_cursor_error() -> EngineError {
    DataPlaneIntegrityErrorV1::new(DataPlaneIntegrityErrorReasonV1::CursorMalformed, "/resume")
        .into()
}

fn drifted_cursor_error() -> EngineError {
    DataPlaneIntegrityErrorV1::new(DataPlaneIntegrityErrorReasonV1::SnapshotDrifted, "/resume")
        .into()
}

/// Decode, authenticate, and validate a resume cursor token against the active
/// database, check mask, and snapshot fingerprint.
pub(crate) fn decode_and_verify_cursor(
    token: &str,
    read_context_key: &str,
    expected_db_id: &str,
    expected_checks_mask: u32,
    expected_fp: &SnapshotFingerprint,
) -> Result<DataPlaneIntegrityCursorV1, EngineError> {
    if token.is_empty() || token.len() > CURSOR_MAX_BYTES {
        return Err(malformed_cursor_error());
    }
    let mut parts = token.split('.');
    let prefix = parts.next().ok_or_else(malformed_cursor_error)?;
    let hex_payload = parts.next().ok_or_else(malformed_cursor_error)?;
    let mac = parts.next().ok_or_else(malformed_cursor_error)?;
    if parts.next().is_some() || prefix != CURSOR_PREFIX || mac.len() != 64 {
        return Err(malformed_cursor_error());
    }
    let payload_bytes = hex_decode(hex_payload).ok_or_else(malformed_cursor_error)?;
    let expected_mac = compute_cursor_mac(read_context_key, &payload_bytes);
    if !constant_time_eq(mac.as_bytes(), expected_mac.as_bytes()) {
        return Err(malformed_cursor_error());
    }
    let parsed: DataPlaneIntegrityCursorV1 =
        serde_json::from_slice(&payload_bytes).map_err(|_| malformed_cursor_error())?;
    if parsed.v != CURSOR_VERSION
        || parsed.db != expected_db_id
        || parsed.checks != expected_checks_mask
    {
        return Err(malformed_cursor_error());
    }
    if &parsed.fp != expected_fp {
        return Err(drifted_cursor_error());
    }
    Ok(parsed)
}

/// Early-exit signal for bounded resumable scans.
pub(crate) enum StepAbort {
    BudgetExhausted(CursorPosition),
    Error(EngineError),
}

impl From<EngineError> for StepAbort {
    fn from(err: EngineError) -> Self {
        Self::Error(err)
    }
}

/// Work-unit budget tracker shared across all 5 checks in one invocation.
pub(crate) struct StepBudget {
    pub(crate) max_work_units: u32,
    pub(crate) unbounded: bool,
    pub(crate) checked: u32,
}

impl StepBudget {
    pub(crate) fn new(max_work_units: u32, unbounded: bool) -> Self {
        Self { max_work_units, unbounded, checked: 0 }
    }

    /// Consume 1 work unit before processing `next_pos`. When bounded and the
    /// budget is already exhausted, returns `Err(StepAbort::BudgetExhausted(next_pos))`
    /// without dropping or double-counting `next_pos`.
    pub(crate) fn take(&mut self, next_pos: CursorPosition) -> Result<(), StepAbort> {
        if !self.unbounded && self.checked >= self.max_work_units {
            return Err(StepAbort::BudgetExhausted(next_pos));
        }
        self.checked = self.checked.saturating_add(1);
        Ok(())
    }
}

#[cfg(test)]
mod proptest_cursor {
    use super::*;
    use proptest::prelude::*;

    fn sample_fp(boundary: u64, vis_gen: i64, proj_cursor: i64) -> SnapshotFingerprint {
        SnapshotFingerprint {
            observed_write_boundary: boundary,
            dependency_generation: 3,
            projection_generation_id: "pgen1:0123456789abcdef0123456789abcdef".to_string(),
            visibility_generation: vis_gen,
            visibility_state_nonce: "nonce-1".to_string(),
            global_struct_gen: 7,
            projection_cursor: proj_cursor,
            registry_digest: "a".repeat(64),
            mean_vec_digest: "b".repeat(64),
        }
    }

    proptest! {
        #[test]
        fn prop_cursor_roundtrip_truncation_bitflip_and_drift(
            ci in 0u32..5,
            sp in 0u32..12,
            li in -1000i64..100_000i64,
            li2 in any::<i64>(),
            ls1 in "[a-z0-9_:-]{0,16}",
            ls2 in "[a-z0-9_:-]{0,16}",
            si in 0u32..16,
            checks in 1u32..32,
            eff in 1_700_000_000i64..1_900_000_000i64,
            boundary in 0u64..100_000u64,
            flip_idx in 0usize..512,
            trunc_ratio in 1usize..10,
        ) {
            let key = "test-read-context-key-0123456789abcdef";
            let db_id = "db-id-slice40";
            let fp = sample_fp(boundary, 11, 22);
            let cursor = DataPlaneIntegrityCursorV1 {
                v: CURSOR_VERSION,
                db: db_id.to_string(),
                checks,
                eff,
                fp: fp.clone(),
                pos: CursorPosition { ci, sp, li, li2, ls1, ls2, si },
            };
            let token = encode_cursor(&cursor, key).expect("encode");

            // 1. Round-trip succeeds.
            let decoded = decode_and_verify_cursor(&token, key, db_id, checks, &fp).expect("decode");
            prop_assert_eq!(decoded, cursor);

            // 2. Prefix truncation fails closed with CursorMalformed.
            let cut = (token.len() * trunc_ratio) / 10;
            if cut < token.len() {
                let err = decode_and_verify_cursor(&token[..cut], key, db_id, checks, &fp).unwrap_err();
                prop_assert!(matches!(
                    err,
                    EngineError::DataPlaneIntegrity(ref e)
                        if e.reason == DataPlaneIntegrityErrorReasonV1::CursorMalformed
                ));
            }

            // 3. Single-byte bit-flip fails closed with CursorMalformed.
            let mut bytes = token.as_bytes().to_vec();
            let pos = flip_idx % bytes.len();
            bytes[pos] = if bytes[pos] == b'a' { b'b' } else { b'a' };
            if let Ok(corrupted) = String::from_utf8(bytes) {
                if corrupted != token {
                    let err = decode_and_verify_cursor(&corrupted, key, db_id, checks, &fp).unwrap_err();
                    prop_assert!(matches!(
                        err,
                        EngineError::DataPlaneIntegrity(ref e)
                            if e.reason == DataPlaneIntegrityErrorReasonV1::CursorMalformed
                    ));
                }
            }

            // 4. Checks-mask mismatch fails closed with CursorMalformed.
            let other_checks = checks ^ 1;
            let err = decode_and_verify_cursor(&token, key, db_id, other_checks, &fp).unwrap_err();
            prop_assert!(matches!(
                err,
                EngineError::DataPlaneIntegrity(ref e)
                    if e.reason == DataPlaneIntegrityErrorReasonV1::CursorMalformed
            ));

            // 5. Snapshot drift fails closed with SnapshotDrifted.
            let drifted_fp = sample_fp(boundary, 12, 22);
            let err = decode_and_verify_cursor(&token, key, db_id, checks, &drifted_fp).unwrap_err();
            prop_assert!(matches!(
                err,
                EngineError::DataPlaneIntegrity(ref e)
                    if e.reason == DataPlaneIntegrityErrorReasonV1::SnapshotDrifted
            ));
        }
    }
}
