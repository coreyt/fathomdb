//! Byte-bounded, streaming, resumable implementations of all 5 data-plane
//! integrity checks (`PR-04`).
//!
//! Every scan streams 1 row at a time (`LIMIT 1` via `prepare_cached`) so
//! memory stays strictly `O(1)` (`VmHWM <= 16 MiB` even on multi-100 MiB
//! stores with large bodies) and every check can pause/resume at any row
//! boundary without dropping or double-counting work units or findings.

#![allow(clippy::type_complexity)]

use super::*;
use crate::data_plane_integrity_cursor::{
    checks_bitmask, compute_snapshot_fingerprint, decode_and_verify_cursor, encode_cursor,
    load_cursor_auth_material, CursorPosition, DataPlaneIntegrityCursorV1, StepAbort, StepBudget,
};

fn push_step_finding(
    findings: &mut Vec<DataPlaneIntegrityFindingV1>,
    item: DataPlaneIntegrityFindingV1,
    max_findings: u32,
) -> Result<(), StepAbort> {
    push_finding(findings, item, max_findings).map_err(StepAbort::Error)
}

fn load_registry_snapshot(
    connection: &Connection,
) -> Result<BTreeMap<(crate::PropertyEntityClass, String), crate::StoredProjection>, EngineError> {
    let mut stmt = connection
        .prepare(
            "SELECT entity_class, name FROM _fathomdb_projection_registry \
             ORDER BY entity_class, name",
        )
        .map_err(|_| EngineError::Storage)?;
    let keys = stmt
        .query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))
        .map_err(|_| EngineError::Storage)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|_| EngineError::Storage)?;
    let mut snapshot = BTreeMap::new();
    for (ec_raw, name) in keys {
        let ec = crate::PropertyEntityClass::parse(&ec_raw).ok_or(EngineError::Storage)?;
        let stored = crate::load_projection_registry_row(connection, ec, &name)
            .map_err(|_| EngineError::Storage)?
            .ok_or(EngineError::Storage)?;
        snapshot.insert((ec, name), stored);
    }
    Ok(snapshot)
}

fn run_dependency_chain(
    connection: &Connection,
    ci: u32,
    resume_pos: Option<&CursorPosition>,
    max_findings: u32,
    budget: &mut StepBudget,
    findings: &mut Vec<DataPlaneIntegrityFindingV1>,
) -> Result<u32, StepAbort> {
    super::dependency_findings_resumable(connection, ci, resume_pos, max_findings, budget, findings)
}

fn find_body_fts_rows(
    connection: &Connection,
    table_name: &str,
    cursor: i64,
    hint_rowid: &mut i64,
    hint_started: &mut bool,
) -> Result<Vec<(Option<String>, Option<String>)>, EngineError> {
    let next_ge_sql = format!(
        "SELECT rowid, write_cursor, body, kind FROM {table_name} \
         WHERE rowid >= ?1 ORDER BY rowid LIMIT 1"
    );
    let next_gt_sql = format!(
        "SELECT rowid, write_cursor, body, kind FROM {table_name} \
         WHERE rowid > ?1 ORDER BY rowid LIMIT 1"
    );
    // Advance monotonic O(N) hint pointer while physical write_cursor < cursor.
    loop {
        let sql = if *hint_started { &next_gt_sql } else { &next_ge_sql };
        let row: Option<(Option<i64>, Option<i64>, Option<String>, Option<String>)> = connection
            .prepare_cached(sql)
            .map_err(|_| EngineError::Storage)?
            .query_row([*hint_rowid], |r| {
                Ok((integer_value(r, 0), integer_value(r, 1), text_value(r, 2), text_value(r, 3)))
            })
            .optional()
            .map_err(|_| EngineError::Storage)?;
        let Some((Some(rid), p_wc, p_body, p_kind)) = row else {
            break;
        };
        match p_wc {
            Some(wc) if wc < cursor => {
                *hint_rowid = rid;
                *hint_started = true;
                continue;
            }
            Some(wc) if wc == cursor => {
                *hint_rowid = rid;
                *hint_started = true;
                // Check if the immediately following row also has the same write_cursor (duplicate).
                let mut results = vec![(p_body, p_kind)];
                loop {
                    let dup: Option<(Option<i64>, Option<i64>, Option<String>, Option<String>)> =
                        connection
                            .prepare_cached(&next_gt_sql)
                            .map_err(|_| EngineError::Storage)?
                            .query_row([*hint_rowid], |r| {
                                Ok((
                                    integer_value(r, 0),
                                    integer_value(r, 1),
                                    text_value(r, 2),
                                    text_value(r, 3),
                                ))
                            })
                            .optional()
                            .map_err(|_| EngineError::Storage)?;
                    if let Some((Some(rid2), Some(wc2), b2, k2)) = dup {
                        if wc2 == cursor {
                            *hint_rowid = rid2;
                            results.push((b2, k2));
                            continue;
                        }
                    }
                    break;
                }
                return Ok(results);
            }
            _ => {
                // Physical pointer is ahead (or malformed): fall back to exact lookup
                // only for this rare missing/out-of-order row.
                break;
            }
        }
    }
    let fallback_sql =
        format!("SELECT body, kind FROM {table_name} WHERE write_cursor = ?1 LIMIT 2");
    let mut stmt = connection.prepare_cached(&fallback_sql).map_err(|_| EngineError::Storage)?;
    let rows = stmt
        .query_map([cursor], |r| Ok((text_value(r, 0), text_value(r, 1))))
        .map_err(|_| EngineError::Storage)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|_| EngineError::Storage)?;
    Ok(rows)
}

fn dense_authority_enabled(connection: &Connection) -> Result<bool, EngineError> {
    connection
        .prepare_cached(
            "SELECT EXISTS(SELECT 1 FROM _fathomdb_projection_registry WHERE vector_declared != 0) \
             OR EXISTS(SELECT 1 FROM _fathomdb_vector_kinds)",
        )
        .map_err(|_| EngineError::Storage)?
        .query_row([], |r| r.get::<_, bool>(0))
        .map_err(|_| EngineError::Storage)
}

fn find_property_fts_rows(
    connection: &Connection,
    cursor: i64,
    attr_name: &str,
    hint_rowid: &mut i64,
    hint_started: &mut bool,
) -> Result<Vec<Option<String>>, EngineError> {
    const NEXT_GE_SQL: &str = "SELECT rowid, write_cursor, attr_name, attr_value \
                               FROM property_search_index \
                               WHERE rowid >= ?1 ORDER BY rowid LIMIT 1";
    const NEXT_GT_SQL: &str = "SELECT rowid, write_cursor, attr_name, attr_value \
                               FROM property_search_index \
                               WHERE rowid > ?1 ORDER BY rowid LIMIT 1";
    // Advance monotonic O(N) hint pointer while physical write_cursor < cursor.
    let mut results = Vec::new();
    let mut matched_cursor = false;
    loop {
        let sql = if *hint_started { NEXT_GT_SQL } else { NEXT_GE_SQL };
        let row: Option<(Option<i64>, Option<i64>, Option<String>, Option<String>)> = connection
            .prepare_cached(sql)
            .map_err(|_| EngineError::Storage)?
            .query_row([*hint_rowid], |r| {
                Ok((integer_value(r, 0), integer_value(r, 1), text_value(r, 2), text_value(r, 3)))
            })
            .optional()
            .map_err(|_| EngineError::Storage)?;
        let Some((Some(rid), p_wc, p_attr, p_val)) = row else {
            break;
        };
        match p_wc {
            Some(wc) if wc < cursor => {
                *hint_rowid = rid;
                *hint_started = true;
                continue;
            }
            Some(wc) if wc == cursor => {
                *hint_rowid = rid;
                *hint_started = true;
                matched_cursor = true;
                if p_attr.as_deref() == Some(attr_name) {
                    results.push(p_val);
                }
                continue;
            }
            _ => {
                break;
            }
        }
    }
    if matched_cursor && !results.is_empty() {
        return Ok(results);
    }
    let mut stmt = connection
        .prepare_cached(
            "SELECT attr_value FROM property_search_index \
             WHERE write_cursor=?1 AND attr_name=?2 LIMIT 2",
        )
        .map_err(|_| EngineError::Storage)?;
    let rows = stmt
        .query_map(rusqlite::params![cursor, attr_name], |r| Ok(text_value(r, 0)))
        .map_err(|_| EngineError::Storage)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|_| EngineError::Storage)?;
    Ok(rows)
}

#[allow(clippy::too_many_arguments)]
fn check_body_fts_canonical_to_physical(
    connection: &Connection,
    ci: u32,
    sp: u32,
    table_name: &str,
    missing_code: DataPlaneIntegrityFindingCodeV1,
    effective_at_epoch_s: i64,
    start_cursor: i64,
    start_hint_rowid: i64,
    start_hint_started: bool,
    check_dense: bool,
    max_findings: u32,
    budget: &mut StepBudget,
    findings: &mut Vec<DataPlaneIntegrityFindingV1>,
) -> Result<(), StepAbort> {
    let mut after_cursor = start_cursor;
    let mut hint_rowid = start_hint_rowid;
    let mut hint_started = start_hint_started;
    loop {
        let next_row: Option<(Option<i64>, Option<String>, Option<String>, Option<String>)> =
            connection
                .prepare_cached(NODE_BODY_OWNER_QUERY)
                .map_err(|_| EngineError::Storage)?
                .query_row(rusqlite::params![after_cursor, 1_i64], |row| {
                    Ok((
                        integer_value(row, 0),
                        text_value(row, 1),
                        text_value(row, 2),
                        text_value(row, 3),
                    ))
                })
                .optional()
                .map_err(|_| EngineError::Storage)?;
        let Some((cursor_opt, revision, body, kind)) = next_row else {
            break;
        };
        budget.take(CursorPosition {
            ci,
            sp,
            li: after_cursor,
            li2: hint_rowid,
            si: u32::from(hint_started),
            ..CursorPosition::default()
        })?;
        let Some(cursor) = cursor_opt else {
            let item = finding(
                DataPlaneIntegrityFindingCodeV1::SearchProjectionIdentityMismatch,
                DataPlaneIntegritySeverityV1::Error,
            );
            push_step_finding(findings, item, max_findings)?;
            break;
        };
        after_cursor = cursor;

        if owner_retention_at(
            connection,
            "node",
            cursor,
            effective_at_epoch_s,
            RetentionPurpose::Body,
        )? == OwnerRetention::RequiredMembership
        {
            let phys = find_body_fts_rows(
                connection,
                table_name,
                cursor,
                &mut hint_rowid,
                &mut hint_started,
            )?;
            if phys.is_empty() {
                let mut item = finding(missing_code, DataPlaneIntegritySeverityV1::Critical);
                item.write_cursor = u64::try_from(cursor).ok();
                item.artifact_revision_ids = revision.iter().cloned().collect();
                push_step_finding(findings, item, max_findings)?;
            } else if phys.len() != 1
                || phys[0].0.as_ref() != body.as_ref()
                || phys[0].1.as_ref() != kind.as_ref()
                || body.is_none()
                || kind.is_none()
            {
                let mut item = finding(
                    DataPlaneIntegrityFindingCodeV1::SearchProjectionIdentityMismatch,
                    DataPlaneIntegritySeverityV1::Error,
                );
                item.write_cursor = u64::try_from(cursor).ok();
                item.artifact_revision_ids = revision.iter().cloned().collect();
                push_step_finding(findings, item, max_findings)?;
            }
        }

        if check_dense {
            if let Ok(cursor_u64) = u64::try_from(cursor) {
                if owner_retention_at(
                    connection,
                    "node",
                    cursor,
                    effective_at_epoch_s,
                    RetentionPurpose::Dense { required: true },
                )? == OwnerRetention::RequiredMembership
                    && crate::projection_generation::dense_member_kind_at(
                        connection,
                        cursor_u64,
                        effective_at_epoch_s,
                    )?
                    .is_some()
                    && crate::projection_generation::physical_member_completion_at(
                        connection,
                        cursor_u64,
                        effective_at_epoch_s,
                        crate::ProjectionRuntimeStateV1::Absent,
                    )
                    .is_err()
                {
                    let (terminal, sidecar, physical, span): (bool, bool, bool, bool) =
                        if vector_default_table_exists(connection)? {
                            connection
                                .prepare_cached(
                                    "SELECT \
                                       EXISTS(SELECT 1 FROM _fathomdb_projection_terminal WHERE write_cursor=?1),\
                                       EXISTS(SELECT 1 FROM _fathomdb_vector_rows WHERE write_cursor=?1),\
                                       EXISTS(SELECT 1 FROM vector_default WHERE rowid=?1),\
                                       EXISTS(SELECT 1 FROM _fathomdb_vector_spans WHERE vector_rowid=?1 OR write_cursor=?1)",
                                )
                                .map_err(|_| EngineError::Storage)?
                                .query_row([cursor], |row| {
                                    Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
                                })
                                .map_err(|_| EngineError::Storage)?
                        } else {
                            connection
                                .prepare_cached(
                                    "SELECT \
                                       EXISTS(SELECT 1 FROM _fathomdb_projection_terminal WHERE write_cursor=?1),\
                                       EXISTS(SELECT 1 FROM _fathomdb_vector_rows WHERE write_cursor=?1),\
                                       0,\
                                       EXISTS(SELECT 1 FROM _fathomdb_vector_spans WHERE vector_rowid=?1 OR write_cursor=?1)",
                                )
                                .map_err(|_| EngineError::Storage)?
                                .query_row([cursor], |row| {
                                    Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
                                })
                                .map_err(|_| EngineError::Storage)?
                        };
                    let present = u8::from(terminal)
                        + u8::from(sidecar)
                        + u8::from(physical)
                        + u8::from(span);
                    let mut item = finding(
                        if (1..4).contains(&present) {
                            DataPlaneIntegrityFindingCodeV1::DenseProjectionPartial
                        } else {
                            DataPlaneIntegrityFindingCodeV1::DenseProjectionIdentityMismatch
                        },
                        DataPlaneIntegritySeverityV1::Error,
                    );
                    item.write_cursor = Some(cursor_u64);
                    item.artifact_revision_ids = revision.into_iter().collect();
                    push_step_finding(findings, item, max_findings)?;
                }
            }
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn check_body_fts_physical_to_canonical(
    connection: &Connection,
    ci: u32,
    sp: u32,
    table_name: &str,
    entity_class: &'static str,
    effective_at_epoch_s: i64,
    start_rowid: i64,
    start_has_rowid: bool,
    start_max_cursor: Option<i64>,
    max_findings: u32,
    budget: &mut StepBudget,
    findings: &mut Vec<DataPlaneIntegrityFindingV1>,
) -> Result<(), StepAbort> {
    let mut after_rowid = start_rowid;
    let mut has_rowid = start_has_rowid;
    let mut max_cursor: Option<i64> = start_max_cursor;
    let mut prev_cursor: Option<i64> = if has_rowid {
        connection
            .prepare_cached(&format!("SELECT write_cursor FROM {table_name} WHERE rowid = ?1"))
            .map_err(|_| EngineError::Storage)?
            .query_row([after_rowid], |row| Ok(integer_value(row, 0)))
            .optional()
            .map_err(|_| EngineError::Storage)?
            .flatten()
    } else {
        None
    };
    let scan_ge_sql = format!(
        "SELECT rowid, write_cursor, body, kind FROM {table_name} \
         WHERE rowid >= ?1 ORDER BY rowid LIMIT 1"
    );
    let scan_gt_sql = format!(
        "SELECT rowid, write_cursor, body, kind FROM {table_name} \
         WHERE rowid > ?1 ORDER BY rowid LIMIT 1"
    );
    let dup_check_sql =
        format!("SELECT EXISTS(SELECT 1 FROM {table_name} WHERE write_cursor = ?1 AND rowid < ?2)");
    loop {
        let scan_sql = if has_rowid { &scan_gt_sql } else { &scan_ge_sql };
        let next_row: Option<(Option<i64>, Option<i64>, Option<String>, Option<String>)> =
            connection
                .prepare_cached(scan_sql)
                .map_err(|_| EngineError::Storage)?
                .query_row([after_rowid], |row| {
                    Ok((
                        integer_value(row, 0),
                        integer_value(row, 1),
                        text_value(row, 2),
                        text_value(row, 3),
                    ))
                })
                .optional()
                .map_err(|_| EngineError::Storage)?;
        let Some((rowid_opt, cursor_opt, body, kind)) = next_row else {
            break;
        };
        budget.take(CursorPosition {
            ci,
            sp,
            li: after_rowid,
            li2: max_cursor.unwrap_or(FIRST_SQLITE_ROWID),
            si: u32::from(has_rowid),
            ..CursorPosition::default()
        })?;
        let Some(rowid) = rowid_opt else {
            let item = finding(
                DataPlaneIntegrityFindingCodeV1::SearchProjectionIdentityMismatch,
                DataPlaneIntegritySeverityV1::Error,
            );
            push_step_finding(findings, item, max_findings)?;
            break;
        };
        after_rowid = rowid;
        has_rowid = true;
        let Some(cursor) = cursor_opt.filter(|c| *c >= 0) else {
            let item = finding(
                DataPlaneIntegrityFindingCodeV1::SearchProjectionIdentityMismatch,
                DataPlaneIntegritySeverityV1::Error,
            );
            push_step_finding(findings, item, max_findings)?;
            continue;
        };

        let retention = owner_retention_at(
            connection,
            entity_class,
            cursor,
            effective_at_epoch_s,
            RetentionPurpose::Body,
        )?;
        let out_of_order = max_cursor.is_some_and(|m| cursor <= m);
        let is_adjacent_dup = prev_cursor == Some(cursor);
        max_cursor = Some(max_cursor.map_or(cursor, |m| m.max(cursor)));
        prev_cursor = Some(cursor);
        if retention == OwnerRetention::RequiredMembership {
            // Phase 1 (`find_body_fts_rows`) already verified body/kind equality and
            // adjacent duplicate rows. Report ONLY non-adjacent out-of-order duplicates
            // here so adjacent duplicates are never double-reported (2x).
            if out_of_order && !is_adjacent_dup {
                let has_earlier_dup: bool = connection
                    .prepare_cached(&dup_check_sql)
                    .map_err(|_| EngineError::Storage)?
                    .query_row(rusqlite::params![cursor, rowid], |r| r.get::<_, bool>(0))
                    .map_err(|_| EngineError::Storage)?;
                if has_earlier_dup {
                    let mut item = finding(
                        DataPlaneIntegrityFindingCodeV1::SearchProjectionIdentityMismatch,
                        DataPlaneIntegritySeverityV1::Error,
                    );
                    item.write_cursor = u64::try_from(cursor).ok();
                    push_step_finding(findings, item, max_findings)?;
                }
            }
            continue;
        }
        if let Some(item) = body_residue_finding(
            connection,
            entity_class,
            cursor,
            body.as_deref(),
            kind.as_deref(),
            effective_at_epoch_s,
        )? {
            push_step_finding(findings, item, max_findings)?;
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn check_dense_physical_table(
    connection: &Connection,
    ci: u32,
    sp: u32,
    table_idx: u32,
    effective_at_epoch_s: i64,
    start_rowid: i64,
    start_has_rowid: bool,
    for_generation_check: bool,
    generation_id: Option<&str>,
    max_findings: u32,
    budget: &mut StepBudget,
    findings: &mut Vec<DataPlaneIntegrityFindingV1>,
) -> Result<(), StepAbort> {
    let mut after_rowid = start_rowid;
    let mut has_rowid = start_has_rowid;
    let (scan_ge_sql, scan_gt_sql) = match table_idx {
        0 => (
            "SELECT rowid, write_cursor FROM _fathomdb_projection_terminal WHERE rowid >= ?1 ORDER BY rowid LIMIT 1",
            "SELECT rowid, write_cursor FROM _fathomdb_projection_terminal WHERE rowid > ?1 ORDER BY rowid LIMIT 1",
        ),
        1 => (
            "SELECT rowid, write_cursor FROM _fathomdb_vector_rows WHERE rowid >= ?1 ORDER BY rowid LIMIT 1",
            "SELECT rowid, write_cursor FROM _fathomdb_vector_rows WHERE rowid > ?1 ORDER BY rowid LIMIT 1",
        ),
        2 => (
            "SELECT vector_rowid, write_cursor FROM _fathomdb_vector_spans WHERE vector_rowid >= ?1 ORDER BY vector_rowid LIMIT 1",
            "SELECT vector_rowid, write_cursor FROM _fathomdb_vector_spans WHERE vector_rowid > ?1 ORDER BY vector_rowid LIMIT 1",
        ),
        _ => {
            if !vector_default_table_exists(connection)? {
                return Ok(());
            }
            (
                "SELECT rowid, rowid FROM vector_default WHERE rowid >= ?1 ORDER BY rowid LIMIT 1",
                "SELECT rowid, rowid FROM vector_default WHERE rowid > ?1 ORDER BY rowid LIMIT 1",
            )
        }
    };

    loop {
        let scan_sql = if has_rowid { scan_gt_sql } else { scan_ge_sql };
        let next_row: Option<(Option<i64>, Option<i64>)> = connection
            .prepare_cached(scan_sql)
            .map_err(|_| EngineError::Storage)?
            .query_row([after_rowid], |row| Ok((integer_value(row, 0), integer_value(row, 1))))
            .optional()
            .map_err(|_| EngineError::Storage)?;
        let Some((rowid_opt, cursor_opt)) = next_row else {
            break;
        };
        budget.take(CursorPosition {
            ci,
            sp,
            li: after_rowid,
            si: u32::from(has_rowid),
            ..CursorPosition::default()
        })?;
        let Some(rowid) = rowid_opt else {
            let mut item = finding(
                if for_generation_check {
                    DataPlaneIntegrityFindingCodeV1::ProjectionMemberCorrupt
                } else {
                    DataPlaneIntegrityFindingCodeV1::DenseProjectionIdentityMismatch
                },
                DataPlaneIntegritySeverityV1::Error,
            );
            if let Some(gen_id) = generation_id {
                item.projection_generation_id = Some(gen_id.to_string());
            }
            push_step_finding(findings, item, max_findings)?;
            break;
        };
        after_rowid = rowid;
        has_rowid = true;
        let Some(cursor) =
            cursor_opt.filter(|c| *c >= 0 && rowid >= 0 && (table_idx >= 2 || rowid == *c))
        else {
            let mut item = finding(
                if for_generation_check {
                    DataPlaneIntegrityFindingCodeV1::ProjectionMemberCorrupt
                } else {
                    DataPlaneIntegrityFindingCodeV1::DenseProjectionIdentityMismatch
                },
                DataPlaneIntegritySeverityV1::Error,
            );
            if let Some(gen_id) = generation_id {
                item.projection_generation_id = Some(gen_id.to_string());
            }
            push_step_finding(findings, item, max_findings)?;
            continue;
        };

        // Deduplicate across the 4 dense tables without any BTreeSet in RAM:
        // process each cursor only in the FIRST table where it appears.
        let seen_earlier = match table_idx {
            0 => false,
            1 => connection
                .prepare_cached(
                    "SELECT EXISTS(SELECT 1 FROM _fathomdb_projection_terminal WHERE write_cursor=?1)",
                )
                .map_err(|_| EngineError::Storage)?
                .query_row([cursor], |r| r.get::<_, bool>(0))
                .map_err(|_| EngineError::Storage)?,
            2 => connection
                .prepare_cached(
                    "SELECT EXISTS(SELECT 1 FROM _fathomdb_projection_terminal WHERE write_cursor=?1) \
                     OR EXISTS(SELECT 1 FROM _fathomdb_vector_rows WHERE write_cursor=?1)",
                )
                .map_err(|_| EngineError::Storage)?
                .query_row([cursor], |r| r.get::<_, bool>(0))
                .map_err(|_| EngineError::Storage)?,
            _ => connection
                .prepare_cached(
                    "SELECT EXISTS(SELECT 1 FROM _fathomdb_projection_terminal WHERE write_cursor=?1) \
                     OR EXISTS(SELECT 1 FROM _fathomdb_vector_rows WHERE write_cursor=?1) \
                     OR EXISTS(SELECT 1 FROM _fathomdb_vector_spans WHERE write_cursor=?1)",
                )
                .map_err(|_| EngineError::Storage)?
                .query_row([cursor], |r| r.get::<_, bool>(0))
                .map_err(|_| EngineError::Storage)?,
        };
        if seen_earlier {
            continue;
        }
        // Within `_fathomdb_vector_spans`, multiple spans can share a `write_cursor`:
        // only evaluate on the lowest `vector_rowid` for that `write_cursor`.
        if table_idx == 2 {
            let earlier_span: bool = connection
                .prepare_cached(
                    "SELECT EXISTS(SELECT 1 FROM _fathomdb_vector_spans \
                     WHERE write_cursor=?1 AND vector_rowid<?2)",
                )
                .map_err(|_| EngineError::Storage)?
                .query_row(rusqlite::params![cursor, rowid], |r| r.get(0))
                .map_err(|_| EngineError::Storage)?;
            if earlier_span {
                continue;
            }
        }

        let cursor_u64 = u64::try_from(cursor).map_err(|_| EngineError::Storage)?;
        let expected = crate::projection_generation::dense_member_kind_at(
            connection,
            cursor_u64,
            effective_at_epoch_s,
        )?;

        if for_generation_check {
            if expected.is_none() {
                let (node_exists, edge_exists): (bool, bool) = connection
                    .prepare_cached(
                        "SELECT EXISTS(SELECT 1 FROM canonical_nodes WHERE write_cursor=?1), \
                         EXISTS(SELECT 1 FROM canonical_edges WHERE write_cursor=?1)",
                    )
                    .map_err(|_| EngineError::Storage)?
                    .query_row([cursor], |r| Ok((r.get(0)?, r.get(1)?)))
                    .map_err(|_| EngineError::Storage)?;
                let artifact_class = if node_exists {
                    Some("node")
                } else if edge_exists {
                    Some("edge")
                } else {
                    None
                };
                if artifact_class == Some("edge")
                    && edge_is_legitimate_bodyless_terminal_only(
                        connection,
                        cursor,
                        effective_at_epoch_s,
                    )?
                {
                    continue;
                }
                if artifact_class == Some("node")
                    && node_is_legitimate_non_vector_terminal_only(
                        connection,
                        cursor,
                        effective_at_epoch_s,
                    )?
                {
                    continue;
                }
                if artifact_class.is_none()
                    && non_canonical_is_legitimate_terminal_only(connection, cursor)?
                {
                    continue;
                }
                let retention = if let Some(class) = artifact_class {
                    owner_retention_at(
                        connection,
                        class,
                        cursor,
                        effective_at_epoch_s,
                        RetentionPurpose::Dense { required: false },
                    )?
                } else {
                    OwnerRetention::CanonicalOwnerMissing
                };
                let expected_kind = if artifact_class == Some("edge") {
                    Some("edge_fact".to_string())
                } else if artifact_class == Some("node") {
                    connection
                        .prepare_cached("SELECT kind FROM canonical_nodes WHERE write_cursor=?1")
                        .map_err(|_| EngineError::Storage)?
                        .query_row([cursor], |row| Ok(text_value(row, 0)))
                        .map_err(|_| EngineError::Storage)?
                } else {
                    None
                };
                let accepted_retained = retention == OwnerRetention::LegitimateRetained
                    && expected_kind
                        .as_deref()
                        .map(|k| dense_physical_shape(connection, cursor, k))
                        .transpose()?
                        .is_some_and(|shape| shape.complete || shape.terminal_only);
                if accepted_retained {
                    continue;
                }
            }
            let member_valid = expected.is_some()
                && crate::projection_generation::physical_member_completion_at(
                    connection,
                    cursor_u64,
                    effective_at_epoch_s,
                    crate::ProjectionRuntimeStateV1::Absent,
                )
                .is_ok();
            if !member_valid {
                let revision = revision_for_cursor(connection, cursor)?;
                let mut item = finding(
                    DataPlaneIntegrityFindingCodeV1::ProjectionMemberCorrupt,
                    DataPlaneIntegritySeverityV1::Error,
                );
                item.projection_generation_id = generation_id.map(ToOwned::to_owned);
                item.artifact_revision_ids = revision.into_iter().collect();
                item.write_cursor = Some(cursor_u64);
                push_step_finding(findings, item, max_findings)?;
            }
        } else if expected.is_none() {
            let (node_exists, edge_exists): (bool, bool) = connection
                .prepare_cached(
                    "SELECT EXISTS(SELECT 1 FROM canonical_nodes WHERE write_cursor=?1), \
                     EXISTS(SELECT 1 FROM canonical_edges WHERE write_cursor=?1)",
                )
                .map_err(|_| EngineError::Storage)?
                .query_row([cursor], |r| Ok((r.get(0)?, r.get(1)?)))
                .map_err(|_| EngineError::Storage)?;
            let artifact_class = if node_exists {
                Some("node")
            } else if edge_exists {
                Some("edge")
            } else {
                None
            };
            let expected_kind = if artifact_class == Some("edge") {
                "edge_fact".to_string()
            } else if artifact_class == Some("node") {
                connection
                    .prepare_cached("SELECT kind FROM canonical_nodes WHERE write_cursor=?1")
                    .map_err(|_| EngineError::Storage)?
                    .query_row([cursor], |row| Ok(text_value(row, 0)))
                    .map_err(|_| EngineError::Storage)?
                    .unwrap_or_default()
            } else {
                String::new()
            };
            if artifact_class == Some("edge")
                && edge_is_legitimate_bodyless_terminal_only(
                    connection,
                    cursor,
                    effective_at_epoch_s,
                )?
            {
                continue;
            }
            if artifact_class == Some("node")
                && node_is_legitimate_non_vector_terminal_only(
                    connection,
                    cursor,
                    effective_at_epoch_s,
                )?
            {
                continue;
            }
            if artifact_class.is_none()
                && non_canonical_is_legitimate_terminal_only(connection, cursor)?
            {
                continue;
            }
            let retention = if let Some(class) = artifact_class {
                owner_retention_at(
                    connection,
                    class,
                    cursor,
                    effective_at_epoch_s,
                    RetentionPurpose::Dense { required: false },
                )?
            } else {
                OwnerRetention::CanonicalOwnerMissing
            };
            let shape = matches!(
                retention,
                OwnerRetention::RequiredMembership | OwnerRetention::LegitimateRetained
            )
            .then(|| dense_physical_shape(connection, cursor, &expected_kind))
            .transpose()?;
            if retention == OwnerRetention::LegitimateRetained
                && shape.as_ref().is_some_and(|s| s.complete || s.terminal_only)
            {
                continue;
            }
            let mut item = finding(
                match retention {
                    OwnerRetention::CanonicalOwnerMissing => {
                        DataPlaneIntegrityFindingCodeV1::DenseProjectionOwnerMissing
                    }
                    OwnerRetention::GovernedPruningResidue => {
                        DataPlaneIntegrityFindingCodeV1::DenseProjectionOutsideMembership
                    }
                    OwnerRetention::RequiredMembership | OwnerRetention::LegitimateRetained => {
                        if shape.as_ref().is_some_and(|s| (1..4).contains(&s.present_count)) {
                            DataPlaneIntegrityFindingCodeV1::DenseProjectionPartial
                        } else {
                            DataPlaneIntegrityFindingCodeV1::DenseProjectionIdentityMismatch
                        }
                    }
                },
                match retention {
                    OwnerRetention::CanonicalOwnerMissing
                    | OwnerRetention::GovernedPruningResidue => {
                        DataPlaneIntegritySeverityV1::Critical
                    }
                    OwnerRetention::RequiredMembership | OwnerRetention::LegitimateRetained => {
                        DataPlaneIntegritySeverityV1::Error
                    }
                },
            );
            item.write_cursor = Some(cursor_u64);
            if let Some(class) = artifact_class {
                let revision = revision_for_owner(connection, class, cursor)?;
                item.artifact_revision_ids = revision.into_iter().collect();
            }
            push_step_finding(findings, item, max_findings)?;
        }
    }
    Ok(())
}

fn run_active_searchable_orphans(
    connection: &Connection,
    ci: u32,
    resume_pos: Option<&CursorPosition>,
    effective_at_epoch_s: i64,
    max_findings: u32,
    budget: &mut StepBudget,
    findings: &mut Vec<DataPlaneIntegrityFindingV1>,
) -> Result<u32, StepAbort> {
    let start = budget.checked;
    let start_sp = resume_pos.map_or(0, |p| p.sp);
    let resume_li = |sp: u32, default: i64| -> i64 {
        if resume_pos.is_some_and(|p| p.sp == sp) {
            resume_pos.unwrap().li
        } else {
            default
        }
    };

    let mut registry_snapshot = BTreeMap::new();
    if start_sp == 0 {
        let mut stmt = connection
            .prepare(
                "SELECT entity_class, name FROM _fathomdb_projection_registry \
                 ORDER BY entity_class, name",
            )
            .map_err(|_| EngineError::Storage)?;
        let keys = stmt
            .query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))
            .map_err(|_| EngineError::Storage)?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(|_| EngineError::Storage)?;
        drop(stmt);
        let start_idx = resume_pos.map_or(0usize, |p| p.si as usize);
        for (idx, (ec_raw, name)) in keys.into_iter().enumerate() {
            if idx >= start_idx {
                budget.take(CursorPosition {
                    ci,
                    sp: 0,
                    si: idx as u32,
                    ..CursorPosition::default()
                })?;
            }
            let ec = crate::PropertyEntityClass::parse(&ec_raw).ok_or(EngineError::Storage)?;
            let stored = crate::load_projection_registry_row(connection, ec, &name)
                .map_err(|_| EngineError::Storage)?
                .ok_or(EngineError::Storage)?;
            registry_snapshot.insert((ec, name), stored);
        }
    } else {
        registry_snapshot = load_registry_snapshot(connection)?;
    }

    let dense_enabled = dense_authority_enabled(connection)?;

    // sp = 1: canonical_nodes -> search_index + dense membership
    if start_sp <= 1 {
        let h_rid = if resume_pos.is_some_and(|p| p.sp == 1) {
            resume_pos.unwrap().li2
        } else {
            FIRST_SQLITE_ROWID
        };
        let h_started = resume_pos.is_some_and(|p| p.sp == 1 && p.si > 0);
        check_body_fts_canonical_to_physical(
            connection,
            ci,
            1,
            "search_index",
            DataPlaneIntegrityFindingCodeV1::NodeBodyFtsMissing,
            effective_at_epoch_s,
            resume_li(1, 0),
            h_rid,
            h_started,
            dense_enabled,
            max_findings,
            budget,
            findings,
        )?;
    }

    // sp = 2: search_index physical -> canonical
    if start_sp <= 2 {
        let resumed_max = resume_pos
            .filter(|p| p.sp == 2 && p.si > 0 && p.li2 != FIRST_SQLITE_ROWID)
            .map(|p| p.li2);
        check_body_fts_physical_to_canonical(
            connection,
            ci,
            2,
            "search_index",
            "node",
            effective_at_epoch_s,
            resume_li(2, FIRST_SQLITE_ROWID),
            resume_pos.is_some_and(|p| p.sp == 2 && p.si > 0),
            resumed_max,
            max_findings,
            budget,
            findings,
        )?;
    }

    // sp = 3: canonical_nodes -> search_index_v2
    if start_sp <= 3 {
        let h_rid = if resume_pos.is_some_and(|p| p.sp == 3) {
            resume_pos.unwrap().li2
        } else {
            FIRST_SQLITE_ROWID
        };
        let h_started = resume_pos.is_some_and(|p| p.sp == 3 && p.si > 0);
        check_body_fts_canonical_to_physical(
            connection,
            ci,
            3,
            "search_index_v2",
            DataPlaneIntegrityFindingCodeV1::NodeBodyFtsV2Missing,
            effective_at_epoch_s,
            resume_li(3, 0),
            h_rid,
            h_started,
            false,
            max_findings,
            budget,
            findings,
        )?;
    }

    // sp = 4: search_index_v2 physical -> canonical
    if start_sp <= 4 {
        let resumed_max = resume_pos
            .filter(|p| p.sp == 4 && p.si > 0 && p.li2 != FIRST_SQLITE_ROWID)
            .map(|p| p.li2);
        check_body_fts_physical_to_canonical(
            connection,
            ci,
            4,
            "search_index_v2",
            "node",
            effective_at_epoch_s,
            resume_li(4, FIRST_SQLITE_ROWID),
            resume_pos.is_some_and(|p| p.sp == 4 && p.si > 0),
            resumed_max,
            max_findings,
            budget,
            findings,
        )?;
    }

    // sp = 5: canonical_edges -> search_index_edges + dense edge membership
    if start_sp <= 5 {
        let mut after_cursor = resume_li(5, 0);
        let mut hint_rowid = if resume_pos.is_some_and(|p| p.sp == 5) {
            resume_pos.unwrap().li2
        } else {
            FIRST_SQLITE_ROWID
        };
        let mut hint_started = resume_pos.is_some_and(|p| p.sp == 5 && p.si > 0);
        loop {
            let next_row: Option<(
                Option<i64>,
                Option<String>,
                Option<String>,
                Option<String>,
                NullableValue<i64>,
                NullableValue<i64>,
            )> = connection
                .prepare_cached(EDGE_BODY_OWNER_QUERY)
                .map_err(|_| EngineError::Storage)?
                .query_row(rusqlite::params![after_cursor, 1_i64], |row| {
                    Ok((
                        integer_value(row, 0),
                        text_value(row, 1),
                        text_value(row, 2),
                        text_value(row, 3),
                        nullable_integer_value(row, 4),
                        nullable_integer_value(row, 5),
                    ))
                })
                .optional()
                .map_err(|_| EngineError::Storage)?;
            let Some((cursor_opt, revision, body, kind, _superseded, _t_invalid)) = next_row else {
                break;
            };
            budget.take(CursorPosition {
                ci,
                sp: 5,
                li: after_cursor,
                li2: hint_rowid,
                si: u32::from(hint_started),
                ..CursorPosition::default()
            })?;
            let Some(cursor) = cursor_opt else {
                let item = finding(
                    DataPlaneIntegrityFindingCodeV1::SearchProjectionIdentityMismatch,
                    DataPlaneIntegritySeverityV1::Error,
                );
                push_step_finding(findings, item, max_findings)?;
                break;
            };
            after_cursor = cursor;

            if owner_retention_at(
                connection,
                "edge",
                cursor,
                effective_at_epoch_s,
                RetentionPurpose::Body,
            )? == OwnerRetention::RequiredMembership
            {
                let phys = find_body_fts_rows(
                    connection,
                    "search_index_edges",
                    cursor,
                    &mut hint_rowid,
                    &mut hint_started,
                )?;
                if phys.is_empty() {
                    let mut item = finding(
                        DataPlaneIntegrityFindingCodeV1::EdgeBodyFtsMissing,
                        DataPlaneIntegritySeverityV1::Critical,
                    );
                    item.write_cursor = u64::try_from(cursor).ok();
                    item.artifact_revision_ids = revision.iter().cloned().collect();
                    push_step_finding(findings, item, max_findings)?;
                } else if phys.len() != 1
                    || phys[0].0.as_ref() != body.as_ref()
                    || phys[0].1.as_ref() != kind.as_ref()
                    || kind.is_none()
                {
                    let mut item = finding(
                        DataPlaneIntegrityFindingCodeV1::SearchProjectionIdentityMismatch,
                        DataPlaneIntegritySeverityV1::Error,
                    );
                    item.write_cursor = u64::try_from(cursor).ok();
                    item.artifact_revision_ids = revision.iter().cloned().collect();
                    push_step_finding(findings, item, max_findings)?;
                }
            }

            if dense_enabled {
                if let Ok(cursor_u64) = u64::try_from(cursor) {
                    if owner_retention_at(
                        connection,
                        "edge",
                        cursor,
                        effective_at_epoch_s,
                        RetentionPurpose::Dense { required: true },
                    )? == OwnerRetention::RequiredMembership
                        && crate::projection_generation::dense_member_kind_at(
                            connection,
                            cursor_u64,
                            effective_at_epoch_s,
                        )?
                        .is_some()
                        && crate::projection_generation::physical_member_completion_at(
                            connection,
                            cursor_u64,
                            effective_at_epoch_s,
                            crate::ProjectionRuntimeStateV1::Absent,
                        )
                        .is_err()
                    {
                        let (terminal, sidecar, physical, span): (bool, bool, bool, bool) =
                            if vector_default_table_exists(connection)? {
                                connection
                                .prepare_cached(
                                    "SELECT \
                                       EXISTS(SELECT 1 FROM _fathomdb_projection_terminal WHERE write_cursor=?1),\
                                       EXISTS(SELECT 1 FROM _fathomdb_vector_rows WHERE write_cursor=?1),\
                                       EXISTS(SELECT 1 FROM vector_default WHERE rowid=?1),\
                                       EXISTS(SELECT 1 FROM _fathomdb_vector_spans WHERE vector_rowid=?1 OR write_cursor=?1)",
                                )
                                .map_err(|_| EngineError::Storage)?
                                .query_row([cursor], |row| {
                                    Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
                                })
                                .map_err(|_| EngineError::Storage)?
                            } else {
                                connection
                                .prepare_cached(
                                    "SELECT \
                                       EXISTS(SELECT 1 FROM _fathomdb_projection_terminal WHERE write_cursor=?1),\
                                       EXISTS(SELECT 1 FROM _fathomdb_vector_rows WHERE write_cursor=?1),\
                                       0,\
                                       EXISTS(SELECT 1 FROM _fathomdb_vector_spans WHERE vector_rowid=?1 OR write_cursor=?1)",
                                )
                                .map_err(|_| EngineError::Storage)?
                                .query_row([cursor], |row| {
                                    Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
                                })
                                .map_err(|_| EngineError::Storage)?
                            };
                        let present = u8::from(terminal)
                            + u8::from(sidecar)
                            + u8::from(physical)
                            + u8::from(span);
                        let mut item = finding(
                            if (1..4).contains(&present) {
                                DataPlaneIntegrityFindingCodeV1::DenseProjectionPartial
                            } else {
                                DataPlaneIntegrityFindingCodeV1::DenseProjectionIdentityMismatch
                            },
                            DataPlaneIntegritySeverityV1::Error,
                        );
                        item.write_cursor = Some(cursor_u64);
                        item.artifact_revision_ids = revision.into_iter().collect();
                        push_step_finding(findings, item, max_findings)?;
                    }
                }
            }
        }
    }

    // sp = 6: search_index_edges physical -> canonical
    if start_sp <= 6 {
        let resumed_max = resume_pos
            .filter(|p| p.sp == 6 && p.si > 0 && p.li2 != FIRST_SQLITE_ROWID)
            .map(|p| p.li2);
        check_body_fts_physical_to_canonical(
            connection,
            ci,
            6,
            "search_index_edges",
            "edge",
            effective_at_epoch_s,
            resume_li(6, FIRST_SQLITE_ROWID),
            resume_pos.is_some_and(|p| p.sp == 6 && p.si > 0),
            resumed_max,
            max_findings,
            budget,
            findings,
        )?;
    }

    // sp = 7..=10: physical dense tables -> canonical
    for table_idx in 0..4u32 {
        let sp = 7 + table_idx;
        if start_sp <= sp {
            check_dense_physical_table(
                connection,
                ci,
                sp,
                table_idx,
                effective_at_epoch_s,
                resume_li(sp, FIRST_SQLITE_ROWID),
                resume_pos.is_some_and(|p| p.sp == sp && p.si > 0),
                false,
                None,
                max_findings,
                budget,
                findings,
            )?;
        }
    }

    // sp = 11: canonical_nodes -> canonical_attributes + property_search_index + canonical_property_values
    // Iterates in (declaration_order, cursor_order) via `(si = prop_idx, li = after_cursor)`.
    let node_projs: Vec<(&String, &crate::StoredProjection)> = registry_snapshot
        .iter()
        .filter(|((ec, _), stored)| {
            *ec == crate::PropertyEntityClass::Node
                && (stored.wants_eav()
                    || stored.wants_property_fts()
                    || stored.wants_property_value())
        })
        .map(|((_, name), stored)| (name, stored))
        .collect();

    if start_sp <= 11 && !node_projs.is_empty() {
        let start_prop_idx = if resume_pos.is_some_and(|p| p.sp == 11) {
            resume_pos.unwrap().si as usize
        } else {
            0
        };
        for (prop_idx, (name, stored)) in node_projs.iter().enumerate().skip(start_prop_idx) {
            let mut after_cursor =
                if resume_pos.is_some_and(|p| p.sp == 11 && p.si as usize == prop_idx) {
                    resume_pos.unwrap().li
                } else {
                    0
                };
            let mut prop_fts_hint_rowid =
                if resume_pos.is_some_and(|p| p.sp == 11 && p.si as usize == prop_idx) {
                    resume_pos.unwrap().li2
                } else {
                    FIRST_SQLITE_ROWID
                };
            let mut prop_fts_hint_started = prop_fts_hint_rowid > FIRST_SQLITE_ROWID;
            loop {
                let next_row: Option<(
                    i64,
                    Option<String>,
                    String,
                    Option<crate::PropertyMap>,
                    String,
                    Option<i64>,
                )> = connection
                    .prepare_cached(ATTRIBUTE_OWNER_QUERY)
                    .map_err(|_| EngineError::Storage)?
                    .query_row(rusqlite::params![after_cursor, 1_i64], |row| {
                        Ok((
                            row.get::<_, i64>(0)?,
                            row.get::<_, Option<String>>(1)?,
                            row.get::<_, String>(2)?,
                            crate::properties::decode_properties_row_col(row, 3)?,
                            row.get::<_, String>(4)?,
                            row.get::<_, Option<i64>>(5)?,
                        ))
                    })
                    .optional()
                    .map_err(|_| EngineError::Storage)?;
                let Some((cursor, revision, body, properties, state, superseded_at)) = next_row
                else {
                    break;
                };
                budget.take(CursorPosition {
                    ci,
                    sp: 11,
                    li: after_cursor,
                    li2: prop_fts_hint_rowid,
                    si: prop_idx as u32,
                    ..CursorPosition::default()
                })?;
                after_cursor = cursor;
                if state != "active" || superseded_at.is_some() {
                    continue;
                }
                let cursor_u64 = u64::try_from(cursor).map_err(|_| EngineError::Storage)?;
                if !crate::dependency_closure::projection_owner_is_eligible_at(
                    connection,
                    cursor_u64,
                    effective_at_epoch_s,
                )? {
                    continue;
                }
                if stored.wants_eav() {
                    if let Some(expected_val) = crate::extract_scalar_attribute_with_properties(
                        connection,
                        &body,
                        properties.as_ref(),
                        name,
                        stored,
                    )
                    .map_err(|_| EngineError::Storage)?
                    {
                        let mut stmt = connection
                            .prepare_cached(
                                "SELECT attr_value FROM canonical_attributes \
                                 WHERE write_cursor=?1 AND attr_name=?2",
                            )
                            .map_err(|_| EngineError::Storage)?;
                        let actuals = stmt
                            .query_map(rusqlite::params![cursor, name.as_str()], |r| {
                                Ok(text_value(r, 0))
                            })
                            .map_err(|_| EngineError::Storage)?
                            .collect::<rusqlite::Result<Vec<_>>>()
                            .map_err(|_| EngineError::Storage)?;
                        if actuals.is_empty() {
                            let mut item = finding(
                                DataPlaneIntegrityFindingCodeV1::CanonicalAttributeMissing,
                                DataPlaneIntegritySeverityV1::Critical,
                            );
                            item.write_cursor = Some(cursor_u64);
                            item.artifact_revision_ids = revision.iter().cloned().collect();
                            push_step_finding(findings, item, max_findings)?;
                        } else if actuals.len() != 1
                            || actuals[0].as_deref() != Some(expected_val.as_str())
                        {
                            let mut item = finding(
                                DataPlaneIntegrityFindingCodeV1::SearchProjectionIdentityMismatch,
                                DataPlaneIntegritySeverityV1::Error,
                            );
                            item.write_cursor = Some(cursor_u64);
                            item.artifact_revision_ids = revision.iter().cloned().collect();
                            push_step_finding(findings, item, max_findings)?;
                        }
                    }
                }
                if stored.wants_property_fts() {
                    if let Some(expected_val) = crate::extract_scalar_attribute_with_properties(
                        connection,
                        &body,
                        properties.as_ref(),
                        name,
                        stored,
                    )
                    .map_err(|_| EngineError::Storage)?
                    {
                        let actuals = find_property_fts_rows(
                            connection,
                            cursor,
                            name.as_str(),
                            &mut prop_fts_hint_rowid,
                            &mut prop_fts_hint_started,
                        )?;
                        if actuals.is_empty() {
                            let mut item = finding(
                                DataPlaneIntegrityFindingCodeV1::PropertyFtsMissing,
                                DataPlaneIntegritySeverityV1::Critical,
                            );
                            item.write_cursor = Some(cursor_u64);
                            item.artifact_revision_ids = revision.iter().cloned().collect();
                            push_step_finding(findings, item, max_findings)?;
                        } else if actuals.len() != 1
                            || actuals[0].as_deref() != Some(expected_val.as_str())
                        {
                            let mut item = finding(
                                DataPlaneIntegrityFindingCodeV1::SearchProjectionIdentityMismatch,
                                DataPlaneIntegritySeverityV1::Error,
                            );
                            item.write_cursor = Some(cursor_u64);
                            item.artifact_revision_ids = revision.iter().cloned().collect();
                            push_step_finding(findings, item, max_findings)?;
                        }
                    }
                }
                if stored.wants_property_value() {
                    if let Some(expected_pv) =
                        crate::projection_registry::extract_typed_node_property(
                            connection,
                            &body,
                            properties.as_ref(),
                            name,
                            stored,
                        )
                        .map_err(|_| EngineError::Storage)?
                    {
                        let phys: Option<(
                            Option<String>,
                            Option<String>,
                            rusqlite::types::Value,
                            Option<i64>,
                        )> = connection
                            .prepare_cached(
                                "SELECT value_type, text_val, num_val, bool_val \
                                 FROM canonical_property_values \
                                 WHERE entity_class='node' AND write_cursor=?1 AND attr_name=?2",
                            )
                            .map_err(|_| EngineError::Storage)?
                            .query_row(rusqlite::params![cursor, name.as_str()], |row| {
                                Ok((
                                    text_value(row, 0),
                                    text_value(row, 1),
                                    row.get::<_, rusqlite::types::Value>(2)?,
                                    integer_value(row, 3),
                                ))
                            })
                            .optional()
                            .map_err(|_| EngineError::Storage)?;
                        match phys {
                            None => {
                                let mut item = finding(
                                    DataPlaneIntegrityFindingCodeV1::CanonicalAttributeMissing,
                                    DataPlaneIntegritySeverityV1::Critical,
                                );
                                item.write_cursor = Some(cursor_u64);
                                item.artifact_revision_ids = revision.iter().cloned().collect();
                                push_step_finding(findings, item, max_findings)?;
                            }
                            Some((vt, tv, nv, bv)) => {
                                let matched = property_value_row_matches(
                                    &expected_pv,
                                    vt.as_deref(),
                                    tv.as_deref(),
                                    &nv,
                                    bv,
                                );
                                if !matched {
                                    let mut item = finding(
                                        DataPlaneIntegrityFindingCodeV1::SearchProjectionIdentityMismatch,
                                        DataPlaneIntegritySeverityV1::Error,
                                    );
                                    item.write_cursor = Some(cursor_u64);
                                    item.artifact_revision_ids = revision.iter().cloned().collect();
                                    push_step_finding(findings, item, max_findings)?;
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    // sp = 12: canonical_edges -> canonical_property_values
    let edge_projs: Vec<(&String, &crate::StoredProjection)> = registry_snapshot
        .iter()
        .filter(|((ec, _), stored)| {
            *ec == crate::PropertyEntityClass::Edge && stored.wants_property_value()
        })
        .map(|((_, name), stored)| (name, stored))
        .collect();

    if start_sp <= 12 && !edge_projs.is_empty() {
        let mut after_cursor = resume_li(12, 0);
        loop {
            let next_row: Option<(
                i64,
                Option<String>,
                Option<i64>,
                Option<i64>,
                Option<crate::PropertyMap>,
            )> = connection
                .prepare_cached(EDGE_BODY_OWNER_QUERY)
                .map_err(|_| EngineError::Storage)?
                .query_row(rusqlite::params![after_cursor, 1_i64], |row| {
                    Ok((
                        row.get::<_, i64>(0)?,
                        row.get::<_, Option<String>>(1)?,
                        row.get::<_, Option<i64>>(4)?,
                        row.get::<_, Option<i64>>(5)?,
                        crate::properties::decode_properties_row_col(row, 6)?,
                    ))
                })
                .optional()
                .map_err(|_| EngineError::Storage)?;
            let Some((cursor, revision, superseded_at, _t_invalid, properties)) = next_row else {
                break;
            };
            budget.take(CursorPosition {
                ci,
                sp: 12,
                li: after_cursor,
                ..CursorPosition::default()
            })?;
            after_cursor = cursor;
            if superseded_at.is_some() {
                continue;
            }
            let cursor_u64 = u64::try_from(cursor).map_err(|_| EngineError::Storage)?;
            if !crate::dependency_closure::projection_owner_is_eligible_at(
                connection,
                cursor_u64,
                effective_at_epoch_s,
            )? {
                continue;
            }
            for (name, _stored) in &edge_projs {
                if let Some(expected_pv) = properties.as_ref().and_then(|m| m.get(name.as_str())) {
                    let phys: Option<(
                        Option<String>,
                        Option<String>,
                        rusqlite::types::Value,
                        Option<i64>,
                    )> = connection
                        .prepare_cached(
                            "SELECT value_type, text_val, num_val, bool_val \
                                 FROM canonical_property_values \
                                 WHERE entity_class='edge' AND write_cursor=?1 AND attr_name=?2",
                        )
                        .map_err(|_| EngineError::Storage)?
                        .query_row(rusqlite::params![cursor, name.as_str()], |row| {
                            Ok((
                                text_value(row, 0),
                                text_value(row, 1),
                                row.get::<_, rusqlite::types::Value>(2)?,
                                integer_value(row, 3),
                            ))
                        })
                        .optional()
                        .map_err(|_| EngineError::Storage)?;
                    match phys {
                        None => {
                            let mut item = finding(
                                DataPlaneIntegrityFindingCodeV1::CanonicalAttributeMissing,
                                DataPlaneIntegritySeverityV1::Critical,
                            );
                            item.write_cursor = Some(cursor_u64);
                            item.artifact_revision_ids = revision.iter().cloned().collect();
                            push_step_finding(findings, item, max_findings)?;
                        }
                        Some((vt, tv, nv, bv)) => {
                            if !property_value_row_matches(
                                expected_pv,
                                vt.as_deref(),
                                tv.as_deref(),
                                &nv,
                                bv,
                            ) {
                                let mut item = finding(
                                    DataPlaneIntegrityFindingCodeV1::SearchProjectionIdentityMismatch,
                                    DataPlaneIntegritySeverityV1::Error,
                                );
                                item.write_cursor = Some(cursor_u64);
                                item.artifact_revision_ids = revision.iter().cloned().collect();
                                push_step_finding(findings, item, max_findings)?;
                            }
                        }
                    }
                }
            }
        }
    }

    // sp = 13: canonical_attributes physical -> canonical orphan scan
    if start_sp <= 13 {
        scan_attribute_physical_orphans(
            connection,
            ci,
            13,
            "canonical_attributes",
            &registry_snapshot,
            effective_at_epoch_s,
            resume_li(13, FIRST_SQLITE_ROWID),
            resume_pos.is_some_and(|p| p.sp == 13 && p.si > 0),
            None,
            max_findings,
            budget,
            findings,
        )?;
    }

    // sp = 14: property_search_index physical -> canonical orphan scan
    if start_sp <= 14 {
        let resumed_max = resume_pos
            .filter(|p| p.sp == 14 && p.si > 0 && p.li2 != FIRST_SQLITE_ROWID)
            .map(|p| p.li2);
        scan_attribute_physical_orphans(
            connection,
            ci,
            14,
            "property_search_index",
            &registry_snapshot,
            effective_at_epoch_s,
            resume_li(14, FIRST_SQLITE_ROWID),
            resume_pos.is_some_and(|p| p.sp == 14 && p.si > 0),
            resumed_max,
            max_findings,
            budget,
            findings,
        )?;
    }

    // sp = 15: canonical_property_values (WITHOUT ROWID) physical -> canonical orphan scan
    if start_sp <= 15 {
        let mut last_ec = if resume_pos.is_some_and(|p| p.sp == 15) {
            resume_pos.unwrap().ls1.clone()
        } else {
            String::new()
        };
        let mut last_wc = resume_li(15, i64::MIN);
        let mut last_an = if resume_pos.is_some_and(|p| p.sp == 15) {
            resume_pos.unwrap().ls2.clone()
        } else {
            String::new()
        };
        let mut has_key = resume_pos.is_some_and(|p| p.sp == 15 && p.si > 0);

        loop {
            let next_row: Option<(Option<String>, Option<i64>, Option<String>)> = if !has_key {
                connection
                    .prepare_cached(
                        "SELECT entity_class, write_cursor, attr_name \
                         FROM canonical_property_values \
                         ORDER BY entity_class, write_cursor, attr_name LIMIT 1",
                    )
                    .map_err(|_| EngineError::Storage)?
                    .query_row([], |row| {
                        Ok((text_value(row, 0), integer_value(row, 1), text_value(row, 2)))
                    })
                    .optional()
                    .map_err(|_| EngineError::Storage)?
            } else {
                connection
                    .prepare_cached(CPV_KEYSET_NEXT_SQL)
                    .map_err(|_| EngineError::Storage)?
                    .query_row(rusqlite::params![&last_ec, last_wc, &last_an], |row| {
                        Ok((text_value(row, 0), integer_value(row, 1), text_value(row, 2)))
                    })
                    .optional()
                    .map_err(|_| EngineError::Storage)?
            };
            let Some((ec_opt, wc_opt, an_opt)) = next_row else {
                break;
            };
            budget.take(CursorPosition {
                ci,
                sp: 15,
                li: last_wc,
                li2: 0,
                ls1: last_ec.clone(),
                ls2: last_an.clone(),
                si: u32::from(has_key),
            })?;
            let Some(raw_wc) = wc_opt else {
                push_step_finding(
                    findings,
                    finding(
                        DataPlaneIntegrityFindingCodeV1::SearchProjectionIdentityMismatch,
                        DataPlaneIntegritySeverityV1::Error,
                    ),
                    max_findings,
                )?;
                break;
            };
            last_ec = ec_opt.clone().unwrap_or_default();
            last_wc = raw_wc;
            last_an = an_opt.clone().unwrap_or_default();
            has_key = true;

            let Some(ec) = ec_opt.as_deref().and_then(crate::PropertyEntityClass::parse) else {
                push_step_finding(
                    findings,
                    finding(
                        DataPlaneIntegrityFindingCodeV1::SearchProjectionIdentityMismatch,
                        DataPlaneIntegritySeverityV1::Error,
                    ),
                    max_findings,
                )?;
                continue;
            };
            if raw_wc < 0 {
                push_step_finding(
                    findings,
                    finding(
                        DataPlaneIntegrityFindingCodeV1::SearchProjectionIdentityMismatch,
                        DataPlaneIntegritySeverityV1::Error,
                    ),
                    max_findings,
                )?;
                continue;
            }
            let cursor = raw_wc;
            let Some(attr_name) = an_opt else {
                push_step_finding(
                    findings,
                    finding(
                        DataPlaneIntegrityFindingCodeV1::SearchProjectionIdentityMismatch,
                        DataPlaneIntegritySeverityV1::Error,
                    ),
                    max_findings,
                )?;
                continue;
            };

            let owner_expected = match registry_snapshot.get(&(ec, attr_name.clone())) {
                Some(stored) if stored.wants_property_value() => {
                    canonical_owner_expects_property_value(
                        connection,
                        ec,
                        cursor,
                        &attr_name,
                        stored,
                        effective_at_epoch_s,
                    )?
                }
                _ => false,
            };
            if owner_expected {
                continue;
            }
            let owner_exists: bool = match ec {
                crate::PropertyEntityClass::Node => connection
                    .prepare_cached(
                        "SELECT EXISTS(SELECT 1 FROM canonical_nodes WHERE write_cursor=?1)",
                    )
                    .map_err(|_| EngineError::Storage)?
                    .query_row([cursor], |r| r.get(0))
                    .map_err(|_| EngineError::Storage)?,
                crate::PropertyEntityClass::Edge => connection
                    .prepare_cached(
                        "SELECT EXISTS(SELECT 1 FROM canonical_edges WHERE write_cursor=?1)",
                    )
                    .map_err(|_| EngineError::Storage)?
                    .query_row([cursor], |r| r.get(0))
                    .map_err(|_| EngineError::Storage)?,
            };
            let mut item = finding(
                if owner_exists {
                    DataPlaneIntegrityFindingCodeV1::SearchProjectionOutsideMembership
                } else {
                    DataPlaneIntegrityFindingCodeV1::SearchProjectionOwnerMissing
                },
                DataPlaneIntegritySeverityV1::Critical,
            );
            item.write_cursor = u64::try_from(cursor).ok();
            if owner_exists {
                let revision = revision_for_owner(connection, ec.as_str(), cursor)?;
                item.artifact_revision_ids = revision.into_iter().collect();
            }
            push_step_finding(findings, item, max_findings)?;
        }
    }

    Ok(budget.checked.saturating_sub(start))
}

fn canonical_owner_expects_property_value(
    connection: &Connection,
    ec: crate::PropertyEntityClass,
    cursor: i64,
    attr_name: &str,
    stored: &crate::StoredProjection,
    effective_at_epoch_s: i64,
) -> Result<bool, EngineError> {
    let Ok(cursor_u64) = u64::try_from(cursor) else {
        return Ok(false);
    };
    if !crate::dependency_closure::projection_owner_is_eligible_at(
        connection,
        cursor_u64,
        effective_at_epoch_s,
    )? {
        return Ok(false);
    }
    match ec {
        crate::PropertyEntityClass::Node => {
            let row: Option<(String, Option<crate::PropertyMap>, String, Option<i64>)> = connection
                .prepare_cached(
                    "SELECT body, properties, state, superseded_at \
                     FROM canonical_nodes WHERE write_cursor=?1",
                )
                .map_err(|_| EngineError::Storage)?
                .query_row([cursor], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        crate::properties::decode_properties_row_col(r, 1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, Option<i64>>(3)?,
                    ))
                })
                .optional()
                .map_err(|_| EngineError::Storage)?;
            let Some((body, props, state, sup)) = row else {
                return Ok(false);
            };
            if state != "active" || sup.is_some() {
                return Ok(false);
            }
            Ok(crate::projection_registry::extract_typed_node_property(
                connection,
                &body,
                props.as_ref(),
                attr_name,
                stored,
            )
            .map_err(|_| EngineError::Storage)?
            .is_some())
        }
        crate::PropertyEntityClass::Edge => {
            let row: Option<(Option<i64>, Option<crate::PropertyMap>)> = connection
                .prepare_cached(
                    "SELECT superseded_at, properties \
                     FROM canonical_edges WHERE write_cursor=?1",
                )
                .map_err(|_| EngineError::Storage)?
                .query_row([cursor], |r| {
                    Ok((
                        r.get::<_, Option<i64>>(0)?,
                        crate::properties::decode_properties_row_col(r, 1)?,
                    ))
                })
                .optional()
                .map_err(|_| EngineError::Storage)?;
            let Some((sup, props)) = row else {
                return Ok(false);
            };
            if sup.is_some() {
                return Ok(false);
            }
            Ok(props.as_ref().and_then(|m| m.get(attr_name)).is_some())
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn scan_attribute_physical_orphans(
    connection: &Connection,
    ci: u32,
    sp: u32,
    table_name: &str,
    registry_snapshot: &BTreeMap<(crate::PropertyEntityClass, String), crate::StoredProjection>,
    effective_at_epoch_s: i64,
    start_rowid: i64,
    start_has_rowid: bool,
    start_max_cursor: Option<i64>,
    max_findings: u32,
    budget: &mut StepBudget,
    findings: &mut Vec<DataPlaneIntegrityFindingV1>,
) -> Result<(), StepAbort> {
    let mut after_rowid = start_rowid;
    let mut has_rowid = start_has_rowid;
    let mut max_cursor: Option<i64> = start_max_cursor;
    let scan_ge_sql = format!(
        "SELECT rowid, write_cursor, attr_name FROM {table_name} \
         WHERE rowid >= ?1 ORDER BY rowid LIMIT 1"
    );
    let scan_gt_sql = format!(
        "SELECT rowid, write_cursor, attr_name FROM {table_name} \
         WHERE rowid > ?1 ORDER BY rowid LIMIT 1"
    );
    let is_fts = table_name == "property_search_index";
    let mut prev_cursor: Option<i64> = if is_fts && has_rowid {
        connection
            .prepare_cached("SELECT write_cursor FROM property_search_index WHERE rowid = ?1")
            .map_err(|_| EngineError::Storage)?
            .query_row([after_rowid], |row| Ok(integer_value(row, 0)))
            .optional()
            .map_err(|_| EngineError::Storage)?
            .flatten()
    } else {
        None
    };
    loop {
        let scan_sql = if has_rowid { &scan_gt_sql } else { &scan_ge_sql };
        let next_row: Option<(Option<i64>, Option<i64>, Option<String>)> = connection
            .prepare_cached(scan_sql)
            .map_err(|_| EngineError::Storage)?
            .query_row([after_rowid], |row| {
                Ok((integer_value(row, 0), integer_value(row, 1), text_value(row, 2)))
            })
            .optional()
            .map_err(|_| EngineError::Storage)?;
        let Some((rowid_opt, cursor_opt, name_opt)) = next_row else {
            break;
        };
        budget.take(CursorPosition {
            ci,
            sp,
            li: after_rowid,
            li2: max_cursor.unwrap_or(FIRST_SQLITE_ROWID),
            si: u32::from(has_rowid),
            ..CursorPosition::default()
        })?;
        let Some(rowid) = rowid_opt else {
            push_step_finding(
                findings,
                finding(
                    DataPlaneIntegrityFindingCodeV1::SearchProjectionIdentityMismatch,
                    DataPlaneIntegritySeverityV1::Error,
                ),
                max_findings,
            )?;
            break;
        };
        after_rowid = rowid;
        has_rowid = true;
        let (Some(cursor), Some(attr_name)) = (cursor_opt.filter(|c| *c >= 0), name_opt) else {
            push_step_finding(
                findings,
                finding(
                    DataPlaneIntegrityFindingCodeV1::SearchProjectionIdentityMismatch,
                    DataPlaneIntegritySeverityV1::Error,
                ),
                max_findings,
            )?;
            continue;
        };

        let expected = match registry_snapshot
            .get(&(crate::PropertyEntityClass::Node, attr_name.clone()))
        {
            Some(stored)
                if (is_fts && stored.wants_property_fts()) || (!is_fts && stored.wants_eav()) =>
            {
                let cursor_u64 = u64::try_from(cursor).map_err(|_| EngineError::Storage)?;
                if !crate::dependency_closure::projection_owner_is_eligible_at(
                    connection,
                    cursor_u64,
                    effective_at_epoch_s,
                )? {
                    false
                } else {
                    let node: Option<(String, Option<crate::PropertyMap>, String, Option<i64>)> =
                        connection
                            .prepare_cached(
                                "SELECT body, properties, state, superseded_at \
                                 FROM canonical_nodes WHERE write_cursor=?1",
                            )
                            .map_err(|_| EngineError::Storage)?
                            .query_row([cursor], |r| {
                                Ok((
                                    r.get::<_, String>(0)?,
                                    crate::properties::decode_properties_row_col(r, 1)?,
                                    r.get::<_, String>(2)?,
                                    r.get::<_, Option<i64>>(3)?,
                                ))
                            })
                            .optional()
                            .map_err(|_| EngineError::Storage)?;
                    match node {
                        Some((body, props, state, None)) if state == "active" => {
                            crate::extract_scalar_attribute_with_properties(
                                connection,
                                &body,
                                props.as_ref(),
                                &attr_name,
                                stored,
                            )
                            .map_err(|_| EngineError::Storage)?
                            .is_some()
                        }
                        _ => false,
                    }
                }
            }
            _ => false,
        };
        let out_of_order = is_fts && max_cursor.is_some_and(|m| cursor <= m);
        let is_adjacent_same_cursor = is_fts && prev_cursor == Some(cursor);
        if is_fts {
            max_cursor = Some(max_cursor.map_or(cursor, |m| m.max(cursor)));
            prev_cursor = Some(cursor);
        }
        if expected {
            // Active canonical owner expects `(cursor, attr_name)`. Adjacent
            // duplicates were already checked in `sp = 11`; check non-adjacent
            // out-of-order `property_search_index` duplicates here (zero cost on
            // ordered clean stores).
            if out_of_order && !is_adjacent_same_cursor {
                let has_earlier_dup: bool = connection
                    .prepare_cached(
                        "SELECT EXISTS(SELECT 1 FROM property_search_index \
                         WHERE write_cursor=?1 AND attr_name=?2 AND rowid < ?3)",
                    )
                    .map_err(|_| EngineError::Storage)?
                    .query_row(rusqlite::params![cursor, &attr_name, rowid], |r| r.get(0))
                    .map_err(|_| EngineError::Storage)?;
                if has_earlier_dup {
                    let mut item = finding(
                        DataPlaneIntegrityFindingCodeV1::SearchProjectionIdentityMismatch,
                        DataPlaneIntegritySeverityV1::Error,
                    );
                    item.write_cursor = u64::try_from(cursor).ok();
                    let revision = revision_for_owner(connection, "node", cursor)?;
                    item.artifact_revision_ids = revision.into_iter().collect();
                    push_step_finding(findings, item, max_findings)?;
                }
            }
            continue;
        }
        let owner_exists: bool = connection
            .prepare_cached("SELECT EXISTS(SELECT 1 FROM canonical_nodes WHERE write_cursor=?1)")
            .map_err(|_| EngineError::Storage)?
            .query_row([cursor], |r| r.get(0))
            .map_err(|_| EngineError::Storage)?;
        let mut item = finding(
            if owner_exists {
                DataPlaneIntegrityFindingCodeV1::SearchProjectionOutsideMembership
            } else {
                DataPlaneIntegrityFindingCodeV1::SearchProjectionOwnerMissing
            },
            DataPlaneIntegritySeverityV1::Critical,
        );
        item.write_cursor = u64::try_from(cursor).ok();
        if owner_exists {
            let revision = revision_for_owner(connection, "node", cursor)?;
            item.artifact_revision_ids = revision.into_iter().collect();
        }
        push_step_finding(findings, item, max_findings)?;
    }
    Ok(())
}

fn run_projection_generation(
    connection: &Connection,
    ci: u32,
    resume_pos: Option<&CursorPosition>,
    effective_at_epoch_s: i64,
    max_findings: u32,
    budget: &mut StepBudget,
    findings: &mut Vec<DataPlaneIntegrityFindingV1>,
) -> Result<(u32, String), StepAbort> {
    let start = budget.checked;
    let start_sp = resume_pos.map_or(0, |p| p.sp);
    let resume_li = |sp: u32, default: i64| -> i64 {
        if resume_pos.is_some_and(|p| p.sp == sp) {
            resume_pos.unwrap().li
        } else {
            default
        }
    };

    let current_record = connection
        .query_row(CURRENT_GENERATION_QUERY, rusqlite::params![0_i64, 2_i64], |row| {
            Ok((
                text_value(row, 0),
                integer_value(row, 1),
                text_value(row, 2),
                nullable_integer_value(row, 3),
                integer_value(row, 4),
                text_value(row, 5),
            ))
        })
        .optional()
        .map_err(|_| EngineError::Storage)?;
    let current = current_record.as_ref().and_then(|record| record.0.clone());
    let mut valid =
        current_record.as_ref().is_some_and(|(id, schema, role, retired, transition, digest)| {
            id.as_deref().is_some_and(valid_generation_id)
                && *schema == Some(1)
                && role.as_deref() == Some("serving")
                && *retired == NullableValue::Null
                && transition.is_some_and(|value| value >= 0)
                && digest.as_ref().is_some_and(|digest| {
                    digest.len() == 64
                        && digest
                            .bytes()
                            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
                })
        });
    if valid {
        valid = crate::projection_generation::current_generation_id(connection).is_ok();
    }

    if start_sp == 0 {
        let resume_si = resume_pos.filter(|p| p.sp == 0).map_or(0, |p| p.si);
        if resume_si == 0 {
            budget.take(CursorPosition { ci, sp: 0, si: 0, ..CursorPosition::default() })?;
        }
        if current_record.is_some() && resume_si <= 1 {
            budget.take(CursorPosition { ci, sp: 0, si: 1, ..CursorPosition::default() })?;
        }
        if !valid {
            let mut item = finding(
                DataPlaneIntegrityFindingCodeV1::ProjectionGenerationCorrupt,
                DataPlaneIntegritySeverityV1::Critical,
            );
            item.projection_generation_id = current.clone().filter(|id| valid_generation_id(id));
            push_step_finding(findings, item, max_findings)?;
            return Ok((budget.checked.saturating_sub(start), current.unwrap_or_default()));
        }
    }

    if valid {
        let gen_id = current.as_deref().unwrap_or("");
        for table_idx in 0..4u32 {
            let sp = 1 + table_idx;
            if start_sp <= sp {
                check_dense_physical_table(
                    connection,
                    ci,
                    sp,
                    table_idx,
                    effective_at_epoch_s,
                    resume_li(sp, FIRST_SQLITE_ROWID),
                    resume_pos.is_some_and(|p| p.sp == sp && p.si > 0),
                    true,
                    Some(gen_id),
                    max_findings,
                    budget,
                    findings,
                )?;
            }
        }
    }
    Ok((budget.checked.saturating_sub(start), current.unwrap_or_default()))
}

fn run_mutation_readiness(
    connection: &Connection,
    ci: u32,
    resume_pos: Option<&CursorPosition>,
    effective_at_epoch_s: i64,
    max_findings: u32,
    budget: &mut StepBudget,
    findings: &mut Vec<DataPlaneIntegrityFindingV1>,
) -> Result<u32, StepAbort> {
    let start = budget.checked;
    let mut after_rowid = resume_pos.map_or(FIRST_SQLITE_ROWID, |p| p.li);
    let mut has_rowid = resume_pos.is_some_and(|p| p.sp >= 1);
    let mut resume_si = resume_pos.map_or(0u32, |p| p.si);

    let receipt_gt_query = RECEIPT_GUARD_QUERY.replace("WHERE rowid>=?1", "WHERE rowid>?1");

    loop {
        let sql = if !has_rowid || resume_si > 0 { RECEIPT_GUARD_QUERY } else { &receipt_gt_query };
        let next_row: Option<(i64, bool, bool, bool, bool, bool, bool, bool, Option<i64>)> =
            connection
                .prepare_cached(sql)
                .map_err(|_| EngineError::Storage)?
                .query_row(rusqlite::params![after_rowid, 1_i64], |row| {
                    Ok((
                        row.get::<_, i64>(0)?,
                        row.get::<_, bool>(1)?,
                        row.get::<_, bool>(2)?,
                        row.get::<_, bool>(3)?,
                        row.get::<_, bool>(4)?,
                        row.get::<_, bool>(5)?,
                        row.get::<_, bool>(6)?,
                        row.get::<_, bool>(7)?,
                        row.get::<_, Option<i64>>(8)?,
                    ))
                })
                .optional()
                .map_err(|_| EngineError::Storage)?;
        let Some((
            rowid,
            operation_id_ok,
            schema_ok,
            count_ok,
            outcome_ok,
            boundary_ok,
            json_ok,
            gen_ok,
            _pending_count,
        )) = next_row
        else {
            break;
        };

        if resume_si == 0 {
            budget.take(CursorPosition {
                ci,
                sp: u32::from(has_rowid),
                li: after_rowid,
                si: 0,
                ..CursorPosition::default()
            })?;
        }
        after_rowid = rowid;
        has_rowid = true;

        if !(operation_id_ok
            && schema_ok
            && count_ok
            && outcome_ok
            && boundary_ok
            && json_ok
            && gen_ok)
        {
            resume_si = 0;
            let mut item = finding(
                DataPlaneIntegrityFindingCodeV1::MutationReceiptCorrupt,
                DataPlaneIntegritySeverityV1::Error,
            );
            if operation_id_ok {
                item.operation_id = connection
                    .prepare_cached(
                        "SELECT operation_id FROM _fathomdb_actuation_receipts WHERE rowid=?1",
                    )
                    .map_err(|_| EngineError::Storage)?
                    .query_row([rowid], |row| row.get(0))
                    .optional()
                    .map_err(|_| EngineError::Storage)?;
            }
            push_step_finding(findings, item, max_findings)?;
            continue;
        }

        let (operation_id, operations_count, outcome, boundary, json, generation, receipt_scope): (
            String,
            Option<i64>,
            String,
            Option<i64>,
            String,
            Option<String>,
            String,
        ) = connection
            .prepare_cached(
                "SELECT operation_id,operations_count,outcome,resulting_write_boundary,\
                        pending_projection_write_cursors_json,projection_generation_id,scope \
                 FROM _fathomdb_actuation_receipts WHERE rowid=?1",
            )
            .map_err(|_| EngineError::Storage)?
            .query_row([rowid], |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                    row.get(5)?,
                    row.get(6)?,
                ))
            })
            .map_err(|_| EngineError::Storage)?;

        let values: Vec<String> = match serde_json::from_str(&json) {
            Ok(v) => v,
            Err(_) => {
                resume_si = 0;
                let mut item = finding(
                    DataPlaneIntegrityFindingCodeV1::MutationReceiptCorrupt,
                    DataPlaneIntegritySeverityV1::Error,
                );
                item.operation_id = Some(operation_id);
                push_step_finding(findings, item, max_findings)?;
                continue;
            }
        };

        let cursors = values.iter().map(|value| canonical_u64(value)).collect::<Option<Vec<_>>>();
        let coherent = operations_count.is_some_and(|value| (1..=128).contains(&value))
            || (outcome == "erased" && operations_count.is_none());
        let coherent = coherent
            && cursors.as_ref().is_some_and(|items| {
                items.windows(2).all(|pair| pair[0] < pair[1])
                    && items.iter().all(|cursor| *cursor > 0)
                    && operations_count.is_none_or(|count| items.len() <= count as usize)
            })
            && if matches!(outcome.as_str(), "refused" | "erased") {
                values.is_empty() && boundary.is_none() && generation.is_none()
            } else {
                boundary.is_some_and(|value| {
                    value >= 0
                        && cursors.as_ref().and_then(|items| items.last()).is_none_or(|cursor| {
                            u64::try_from(value).ok().is_some_and(|v| v >= *cursor)
                        })
                })
            };
        let max_pending = cursors.as_ref().and_then(|items| items.last()).copied();
        let generation_coherent = match (max_pending, generation.as_deref()) {
            (None, None) => true,
            (None, Some(_)) => false,
            (Some(max_pending), None) => connection
                .prepare_cached(
                    "SELECT EXISTS(SELECT 1 FROM _fathomdb_projection_generations \
                     WHERE origin='legacy_unverified' AND transition_boundary>=?1)",
                )
                .map_err(|_| EngineError::Storage)?
                .query_row([i64::try_from(max_pending).map_err(|_| EngineError::Storage)?], |row| {
                    row.get(0)
                })
                .map_err(|_| EngineError::Storage)?,
            (Some(_), Some(generation_id)) if valid_generation_id(generation_id) => connection
                .prepare_cached(
                    "SELECT EXISTS(SELECT 1 FROM _fathomdb_projection_generations \
                     WHERE generation_id=?1)",
                )
                .map_err(|_| EngineError::Storage)?
                .query_row([generation_id], |row| row.get(0))
                .map_err(|_| EngineError::Storage)?,
            (Some(_), Some(_)) => false,
        };
        if !(coherent && generation_coherent) {
            resume_si = 0;
            let mut item = finding(
                DataPlaneIntegrityFindingCodeV1::MutationReceiptCorrupt,
                DataPlaneIntegritySeverityV1::Error,
            );
            item.operation_id = Some(operation_id);
            push_step_finding(findings, item, max_findings)?;
            continue;
        }

        let start_idx = resume_si.saturating_sub(1) as usize;
        resume_si = 0;
        for (idx, cursor) in cursors.unwrap_or_default().into_iter().enumerate().skip(start_idx) {
            budget.take(CursorPosition {
                ci,
                sp: 1,
                li: rowid,
                si: (idx + 1) as u32,
                ..CursorPosition::default()
            })?;
            if generation.is_none() {
                let mut item = finding(
                    DataPlaneIntegrityFindingCodeV1::MutationReadinessUnavailable,
                    DataPlaneIntegritySeverityV1::Error,
                );
                item.operation_id = Some(operation_id.clone());
                item.write_cursor = Some(cursor);
                push_step_finding(findings, item, max_findings)?;
                continue;
            }
            let owner_exists: bool = connection
                .prepare_cached(
                    "SELECT EXISTS(SELECT 1 FROM _fathomdb_artifact_revisions \
                     WHERE scope=?1 AND write_cursor=?2)",
                )
                .map_err(|_| EngineError::Storage)?
                .query_row(
                    rusqlite::params![
                        &receipt_scope,
                        i64::try_from(cursor).map_err(|_| EngineError::Storage)?
                    ],
                    |row| row.get(0),
                )
                .map_err(|_| EngineError::Storage)?;
            if !owner_exists {
                let mut item = finding(
                    DataPlaneIntegrityFindingCodeV1::MutationReceiptCorrupt,
                    DataPlaneIntegritySeverityV1::Error,
                );
                item.operation_id = Some(operation_id.clone());
                item.projection_generation_id = generation.clone();
                item.write_cursor = Some(cursor);
                push_step_finding(findings, item, max_findings)?;
            } else {
                let expected_generation = crate::ProjectionGenerationId::new(
                    generation.as_ref().expect("validated nonempty generation").clone(),
                )
                .map_err(|_| EngineError::Storage)?;
                match crate::projection_generation::receipt_point_completion_at(
                    connection,
                    &receipt_scope,
                    &operation_id,
                    cursor,
                    &expected_generation,
                    effective_at_epoch_s,
                    crate::ProjectionRuntimeStateV1::Absent,
                ) {
                    Err(EngineError::ProjectionGeneration(error))
                        if error.reason
                            == crate::ProjectionGenerationErrorReason::ProjectionGenerationUnavailable =>
                    {
                        let mut item = finding(
                            DataPlaneIntegrityFindingCodeV1::MutationReadinessUnavailable,
                            DataPlaneIntegritySeverityV1::Error,
                        );
                        item.operation_id = Some(operation_id.clone());
                        item.projection_generation_id = generation.clone();
                        item.write_cursor = Some(cursor);
                        push_step_finding(findings, item, max_findings)?;
                    }
                    Err(EngineError::ProjectionGeneration(error))
                        if error.reason
                            == crate::ProjectionGenerationErrorReason::ProjectionGenerationCorrupt =>
                    {
                        let mut item = finding(
                            DataPlaneIntegrityFindingCodeV1::MutationReadinessCorrupt,
                            DataPlaneIntegritySeverityV1::Error,
                        );
                        item.operation_id = Some(operation_id.clone());
                        item.projection_generation_id = generation.clone();
                        item.write_cursor = Some(cursor);
                        push_step_finding(findings, item, max_findings)?;
                    }
                    Err(EngineError::ProjectionGeneration(_)) => {
                        let mut item = finding(
                            DataPlaneIntegrityFindingCodeV1::MutationReceiptCorrupt,
                            DataPlaneIntegritySeverityV1::Error,
                        );
                        item.operation_id = Some(operation_id.clone());
                        item.projection_generation_id = generation.clone();
                        item.write_cursor = Some(cursor);
                        push_step_finding(findings, item, max_findings)?;
                    }
                    Err(_) => {
                        return Err(StepAbort::Error(
                            DataPlaneIntegrityErrorV1::new(
                                DataPlaneIntegrityErrorReasonV1::IntegrityCorrupt,
                                "",
                            )
                            .into(),
                        ));
                    }
                    Ok(_) => {}
                }
            }
        }
    }
    Ok(budget.checked.saturating_sub(start))
}

fn run_edge_endpoint_integrity(
    connection: &Connection,
    ci: u32,
    resume_pos: Option<&CursorPosition>,
    max_findings: u32,
    budget: &mut StepBudget,
    findings: &mut Vec<DataPlaneIntegrityFindingV1>,
) -> Result<u32, StepAbort> {
    let start = budget.checked;
    let mut after_cursor = resume_pos.map_or(0_i64, |p| p.li);
    let mut resume_si = resume_pos.map_or(0u32, |p| p.si);
    let mut resume_scope =
        resume_pos.and_then(|p| if p.li2 > 0 { Some(p.ls1.clone()) } else { None });

    loop {
        let next_row: Option<(i64, String, String, String, Option<i64>)> = if resume_si > 0 {
            connection
                .prepare_cached(
                    "SELECT write_cursor, scope, from_id, to_id, superseded_at \
                     FROM canonical_edges WHERE write_cursor >= ?1 ORDER BY write_cursor LIMIT 1",
                )
                .map_err(|_| EngineError::Storage)?
                .query_row([after_cursor], |row| {
                    Ok((
                        row.get::<_, i64>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, String>(3)?,
                        row.get::<_, Option<i64>>(4)?,
                    ))
                })
                .optional()
                .map_err(|_| EngineError::Storage)?
        } else {
            connection
                .prepare_cached(EDGE_ENDPOINT_OWNER_QUERY)
                .map_err(|_| EngineError::Storage)?
                .query_row(rusqlite::params![after_cursor, 1_i64], |row| {
                    Ok((
                        row.get::<_, i64>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, String>(3)?,
                        row.get::<_, Option<i64>>(4)?,
                    ))
                })
                .optional()
                .map_err(|_| EngineError::Storage)?
        };
        let Some((cursor, edge_scope, from_id, to_id, superseded_at)) = next_row else {
            break;
        };
        if resume_si == 0 {
            budget.take(CursorPosition {
                ci,
                sp: 0,
                li: after_cursor,
                si: 0,
                ..CursorPosition::default()
            })?;
        }
        after_cursor = cursor;

        if superseded_at.is_some() {
            resume_si = 0;
            resume_scope = None;
            continue;
        }
        let edge_cursor = u64::try_from(cursor).map_err(|_| EngineError::Storage)?;
        let start_ep = resume_si.saturating_sub(1) as usize;
        resume_si = 0;
        for (ep_idx, endpoint) in
            [from_id.as_str(), to_id.as_str()].into_iter().enumerate().skip(start_ep)
        {
            if active_node_exists_in_scope(connection, &edge_scope, endpoint)? {
                resume_scope = None;
                continue;
            }
            // Keyset-stream distinct active scopes in O(1) RAM using the
            // leading-`scope` index via `next_active_node_scope` +
            // `active_node_exists_in_scope`, persisting `ls1 = prev_scope`
            // across `--resume` boundaries.
            let mut cross_scope = false;
            let mut prev_scope = resume_scope.take();
            if other_active_node_scope_exists(connection, &edge_scope)
                .map_err(|_| EngineError::Storage)?
            {
                while let Some(other_scope) =
                    next_active_node_scope(connection, prev_scope.as_deref())
                        .map_err(|_| EngineError::Storage)?
                {
                    if other_scope == edge_scope {
                        prev_scope = Some(other_scope);
                        continue;
                    }
                    budget.take(CursorPosition {
                        ci,
                        sp: 0,
                        li: cursor,
                        li2: i64::from(prev_scope.is_some()),
                        si: (ep_idx + 1) as u32,
                        ls1: prev_scope.clone().unwrap_or_default(),
                        ..CursorPosition::default()
                    })?;
                    if active_node_exists_in_scope(connection, &other_scope, endpoint)? {
                        cross_scope = true;
                        break;
                    }
                    prev_scope = Some(other_scope);
                }
            }
            let (code, severity) = if cross_scope {
                (
                    DataPlaneIntegrityFindingCodeV1::CrossScopeEdgeEndpoint,
                    DataPlaneIntegritySeverityV1::Critical,
                )
            } else {
                (
                    DataPlaneIntegrityFindingCodeV1::DanglingEdgeEndpoint,
                    DataPlaneIntegritySeverityV1::Error,
                )
            };
            let mut item = finding(code, severity);
            item.write_cursor = Some(edge_cursor);
            push_step_finding(findings, item, max_findings)?;
        }
    }
    Ok(budget.checked.saturating_sub(start))
}

pub(super) fn execute_streaming(
    connection: &mut Connection,
    mut request: DataPlaneIntegrityRequestV1,
) -> Result<DataPlaneIntegrityResultV1, EngineError> {
    validate_request(&request)?;
    request.checks.sort_unstable();
    let transaction = connection.transaction().map_err(|_| EngineError::Storage)?;

    let observed_write_boundary = load_next_cursor(&transaction);
    let dependency_generation = integrity_dependency_generation(&transaction)?.unwrap_or(0);
    let mut projection_generation_id = transaction
        .query_row(
            "SELECT generation_id FROM _fathomdb_projection_generation_current WHERE singleton=1",
            [],
            |row| Ok(text_value(row, 0).filter(|value| valid_generation_id(value))),
        )
        .optional()
        .map_err(|_| EngineError::Storage)?
        .flatten()
        .unwrap_or_default();

    let (db_id, read_context_key) = load_cursor_auth_material(&transaction)?;
    let mask = checks_bitmask(&request.checks);
    let fp = compute_snapshot_fingerprint(
        &transaction,
        observed_write_boundary,
        dependency_generation,
        &projection_generation_id,
    )?;

    let resumed = match request.resume_cursor.as_deref() {
        Some(token) => Some(decode_and_verify_cursor(token, &read_context_key, &db_id, mask, &fp)?),
        None => None,
    };

    let effective_at_epoch_s = resumed.as_ref().map_or_else(current_epoch_seconds, |c| c.eff);
    let start_ci = resumed.as_ref().map_or(0u32, |c| c.pos.ci);

    let mut budget = StepBudget::new(request.max_work_units, request.unbounded);
    let mut check_counts = Vec::with_capacity(request.checks.len());
    let mut findings = Vec::new();
    let mut exhausted_pos: Option<CursorPosition> = None;

    for (idx, check) in request.checks.iter().copied().enumerate() {
        let ci = idx as u32;
        if ci < start_ci {
            check_counts.push(DataPlaneIntegrityCheckCountV1 {
                schema_version: SCHEMA_VERSION,
                check,
                checked_count: 0,
                finding_count: 0,
            });
            continue;
        }
        let check_resume = resumed.as_ref().filter(|c| c.pos.ci == ci).map(|c| &c.pos);
        let finding_start = findings.len();
        let checked_start = budget.checked;
        let step_res = match check {
            DataPlaneIntegrityCheckV1::DependencyChain => run_dependency_chain(
                &transaction,
                ci,
                check_resume,
                request.max_findings,
                &mut budget,
                &mut findings,
            ),
            DataPlaneIntegrityCheckV1::ActiveSearchableOrphans => run_active_searchable_orphans(
                &transaction,
                ci,
                check_resume,
                effective_at_epoch_s,
                request.max_findings,
                &mut budget,
                &mut findings,
            ),
            DataPlaneIntegrityCheckV1::ProjectionGeneration => {
                match run_projection_generation(
                    &transaction,
                    ci,
                    check_resume,
                    effective_at_epoch_s,
                    request.max_findings,
                    &mut budget,
                    &mut findings,
                ) {
                    Ok((count, observed)) => {
                        projection_generation_id = observed;
                        Ok(count)
                    }
                    Err(abort) => Err(abort),
                }
            }
            DataPlaneIntegrityCheckV1::MutationReadiness => run_mutation_readiness(
                &transaction,
                ci,
                check_resume,
                effective_at_epoch_s,
                request.max_findings,
                &mut budget,
                &mut findings,
            ),
            DataPlaneIntegrityCheckV1::EdgeEndpointIntegrity => run_edge_endpoint_integrity(
                &transaction,
                ci,
                check_resume,
                request.max_findings,
                &mut budget,
                &mut findings,
            ),
        };

        match step_res {
            Ok(count) => {
                check_counts.push(DataPlaneIntegrityCheckCountV1 {
                    schema_version: SCHEMA_VERSION,
                    check,
                    checked_count: count,
                    finding_count: u32::try_from(findings.len() - finding_start)
                        .map_err(|_| bound_error())?,
                });
            }
            Err(StepAbort::BudgetExhausted(pos)) => {
                check_counts.push(DataPlaneIntegrityCheckCountV1 {
                    schema_version: SCHEMA_VERSION,
                    check,
                    checked_count: budget.checked.saturating_sub(checked_start),
                    finding_count: u32::try_from(findings.len() - finding_start)
                        .map_err(|_| bound_error())?,
                });
                exhausted_pos = Some(pos);
                break;
            }
            Err(StepAbort::Error(err)) => return Err(err),
        }
    }

    let (complete, next_cursor) = match exhausted_pos {
        Some(pos) => {
            let token = encode_cursor(
                &DataPlaneIntegrityCursorV1 {
                    v: 1,
                    db: db_id,
                    checks: mask,
                    eff: effective_at_epoch_s,
                    fp,
                    pos,
                },
                &read_context_key,
            )?;
            (false, Some(token))
        }
        None => (true, None),
    };

    transaction.commit().map_err(|_| EngineError::Storage)?;
    Ok(DataPlaneIntegrityResultV1 {
        schema_version: SCHEMA_VERSION,
        read_boundary: DataPlaneIntegrityBoundaryV1 {
            schema_version: SCHEMA_VERSION,
            effective_at_epoch_s,
            observed_write_boundary,
            dependency_generation,
            projection_generation_id,
        },
        check_counts,
        checked_count: budget.checked,
        findings,
        complete,
        next_cursor,
    })
}

/// Composite row-value keyset query for `canonical_property_values` (`WITHOUT ROWID`,
/// `PRIMARY KEY(entity_class, write_cursor, attr_name)` — all three columns `NOT NULL`).
/// Row-value syntax compiles to an `O(log N)` primary-key B-tree seek instead of
/// `MULTI-INDEX OR` + `USE TEMP B-TREE FOR ORDER BY`.
const CPV_KEYSET_NEXT_SQL: &str = "\
SELECT entity_class, write_cursor, attr_name \
FROM canonical_property_values \
WHERE (entity_class, write_cursor, attr_name) > (?1, ?2, ?3) \
ORDER BY entity_class, write_cursor, attr_name LIMIT 1";

#[cfg(test)]
#[test]
fn cpv_keyset_next_query_uses_primary_key_seek_without_temp_btree() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("cpv-plan.sqlite");
    let engine = crate::Engine::open(&db_path).unwrap().engine;
    engine.close().unwrap();

    let conn = rusqlite::Connection::open(&db_path).unwrap();
    let explain_sql = format!("EXPLAIN QUERY PLAN {CPV_KEYSET_NEXT_SQL}");
    let mut stmt = conn.prepare(&explain_sql).unwrap();
    let details: Vec<String> = stmt
        .query_map(rusqlite::params!["node", 1_i64, "region"], |row| row.get::<_, String>(3))
        .unwrap()
        .collect::<rusqlite::Result<Vec<_>>>()
        .unwrap();
    let joined = details.join(" | ");
    assert!(
        joined.contains("SEARCH canonical_property_values USING PRIMARY KEY"),
        "expected PRIMARY KEY seek, got: {joined}"
    );
    assert!(
        !joined.contains("TEMP B-TREE") && !joined.contains("MULTI-INDEX OR"),
        "unexpected O(N^2) temp B-tree or MULTI-INDEX OR plan: {joined}"
    );
}
