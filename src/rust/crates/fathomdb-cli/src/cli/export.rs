use fathomdb::{
    export_logical_archive_v2, import_logical_archive_v2, ImportAutoVacuum, LogicalExportV2Error,
    LogicalExportV2ErrorCode, LogicalExportV2Options, LogicalExportV2Report,
    LogicalImportV2Options, LogicalImportV2Report,
};
use serde_json::{json, Value};

use super::args::{AutoVacuumArg, ExportArgs, ImportArgs};
use crate::{outcome_to_exit_code, CliOutcome};

pub(crate) fn export_v2_error_to_outcome(err: &LogicalExportV2Error) -> CliOutcome {
    match err.code {
        LogicalExportV2ErrorCode::LockHeld => CliOutcome::LockHeld,
        LogicalExportV2ErrorCode::PendingErasure
        | LogicalExportV2ErrorCode::UnsupportedSchemaVersion
        | LogicalExportV2ErrorCode::DatabaseInvalid
        | LogicalExportV2ErrorCode::Storage => CliOutcome::Unrecoverable,
        LogicalExportV2ErrorCode::TargetExists
        | LogicalExportV2ErrorCode::PathCollision
        | LogicalExportV2ErrorCode::MalformedArchive
        | LogicalExportV2ErrorCode::ChecksumMismatch
        | LogicalExportV2ErrorCode::EmbedderMismatch
        | LogicalExportV2ErrorCode::Io => CliOutcome::ExportFailure,
    }
}

fn export_report_json(report: &LogicalExportV2Report) -> Value {
    json!({
        "verb": "export",
        "status": "ok",
        "db_path": report.db_path.to_string_lossy(),
        "out_path": report.out_path.to_string_lossy(),
        "container_kind": report.container_kind.as_str(),
        "format": report.format,
        "source_schema_version": report.source_schema_version,
        "include_vectors": report.include_vectors,
        "include_audit": report.include_audit,
        "file_count": report.file_count,
        "total_bytes": report.total_bytes,
        "manifest_sha256": report.manifest_sha256,
    })
}

fn import_report_json(report: &LogicalImportV2Report) -> Value {
    json!({
        "verb": "import",
        "status": "ok",
        "in_path": report.in_path.to_string_lossy(),
        "db_path": report.db_path.to_string_lossy(),
        "container_kind": report.container_kind.as_str(),
        "format": report.format,
        "target_schema_version": report.target_schema_version,
        "auto_vacuum": report.auto_vacuum.as_str(),
        "reused_vectors": report.reused_vectors,
        "vector_count": report.vector_count,
        "mean_vec_pinned": report.mean_vec_pinned,
        "projections_pending": report.projections_pending,
        "manifest_sha256": report.manifest_sha256,
    })
}

fn error_json(verb: &str, err: &LogicalExportV2Error) -> Value {
    json!({
        "verb": verb,
        "status": "error",
        "code": err.code.as_str(),
        "message": err.message,
    })
}

pub(crate) fn run_export(args: ExportArgs) -> i32 {
    let opts = LogicalExportV2Options {
        include_vectors: args.include_vectors,
        include_audit: args.include_audit,
    };
    match export_logical_archive_v2(&args.db_path, &args.out, opts) {
        Ok(report) => {
            if args.json {
                println!("{}", export_report_json(&report));
            } else {
                println!(
                    "export ok: {} -> {} ({}, {} files, {} bytes, manifest_sha256={})",
                    report.db_path.display(),
                    report.out_path.display(),
                    report.container_kind.as_str(),
                    report.file_count,
                    report.total_bytes,
                    report.manifest_sha256,
                );
            }
            outcome_to_exit_code(CliOutcome::Clean)
        }
        Err(err) => {
            if args.json {
                println!("{}", error_json("export", &err));
            } else {
                eprintln!("export error ({}): {}", err.code.as_str(), err.message);
            }
            outcome_to_exit_code(export_v2_error_to_outcome(&err))
        }
    }
}

pub(crate) fn run_import(args: ImportArgs) -> i32 {
    let auto_vacuum = match args.auto_vacuum {
        AutoVacuumArg::Incremental => ImportAutoVacuum::Incremental,
        AutoVacuumArg::None => ImportAutoVacuum::None,
    };
    let opts = LogicalImportV2Options {
        reuse_vectors: args.reuse_vectors,
        auto_vacuum,
        expected_embedder: None,
    };
    match import_logical_archive_v2(&args.input, &args.new_db_path, opts) {
        Ok(report) => {
            if args.json {
                println!("{}", import_report_json(&report));
            } else {
                println!(
                    "import ok: {} -> {} ({}, auto_vacuum={}, reused_vectors={}, vectors={}, projections_pending={})",
                    report.in_path.display(),
                    report.db_path.display(),
                    report.container_kind.as_str(),
                    report.auto_vacuum.as_str(),
                    report.reused_vectors,
                    report.vector_count,
                    report.projections_pending,
                );
            }
            outcome_to_exit_code(CliOutcome::Clean)
        }
        Err(err) => {
            if args.json {
                println!("{}", error_json("import", &err));
            } else {
                eprintln!("import error ({}): {}", err.code.as_str(), err.message);
            }
            outcome_to_exit_code(export_v2_error_to_outcome(&err))
        }
    }
}
