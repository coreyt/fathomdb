use std::{
    io::Read,
    path::{Path, PathBuf},
};

use fathomdb::{
    CompleteErasuresReport, CorruptionLocator, DataPlaneIntegrityErrorReasonV1,
    DataPlaneIntegrityResultV1, DumpProfileReport, DumpRowCountsReport, DumpSchemaReport, Engine,
    EngineError, EngineOpenError, ExciseRecordReport, ExciseReport, Finding, IntegrityReport,
    MeanRecomputeReport, OrphanProvenanceReport, PendingErasure, RebuildKind, RebuildReport,
    SafeExportArtifact, SchemaObject, Section, TraceReport, TruncateWalReport, TruncateWalStatus,
    VerifyEmbedderReport, VerifyEmbedderStatus,
};
use serde_json::{json, Value};

use crate::{
    engine_error_to_outcome, engine_open_error_to_outcome, outcome_to_exit_code, CliOutcome,
};

pub(crate) fn run_doctor_verb<F>(db_path: &std::path::Path, verb: &str, f: F) -> i32
where
    F: FnOnce(&Engine) -> Result<(Value, CliOutcome), EngineError>,
{
    run_doctor_verb_inner(db_path, verb, None, f)
}

/// Variant that overrides the `EngineError` → outcome mapping for verbs
/// with a dedicated failure class (per `cli.md § Error → exit-code
/// mapping`). Example: `doctor safe-export` maps engine errors to
/// `ExportFailure` (66), not the default `Unrecoverable` (70).
pub(crate) fn run_doctor_verb_with_error_outcome<F>(
    db_path: &std::path::Path,
    verb: &str,
    error_outcome: CliOutcome,
    f: F,
) -> i32
where
    F: FnOnce(&Engine) -> Result<(Value, CliOutcome), EngineError>,
{
    run_doctor_verb_inner(db_path, verb, Some(error_outcome), f)
}

pub(crate) fn run_doctor_verb_inner<F>(
    db_path: &std::path::Path,
    verb: &str,
    error_outcome: Option<CliOutcome>,
    f: F,
) -> i32
where
    F: FnOnce(&Engine) -> Result<(Value, CliOutcome), EngineError>,
{
    let opened = match Engine::open(db_path.to_path_buf()) {
        Ok(o) => o,
        Err(err) => return emit_engine_open_error(verb, &err),
    };
    match f(&opened.engine) {
        Ok((value, outcome)) => {
            println!("{value}");
            outcome_to_exit_code(outcome)
        }
        Err(err) => match error_outcome {
            Some(outcome) => emit_engine_error_with_outcome(verb, &err, outcome),
            None => emit_engine_error(verb, &err),
        },
    }
}

/// Open the engine for `recover`, invoke `f`, print the JSON, and map the
/// outcome to `RECOVERY_ACCEPTED_LOSS` (64) on success.
pub(crate) fn wire_recover<F>(db_path: &std::path::Path, sub_verb: &str, f: F) -> i32
where
    F: FnOnce(&Engine) -> Result<Value, EngineError>,
{
    let opened = match Engine::open(db_path.to_path_buf()) {
        Ok(o) => o,
        Err(err) => return emit_engine_open_error(sub_verb, &err),
    };
    match f(&opened.engine) {
        Ok(value) => {
            println!("{value}");
            outcome_to_exit_code(CliOutcome::RecoveryAcceptedLoss)
        }
        Err(err) => emit_engine_error(sub_verb, &err),
    }
}

pub(crate) fn emit_engine_error(verb: &str, err: &EngineError) -> i32 {
    emit_engine_error_with_outcome(verb, err, engine_error_to_outcome(err))
}

pub(crate) fn emit_engine_error_with_outcome(
    verb: &str,
    err: &EngineError,
    outcome: CliOutcome,
) -> i32 {
    let payload = json!({
        "status": "error",
        "verb": verb,
        "code": engine_error_code(err),
        "detail": err.to_string(),
    });
    println!("{payload}");
    outcome_to_exit_code(outcome)
}

pub(crate) fn emit_data_plane_integrity_error(error: &EngineError) -> i32 {
    match error {
        EngineError::DataPlaneIntegrity(error) => {
            let outcome = if error.reason == DataPlaneIntegrityErrorReasonV1::InspectionNotQuiescent
            {
                CliOutcome::LockHeld
            } else {
                CliOutcome::Unrecoverable
            };
            emit_data_plane_integrity_error_fields(
                error.reason.as_str(),
                &error.field_path,
                outcome,
            )
        }
        _ => emit_data_plane_integrity_error_fields(
            DataPlaneIntegrityErrorReasonV1::IntegrityCorrupt.as_str(),
            "",
            CliOutcome::Unrecoverable,
        ),
    }
}

pub(crate) fn emit_data_plane_integrity_error_fields(
    reason: &str,
    field_path: &str,
    outcome: CliOutcome,
) -> i32 {
    let payload = json!({
        "schemaVersion": "fathomdb.doctor.data-plane-integrity.v1",
        "status": "error",
        "verb": "data-plane-integrity",
        "code": "FDB_DATA_PLANE_INTEGRITY",
        "reason": reason,
        "fieldPath": field_path,
    });
    println!("{payload}");
    outcome_to_exit_code(outcome)
}

pub(crate) fn emit_engine_open_error(verb: &str, err: &EngineOpenError) -> i32 {
    let outcome = engine_open_error_to_outcome(err);
    println!("{}", engine_open_error_json(verb, err));
    outcome_to_exit_code(outcome)
}

pub(crate) fn engine_open_error_json(verb: &str, err: &EngineOpenError) -> Value {
    let mut payload = json!({
        "status": "error", "verb": verb,
        "code": engine_open_error_code(err), "detail": err.to_string(),
    });
    match err {
        EngineOpenError::VectorEquivalenceMismatch { reason } => {
            payload["reason"] = json!(reason);
        }
        EngineOpenError::VectorVerification { probe_ordinal, cause } => {
            use fathomdb::VectorVerificationFailure as Cause;
            use fathomdb_embedder_api::EmbedderError as Provider;
            payload["probeOrdinal"] = json!(probe_ordinal);
            payload["causeCode"] = json!(cause.code());
            payload["causeMessage"] = json!(match cause {
                Cause::Panic { message } | Cause::InvalidState { message } => message.clone(),
                Cause::Provider(
                    Provider::Failed { message }
                    | Provider::CudaPoolExhausted { message, .. }
                    | Provider::CudaPrivateBuildRefused { message, .. },
                ) => message.clone(),
                Cause::Provider(error) => format!("{error:?}"),
                _ => cause.code().to_string(),
            });
            let (kind, provider) = match cause {
                Cause::Provider(error) => {
                    let (kind, code, details) = match error {
                        Provider::Failed { message } => {
                            ("failed", "EmbedderError", json!({ "message": message }))
                        }
                        Provider::Timeout => ("timeout", "EmbedderError", Value::Null),
                        Provider::CudaPoolExhausted { ordinal, max_size_bytes, message } => (
                            "cuda_pool_exhausted",
                            "CudaPoolExhaustedError",
                            json!({ "ordinal": ordinal, "maxSizeBytes": max_size_bytes, "message": message }),
                        ),
                        Provider::CudaContextLost {
                            recorded_context_id,
                            current_context_id,
                            driver_error,
                            operation,
                        } => (
                            "cuda_context_lost",
                            "CudaContextLostError",
                            json!({ "recordedContextId": recorded_context_id.to_string(), "currentContextId": current_context_id.map(|id| id.to_string()), "driverError": driver_error, "operation": operation }),
                        ),
                        Provider::CudaPrivateBuildRefused { ordinal, message } => (
                            "cuda_private_build_refused",
                            "CudaPrivateBuildRefusedError",
                            json!({ "ordinal": ordinal, "message": message }),
                        ),
                        _ => ("unknown", "EmbedderError", Value::Null),
                    };
                    (
                        json!(kind),
                        json!({ "code": code, "message": error.to_string(), "payload": details }),
                    )
                }
                _ => (Value::Null, Value::Null),
            };
            payload["providerKind"] = kind;
            payload["providerError"] = provider;
        }
        _ => {}
    }
    payload
}

pub(crate) fn engine_error_code(err: &EngineError) -> &'static str {
    match err {
        EngineError::Storage => "StorageError",
        EngineError::Projection => "ProjectionError",
        EngineError::Vector => "VectorError",
        EngineError::Embedder => "EmbedderError",
        EngineError::RerankerDevicePolicy(_) => "RerankerDevicePolicyError",
        EngineError::CudaPoolExhausted { .. } => "CudaPoolExhaustedError",
        EngineError::CudaContextLost { .. } => "CudaContextLostError",
        EngineError::CudaPrivateBuildRefused { .. } => "CudaPrivateBuildRefusedError",
        EngineError::EmbedderNotConfigured => "EmbedderNotConfiguredError",
        EngineError::EmbedderRequired(_) => "EmbedderRequiredError",
        EngineError::KindNotVectorIndexed => "KindNotVectorIndexedError",
        EngineError::EmbedderDimensionMismatch { .. } => "EmbedderDimensionMismatchError",
        EngineError::Scheduler => "SchedulerError",
        EngineError::OpStore => "OpStoreError",
        EngineError::WriteValidation => "WriteValidationError",
        EngineError::Provenance(_) => "ProvenanceError",
        EngineError::Dependency(_) => "DependencyError",
        EngineError::DependencyClosure(_) => "DependencyClosureError",
        EngineError::Actuation(_) => "ActuationError",
        EngineError::SchemaValidation => "SchemaValidationError",
        EngineError::Overloaded => "OverloadedError",
        EngineError::Closing => "ClosingError",
        EngineError::Maintenance(_) => "MaintenanceError",
        EngineError::Extractor => "ExtractorError",
        EngineError::Consolidator => "ConsolidatorError",
        // G4 (Slice 35) — filter predicate construction error.
        EngineError::InvalidFilter { .. } => "InvalidFilterError",
        EngineError::FrozenRead(_) => "FrozenReadError",
        EngineError::Page(_) => "PageError",
        EngineError::Evidence(_) => "EvidenceError",
        EngineError::DependencyTrace(_) => "FDB_DEPENDENCY_TRACE",
        EngineError::GraphExpansion(_) => "GraphExpansionError",
        EngineError::DataPlaneIntegrity(_) => "FDB_DATA_PLANE_INTEGRITY",
        EngineError::InvalidArgument { .. } => "InvalidArgumentError",
        // 0.8.18 Slice 5 (#5 vector-equivalence probe) — query-time dense refusal.
        EngineError::VectorEquivalenceMismatch { .. } => "VectorEquivalenceMismatchError",
        // OPP-12 Phase-1 (0.8.19 Slice 10) — lifecycle-verb typed errors.
        EngineError::IllegalTransition { .. } => "IllegalTransitionError",
        EngineError::NotLifecycleAddressable { .. } => "NotLifecycleAddressableError",
        // 0.8.20 Slice 5b (R-20-E5) — erasure verb could not finish at rest.
        EngineError::ErasureIncomplete { .. } => "ErasureIncompleteError",
        // 0.8.20 Slice 15d (R-20-PR) — destructive projection change refused.
        EngineError::ProjectionDestructive { .. } => "ProjectionDestructiveError",
        EngineError::ProjectionGeneration(_) => "ProjectionGenerationError",
        EngineError::ScopeViolation { .. } => "ScopeViolationError",
    }
}

pub(crate) fn engine_open_error_code(err: &EngineOpenError) -> &'static str {
    match err {
        EngineOpenError::RuntimeConfiguration(_) => "RuntimeConfigurationError",
        EngineOpenError::EngineConfiguration(_) => "EngineConfigurationError",
        EngineOpenError::DatabaseLocked { .. } => "DatabaseLockedError",
        EngineOpenError::DatabaseNotFound { .. } => "DatabaseNotFoundError",
        EngineOpenError::Corruption(detail) => detail.recovery_hint.code,
        EngineOpenError::IncompatibleSchemaVersion { .. } => "IncompatibleSchemaVersionError",
        EngineOpenError::MigrationError { .. } => "MigrationError",
        EngineOpenError::EmbedderIdentityMismatch { .. } => "EmbedderIdentityMismatchError",
        EngineOpenError::EmbedderDimensionMismatch { .. } => "EmbedderDimensionMismatchError",
        EngineOpenError::Embedder(_) => "EmbedderError",
        EngineOpenError::EmbedDevicePolicy(_) => "EmbedDevicePolicyError",
        EngineOpenError::RerankerDevicePolicy(_) => "RerankerDevicePolicyError",
        EngineOpenError::CudaPoolExhausted { .. } => "CudaPoolExhaustedError",
        EngineOpenError::CudaContextLost { .. } => "CudaContextLostError",
        EngineOpenError::CudaPrivateBuildRefused { .. } => "CudaPrivateBuildRefusedError",
        EngineOpenError::VectorEquivalenceMismatch { .. } => "VectorEquivalenceMismatchError",
        EngineOpenError::VectorVerification { .. } => "VectorVerificationError",
        EngineOpenError::Io { .. } => "IoError",
    }
}

// ---- JSON serializers for engine report types ----

pub(crate) fn data_plane_integrity_outcome(
    report: DataPlaneIntegrityResultV1,
) -> (Value, CliOutcome) {
    let has_findings = !report.findings.is_empty();
    let status = if has_findings { "findings" } else { "clean" };
    let check_counts = report
        .check_counts
        .iter()
        .map(|count| {
            json!({
                "schemaVersion": count.schema_version,
                "check": count.check.as_str(),
                "checkedCount": count.checked_count,
                "findingCount": count.finding_count,
            })
        })
        .collect::<Vec<_>>();
    let findings = report
        .findings
        .iter()
        .map(|finding| {
            json!({
                "schemaVersion": finding.schema_version,
                "code": finding.code.as_str(),
                "severity": finding.severity.as_str(),
                "artifactRevisionIds": finding.artifact_revision_ids,
                "dependencyId": finding.dependency_id,
                "projectionGenerationId": finding.projection_generation_id,
                "operationId": finding.operation_id,
                "writeCursor": finding.write_cursor.map(|value| value.to_string()),
            })
        })
        .collect::<Vec<_>>();
    let body = json!({
        "schemaVersion": "fathomdb.doctor.data-plane-integrity.v1",
        "status": status,
        "report": {
            "schemaVersion": report.schema_version,
            "readBoundary": {
                "schemaVersion": report.read_boundary.schema_version,
                "effectiveAtEpochS": report.read_boundary.effective_at_epoch_s,
                "observedWriteBoundary": report.read_boundary.observed_write_boundary.to_string(),
                "dependencyGeneration": report.read_boundary.dependency_generation.to_string(),
                "projectionGenerationId": report.read_boundary.projection_generation_id,
            },
            "checkCounts": check_counts,
            "checkedCount": report.checked_count,
            "findings": findings,
            "complete": report.complete,
            "nextCursor": report.next_cursor,
        },
    });
    (body, if has_findings { CliOutcome::Findings } else { CliOutcome::Clean })
}

pub(crate) fn integrity_report_outcome(report: &IntegrityReport) -> (Value, CliOutcome) {
    let any_findings = matches!(report.physical, Section::Findings(_))
        || matches!(report.logical, Section::Findings(_))
        || matches!(report.semantic, Section::Findings(_));
    let body = json!({
        "verb": "check-integrity",
        "physical": section_json(&report.physical),
        "logical": section_json(&report.logical),
        "semantic": section_json(&report.semantic),
    });
    let outcome = if any_findings { CliOutcome::Findings } else { CliOutcome::Clean };
    (body, outcome)
}

pub(crate) fn integrity_report_with_erasures(
    report: &IntegrityReport,
    pending: &[PendingErasure],
    requested_path: &Path,
    canonical_path: &Path,
) -> (Value, CliOutcome) {
    let (mut body, mut outcome) = integrity_report_outcome(report);
    if !pending.is_empty() {
        let frames = wal_frames_without_checkpoint(canonical_path);
        let findings = body["logical"]["findings"].as_array_mut().expect("logical findings array");
        for closure in pending {
            let telemetry_blocked = closure.blocker.as_deref() == Some("telemetry_redaction");
            let detail = if telemetry_blocked {
                "The original telemetry sink is required. Reattach that sink and retry the exact originating erasure; this offline command cannot discharge its redaction."
            } else {
                "Physical erasure remains owed. Stop the application before recovery."
            };
            let remediation = if telemetry_blocked {
                json!({"argv": null})
            } else {
                json!({"argv": [
                    "fathomdb", "recover", "--accept-data-loss", "--complete-erasures",
                    requested_path.to_string_lossy()
                ]})
            };
            findings.push(json!({
                "code": "E_ERASURE_INCOMPLETE",
                "stage": "PhysicalErasure",
                "locator": {"kind": "table_row", "table": "_fathomdb_dependency_closures", "rowid": 0},
                "doc_anchor": "design/recovery.md#erasure-incomplete",
                "detail": detail,
                "closure_id": closure.closure_id,
                "cause": closure.cause,
                "phase": closure.phase,
                "blocker": closure.blocker.as_deref().unwrap_or("wal_checkpoint"),
                "sequence": closure.sequence,
                "wal_frames": frames,
                "source_id": "[redacted]",
                "remediation": remediation,
            }));
        }
        body["logical"]["status"] = json!("findings");
        outcome = CliOutcome::Findings;
    }
    (body, outcome)
}

pub(crate) fn wal_frames_without_checkpoint(path: &Path) -> Option<u64> {
    let mut sidecar = path.as_os_str().to_os_string();
    sidecar.push("-wal");
    let wal = PathBuf::from(sidecar);
    let mut file = match std::fs::File::open(wal) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Some(0),
        Err(_) => return None,
    };
    let len = file.metadata().ok()?.len();
    if len == 0 {
        return Some(0);
    }
    let mut header = [0u8; 12];
    file.read_exact(&mut header).ok()?;
    let magic = u32::from_be_bytes(header[0..4].try_into().ok()?);
    if ![0x377f0682, 0x377f0683].contains(&magic) {
        return None;
    }
    let page_size = u32::from_be_bytes(header[8..12].try_into().ok()?);
    let page_size = if page_size == 1 { 65_536 } else { page_size };
    if !(512..=65_536).contains(&page_size) || !page_size.is_power_of_two() || len < 32 {
        return None;
    }
    Some((len - 32) / (u64::from(page_size) + 24))
}

pub(crate) fn section_json(section: &Section) -> Value {
    match section {
        Section::Clean => json!({ "status": "clean", "findings": [] }),
        Section::Findings(findings) => json!({
            "status": "findings",
            "findings": findings.iter().map(finding_json).collect::<Vec<_>>(),
        }),
    }
}

pub(crate) fn finding_json(f: &Finding) -> Value {
    json!({
        "code": f.code,
        "stage": f.stage,
        "locator": locator_json(&f.locator),
        "doc_anchor": f.doc_anchor,
        "detail": f.detail,
    })
}

pub(crate) fn locator_json(loc: &CorruptionLocator) -> Value {
    match loc {
        CorruptionLocator::FileOffset { offset } => {
            json!({ "kind": "file_offset", "offset": offset })
        }
        CorruptionLocator::PageId { page } => json!({ "kind": "page_id", "page": page }),
        CorruptionLocator::TableRow { table, rowid } => {
            json!({ "kind": "table_row", "table": table, "rowid": rowid })
        }
        CorruptionLocator::Vec0ShadowRow { partition, rowid } => {
            json!({ "kind": "vec0_shadow_row", "partition": partition, "rowid": rowid })
        }
        CorruptionLocator::MigrationStep { from, to } => {
            json!({ "kind": "migration_step", "from": from, "to": to })
        }
        CorruptionLocator::OpaqueSqliteError { sqlite_extended_code } => {
            json!({
                "kind": "opaque_sqlite_error",
                "sqlite_extended_code": sqlite_extended_code,
            })
        }
    }
}

pub(crate) fn safe_export_json(a: &SafeExportArtifact) -> Value {
    json!({
        "verb": "safe-export",
        "export_path": a.export_path.to_string_lossy(),
        "manifest_path": a.manifest_path.to_string_lossy(),
        "manifest_sha256": a.manifest_sha256,
    })
}

pub(crate) fn trace_report_json(t: &TraceReport) -> Value {
    json!({
        "verb": "trace",
        "source_ref": t.source_ref,
        "events": t.events.iter().map(|e| json!({
            "write_cursor": e.write_cursor,
            "kind": e.kind,
            "table": e.table,
        })).collect::<Vec<_>>(),
    })
}

pub(crate) fn rebuild_report_json(verb: &'static str, r: &RebuildReport) -> Value {
    let kind = match r.kind {
        RebuildKind::Projections => "projections",
        RebuildKind::Vec0 => "vec0",
    };
    json!({
        "verb": verb,
        "kind": kind,
        "rows_invalidated": r.rows_invalidated,
        "rows_rebuilt": r.rows_rebuilt,
        "projection_cursor_after": r.projection_cursor_after,
    })
}

pub(crate) fn excise_report_json(r: &ExciseReport) -> Value {
    json!({
        "verb": "excise-source",
        "source_ref": r.source_ref,
        "nodes_excised": r.nodes_excised,
        "edges_excised": r.edges_excised,
        "projections_invalidated": r.projections_invalidated,
        "completed_pending_erasure": r.completed_pending_erasure,
    })
}

/// 0.8.20 Slice 5b (R-20-E7). Emits the audit DIGEST, never the erased
/// `record_key` — a record key is arbitrary caller-supplied text and may itself
/// be the identifier being erased, so echoing it into CLI output (and thence
/// into an operator's shell history or log pipeline) would defeat the erasure.
pub(crate) fn excise_record_report_json(r: &ExciseRecordReport) -> Value {
    json!({
        "verb": "excise-record",
        "collection": r.collection,
        "record_digest": r.record_digest,
        "records_excised": r.records_excised,
        "state_rows_excised": r.state_rows_excised,
    })
}

pub(crate) fn verify_embedder_report_json(r: &VerifyEmbedderReport) -> Value {
    let status = match r.status {
        VerifyEmbedderStatus::Match => "match",
        VerifyEmbedderStatus::IdentityMismatch => "identity_mismatch",
        VerifyEmbedderStatus::DimensionMismatch => "dimension_mismatch",
        VerifyEmbedderStatus::BothMismatch => "both_mismatch",
    };
    json!({
        "verb": "verify-embedder",
        "stored_identity": r.stored_identity,
        "stored_dimension": r.stored_dimension,
        "supplied_identity": r.supplied_identity,
        "supplied_dimension": r.supplied_dimension,
        "status": status,
    })
}

pub(crate) fn schema_object_json(o: &SchemaObject) -> Value {
    json!({ "name": o.name, "sql": o.sql })
}

pub(crate) fn dump_schema_report_json(r: &DumpSchemaReport) -> Value {
    json!({
        "verb": "dump-schema",
        "user_version": r.user_version,
        "tables": r.tables.iter().map(schema_object_json).collect::<Vec<_>>(),
        "indexes": r.indexes.iter().map(schema_object_json).collect::<Vec<_>>(),
    })
}

/// 0.7.2 PR-2b — `doctor recompute-mean` `--json` normative contract.
pub(crate) fn recompute_mean_report_json(r: &MeanRecomputeReport) -> Value {
    json!({
        "verb": "recompute-mean",
        "status": "ok",
        "dim": r.dim,
        "old_doc_count": r.old_doc_count,
        "doc_count_requantized": r.doc_count_requantized,
        "drift_cos_before": r.drift_cos_before,
        "mean_was_pinned": r.mean_was_pinned,
        "elapsed_ms": r.elapsed_ms,
    })
}

pub(crate) fn dump_row_counts_report_json(r: &DumpRowCountsReport) -> Value {
    json!({
        "verb": "dump-row-counts",
        "counts": r.counts.iter().map(|c| json!({
            "name": c.name,
            "rows": c.rows,
        })).collect::<Vec<_>>(),
    })
}

pub(crate) fn orphan_provenance_report_json(r: &OrphanProvenanceReport) -> Value {
    json!({
        "verb": "orphan-provenance",
        "sources": r.sources.iter().map(|s| json!({
            "source_id": s.source_id,
            "rows": s.rows,
            "governed_rows": s.governed_rows,
            "reserved": s.reserved,
        })).collect::<Vec<_>>(),
        "total_rows": r.total_rows,
        "unerasable_rows": r.unerasable_rows,
    })
}

pub(crate) fn dump_profile_report_json(r: &DumpProfileReport) -> Value {
    json!({
        "verb": "dump-profile",
        "embedder_identity": r.embedder_identity,
        "embedder_dimension": r.embedder_dimension,
        "vectorized_kinds": r.vectorized_kinds,
    })
}

pub(crate) fn truncate_wal_report_json(r: &TruncateWalReport) -> Value {
    let status = match r.status {
        TruncateWalStatus::Done => "done",
        TruncateWalStatus::Busy => "busy",
    };
    json!({
        "verb": "truncate-wal",
        "status": status,
        "busy": r.busy,
        "log_frames": r.log_frames,
        "checkpointed_frames": r.checkpointed_frames,
        "discarded_corrupt_wal": r.discarded_corrupt_wal,
    })
}

pub(crate) fn complete_erasures_report_json(r: &CompleteErasuresReport) -> Value {
    let status = if r.closure_ids.is_empty() {
        "clean"
    } else if r.status == TruncateWalStatus::Done {
        "done"
    } else {
        "busy"
    };
    json!({
        "verb": "complete-erasures",
        "status": status,
        "closure_ids": r.closure_ids,
        "closures": r.closure_ids.iter().map(|id| json!({
            "closure_id": id,
            "status": status,
        })).collect::<Vec<_>>(),
        "busy": r.busy,
        "log_frames": r.log_frames,
        "checkpointed_frames": r.checkpointed_frames,
    })
}
