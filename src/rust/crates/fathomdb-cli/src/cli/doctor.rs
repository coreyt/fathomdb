use fathomdb::{
    compact_offline, inspect_data_plane_integrity, verify_export_file, CheckIntegrityOpts,
    DataPlaneIntegrityCheckV1, DataPlaneIntegrityRequestV1, EngineOpenError, VerifyExportError,
};
use serde_json::{json, Value};

use super::args::{effective_dump_limit, DoctorCommand};
use super::doctor_gpu::{
    run_doctor_cuda_allocator, run_doctor_cuda_libraries, run_doctor_gpu, run_doctor_platform,
    run_doctor_reranker_gpu, run_doctor_warm_cache,
};
use super::output::{
    data_plane_integrity_outcome, dump_profile_report_json, dump_row_counts_report_json,
    dump_schema_report_json, emit_data_plane_integrity_error,
    emit_data_plane_integrity_error_fields, integrity_report_with_erasures,
    orphan_provenance_report_json, recompute_mean_report_json, run_doctor_verb,
    run_doctor_verb_with_error_outcome, safe_export_json, trace_report_json,
    verify_embedder_report_json,
};
use crate::{exit_code, outcome_to_exit_code, CliOutcome};

pub(crate) fn run_doctor(cmd: DoctorCommand) -> i32 {
    match cmd {
        DoctorCommand::Gpu(args) => run_doctor_gpu(args),
        DoctorCommand::Platform(args) => run_doctor_platform(args),
        DoctorCommand::RerankerGpu(args) => run_doctor_reranker_gpu(args),
        DoctorCommand::CudaAllocator(args) => run_doctor_cuda_allocator(args),
        DoctorCommand::CudaLibraries(args) => run_doctor_cuda_libraries(args),
        DoctorCommand::CheckIntegrity(args) => {
            let opts = CheckIntegrityOpts { full: args.full };
            run_doctor_verb(&args.db_path, "check-integrity", |e| {
                let report = e.check_integrity(opts)?;
                let pending = e.pending_erasures()?;
                Ok(integrity_report_with_erasures(&report, &pending, &args.db_path, e.path()))
            })
        }
        DoctorCommand::DataPlaneIntegrity(args) => {
            let checks = if args.checks.is_empty() {
                None
            } else {
                let mut parsed = Vec::with_capacity(args.checks.len());
                for (index, check) in args.checks.iter().enumerate() {
                    parsed.push(match check.as_str() {
                        "dependency_chain" => DataPlaneIntegrityCheckV1::DependencyChain,
                        "active_searchable_orphans" => {
                            DataPlaneIntegrityCheckV1::ActiveSearchableOrphans
                        }
                        "projection_generation" => DataPlaneIntegrityCheckV1::ProjectionGeneration,
                        "mutation_readiness" => DataPlaneIntegrityCheckV1::MutationReadiness,
                        "edge_endpoint_integrity" => {
                            DataPlaneIntegrityCheckV1::EdgeEndpointIntegrity
                        }
                        _ => {
                            return emit_data_plane_integrity_error_fields(
                                "integrity_check_invalid",
                                &format!("/checks/{index}"),
                                CliOutcome::Unrecoverable,
                            );
                        }
                    });
                }
                Some(parsed)
            };
            let max_work_units = args.max_work_units.unwrap_or(10_000);
            let request_result = match checks {
                Some(checks) => {
                    DataPlaneIntegrityRequestV1::new(checks, max_work_units, args.max_findings)
                }
                None => DataPlaneIntegrityRequestV1::all(max_work_units, args.max_findings),
            };
            let mut request = match request_result {
                Ok(request) => request,
                Err(error) => {
                    return emit_data_plane_integrity_error_fields(
                        error.reason.as_str(),
                        &error.field_path,
                        CliOutcome::Unrecoverable,
                    );
                }
            };
            if let Some(cursor) = args.resume {
                request = request.with_resume_cursor(cursor);
            }
            if args.unbounded {
                request = request.with_unbounded(true);
            }
            match inspect_data_plane_integrity(&args.db_path, request) {
                Ok(report) => {
                    let (value, outcome) = data_plane_integrity_outcome(report);
                    println!("{value}");
                    outcome_to_exit_code(outcome)
                }
                Err(error) => emit_data_plane_integrity_error(&error),
            }
        }
        DoctorCommand::SafeExport(args) => {
            let manifest = args.manifest.clone().unwrap_or_else(|| {
                let mut p = args.out.clone();
                let name = p
                    .file_name()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "export".to_string());
                p.set_file_name(format!("{name}.manifest.json"));
                p
            });
            run_doctor_verb_with_error_outcome(
                &args.db_path,
                "safe-export",
                CliOutcome::ExportFailure,
                |e| {
                    e.safe_export(&args.out, &manifest)
                        .map(|r| (safe_export_json(&r), CliOutcome::Clean))
                },
            )
        }
        DoctorCommand::Trace(args) => run_doctor_verb(&args.db_path, "trace", |e| {
            e.trace_source_ref(&args.source_ref).map(|r| (trace_report_json(&r), CliOutcome::Clean))
        }),
        DoctorCommand::VerifyEmbedder(args) => {
            let identity = args.identity.clone();
            let dimension = args.dimension;
            run_doctor_verb(&args.db_path, "verify-embedder", |e| {
                e.verify_embedder(&identity, dimension)
                    .map(|r| (verify_embedder_report_json(&r), CliOutcome::Clean))
            })
        }
        DoctorCommand::DumpSchema(args) => run_doctor_verb(&args.db_path, "dump-schema", |e| {
            e.dump_schema().map(|r| (dump_schema_report_json(&r), CliOutcome::Clean))
        }),
        DoctorCommand::DumpRowCounts(args) => {
            run_doctor_verb(&args.db_path, "dump-row-counts", |e| {
                e.dump_row_counts().map(|r| (dump_row_counts_report_json(&r), CliOutcome::Clean))
            })
        }
        DoctorCommand::DumpProfile(args) => run_doctor_verb(&args.db_path, "dump-profile", |e| {
            e.dump_profile().map(|r| (dump_profile_report_json(&r), CliOutcome::Clean))
        }),
        DoctorCommand::OrphanProvenance(args) => {
            run_doctor_verb(&args.db_path, "orphan-provenance", |e| {
                e.orphan_provenance().map(|r| {
                    // An un-erasable row is actionable non-clean state: the
                    // database holds content no erasure request can reach.
                    // Everything else (including `_legacy:` rows, which ARE
                    // erasable through the operator seam) is merely reported.
                    let outcome = if r.unerasable_rows > 0 {
                        CliOutcome::Findings
                    } else {
                        CliOutcome::Clean
                    };
                    (orphan_provenance_report_json(&r), outcome)
                })
            })
        }
        DoctorCommand::MigrationHistory(args) => {
            match fathomdb::read_migration_history(&args.db_path) {
                Ok((schema_version, rows)) => {
                    let entries: Vec<Value> = rows
                        .iter()
                        .map(|r| {
                            json!({
                                "to_version": r.to_version,
                                "from_version": r.from_version,
                                "step_id": r.step_id,
                                "step_checksum_sha256": r.step_checksum_sha256,
                                "applied_at_ms": r.applied_at_ms,
                                "fathomdb_version": r.fathomdb_version,
                                "backup_sha256": r.backup_sha256,
                                "duration_ms": r.duration_ms,
                                "mode": r.mode,
                            })
                        })
                        .collect();
                    let payload = json!({
                        "verb": "migration-history",
                        "status": "ok",
                        "db_path": args.db_path.to_string_lossy(),
                        "schema_version": schema_version,
                        "entries": entries,
                    });
                    println!("{payload}");
                    exit_code::OK
                }
                Err(err) => {
                    let payload = json!({
                        "verb": "migration-history",
                        "status": "error",
                        "code": err.code.as_str(),
                        "message": err.message,
                        "db_path": args.db_path.to_string_lossy(),
                    });
                    println!("{payload}");
                    outcome_to_exit_code(super::migrate::migrate_error_to_outcome(&err))
                }
            }
        }
        DoctorCommand::VerifyExport(args) => match verify_export_file(&args.export_path) {
            Ok(report) => {
                let payload = json!({
                    "verb": "verify-export",
                    "status": "ok",
                    "path": report.path.to_string_lossy(),
                    "sha256": report.sha256,
                    "bytes": report.bytes,
                    "schema_version": report.schema_version,
                    "integrity": report.integrity,
                });
                println!("{payload}");
                exit_code::OK
            }
            Err(VerifyExportError::Corrupt { code, message }) => {
                let payload = json!({
                    "verb": "verify-export",
                    "status": "corrupt",
                    "path": args.export_path.to_string_lossy(),
                    "code": code,
                    "message": message,
                });
                println!("{payload}");
                exit_code::DOCTOR_FOUND_ISSUES
            }
            Err(VerifyExportError::Unavailable { code, message }) => {
                let payload = json!({
                    "verb": "verify-export",
                    "status": "error",
                    "path": args.export_path.to_string_lossy(),
                    "code": code,
                    "message": message,
                });
                println!("{payload}");
                exit_code::UNRECOVERABLE
            }
        },
        DoctorCommand::Compact(args) => match compact_offline(&args.db_path, args.max_pages) {
            Ok(report) => {
                let payload = json!({
                    "verb": "compact",
                    "status": "ok",
                    "db_path": args.db_path.to_string_lossy(),
                    "auto_vacuum_mode": report.auto_vacuum_mode,
                    "page_count_before": report.page_count_before,
                    "page_count_after": report.page_count_after,
                    "freelist_before": report.freelist_before,
                    "freelist_after": report.freelist_after,
                    "pages_reclaimed": report.pages_reclaimed,
                    "wal_busy": report.wal_busy,
                    "wal_log": report.wal_log,
                    "wal_checkpointed": report.wal_checkpointed,
                });
                println!("{payload}");
                exit_code::OK
            }
            Err(err) => {
                let (code, exit) = match &err {
                    EngineOpenError::DatabaseLocked { .. } => ("E_LOCK_HELD", exit_code::LOCK_HELD),
                    EngineOpenError::IncompatibleSchemaVersion { .. } => {
                        ("E_SCHEMA_VERSION_MISMATCH", exit_code::UNRECOVERABLE)
                    }
                    EngineOpenError::Corruption(detail) => {
                        (detail.recovery_hint.code, exit_code::DOCTOR_FOUND_ISSUES)
                    }
                    _ => ("E_COMPACT_FAILED", exit_code::UNRECOVERABLE),
                };
                let payload = json!({
                    "verb": "compact",
                    "status": "error",
                    "db_path": args.db_path.to_string_lossy(),
                    "code": code,
                    "message": err.to_string(),
                });
                println!("{payload}");
                exit
            }
        },
        DoctorCommand::WarmCache(args) => run_doctor_warm_cache(args),
        DoctorCommand::RecomputeMean(args) => {
            run_doctor_verb(&args.db_path, "recompute-mean", |e| {
                e.recompute_mean().map(|r| (recompute_mean_report_json(&r), CliOutcome::Clean))
            })
        }
        DoctorCommand::DumpMutations(args) => {
            let limit = effective_dump_limit(args.limit);
            run_doctor_verb(&args.db_path, "dump-mutations", |e| {
                // Read over the EXISTING Slice-30 seam (Slice-33 index-driven).
                // The rows are serialized INLINE below so `OpStoreRow` is never
                // named / re-exported — the facade public-type set is untouched.
                e.read_mutations(&args.collection, args.after_id, limit).map(|rows| {
                    let row_values = rows
                        .iter()
                        .map(|r| {
                            json!({
                                "id": r.id,
                                "collection": r.collection,
                                "record_key": r.record_key,
                                "op_kind": r.op_kind,
                                "payload": r.payload,
                                "schema_id": r.schema_id,
                                "write_cursor": r.write_cursor,
                            })
                        })
                        .collect::<Vec<_>>();
                    // `next_after_id` = the last row's id iff a full page was
                    // returned (more rows may follow); else null (the log is
                    // exhausted at this cursor). The engine cursor is exclusive,
                    // so resuming with `--after-id <next_after_id>` never overlaps.
                    let next_after_id =
                        if rows.len() == limit { rows.last().map(|r| r.id) } else { None };
                    let body = json!({
                        "verb": "dump-mutations",
                        "collection": args.collection,
                        "after_id": args.after_id,
                        "limit": limit,
                        "count": row_values.len(),
                        "rows": row_values,
                        "next_after_id": next_after_id,
                    });
                    (body, CliOutcome::Clean)
                })
            })
        }
    }
}
