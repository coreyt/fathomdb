use std::path::Path;

use fathomdb::{
    migrate_37_to_38, migrate_38_to_39, MigrateError, MigrateErrorCode, MigrateReport, Section,
};
use serde_json::{json, Value};

use super::args::MigrateArgs;
use super::output::{finding_json, section_json};
use crate::{exit_code, outcome_to_exit_code, CliOutcome};

pub(crate) fn migrate_error_to_outcome(err: &MigrateError) -> CliOutcome {
    match err.code {
        MigrateErrorCode::LockHeld => CliOutcome::LockHeld,
        MigrateErrorCode::AlreadyCurrent
        | MigrateErrorCode::UnsupportedVersion
        | MigrateErrorCode::PendingErasure
        | MigrateErrorCode::DanglingEdges
        | MigrateErrorCode::BackupDirInvalid
        | MigrateErrorCode::DatabaseInvalid
        | MigrateErrorCode::RollbackFailedOrDdlAborted => CliOutcome::Unrecoverable,
    }
}

pub(crate) fn collect_migrate_findings(report: &MigrateReport) -> Vec<Value> {
    let mut findings = Vec::new();
    for section in
        [&report.integrity.physical, &report.integrity.logical, &report.integrity.semantic]
    {
        if let Section::Findings(items) = section {
            findings.extend(items.iter().map(finding_json));
        }
    }
    for pending in &report.pending_erasures {
        findings.push(json!({
            "code": "E_ERASURE_INCOMPLETE",
            "stage": "PhysicalErasure",
            "closure_id": pending.closure_id,
            "cause": pending.cause,
            "phase": pending.phase,
            "blocker": pending.blocker,
            "sequence": pending.sequence,
        }));
    }
    findings
}

pub(crate) fn migrate_report_json(report: &MigrateReport) -> Value {
    let clean = report.integrity_clean();
    let findings = collect_migrate_findings(report);
    json!({
        "verb": "migrate",
        "status": if clean { "ok" } else { "findings" },
        "from_version": report.from_version,
        "to_version": report.to_version,
        "db_path": report.db_path.to_string_lossy(),
        "backup_path": report.backup_path.to_string_lossy(),
        "backup_sha256_path": report.backup_sha256_path.to_string_lossy(),
        "backup_sha256": report.backup_sha256,
        "preflight": {
            "dangling_edge_endpoints": report.preflight.dangling_edge_endpoints,
            "superseded_edge_endpoints": report.preflight.superseded_edge_endpoints,
        },
        "integrity": {
            "status": if clean { "clean" } else { "findings" },
            "full": true,
            "physical": section_json(&report.integrity.physical),
            "logical": section_json(&report.integrity.logical),
            "semantic": section_json(&report.integrity.semantic),
        },
        "findings": findings,
    })
}

pub(crate) fn migrate_error_json(db_path: &Path, err: &MigrateError) -> Value {
    json!({
        "verb": "migrate",
        "status": "error",
        "code": err.code.as_str(),
        "message": err.message,
        "db_path": db_path.to_string_lossy(),
        "seen_version": err.seen_version,
        "preflight": err.preflight.map(|p| json!({
            "dangling_edge_endpoints": p.dangling_edge_endpoints,
            "superseded_edge_endpoints": p.superseded_edge_endpoints,
        })),
        "backup_path": err.backup_path.as_ref().map(|p| p.to_string_lossy().into_owned()),
        "backup_sha256": err.backup_sha256,
    })
}

pub(crate) fn run_migrate(args: MigrateArgs) -> i32 {
    let outcome_result = match migrate_38_to_39(&args.db_path, &args.backup_dir) {
        Err(err)
            if err.code == MigrateErrorCode::UnsupportedVersion && err.seen_version == Some(37) =>
        {
            migrate_37_to_38(&args.db_path, &args.backup_dir).and_then(|r37| {
                let mut r39 = migrate_38_to_39(&args.db_path, &args.backup_dir)?;
                r39.from_version = r37.from_version;
                r39.backup_path = r37.backup_path;
                r39.backup_sha256_path = r37.backup_sha256_path;
                r39.backup_sha256 = r37.backup_sha256;
                r39.preflight = r37.preflight;
                Ok(r39)
            })
        }
        other => other,
    };

    match outcome_result {
        Ok(report) => {
            let clean = report.integrity_clean();
            if args.json {
                println!("{}", migrate_report_json(&report));
            } else {
                println!(
                    "migrate: upgraded {} (Schema {} -> {})",
                    report.db_path.display(),
                    report.from_version,
                    report.to_version
                );
                println!("  backup: {}", report.backup_path.display());
                println!("  backup_sha256: {}", report.backup_sha256);
                println!(
                    "  preflight: dangling_edge_endpoints={} superseded_edge_endpoints={}",
                    report.preflight.dangling_edge_endpoints,
                    report.preflight.superseded_edge_endpoints
                );
                println!("  integrity (full): {}", if clean { "clean" } else { "findings" });
            }
            if clean {
                exit_code::OK
            } else {
                exit_code::DOCTOR_FOUND_ISSUES
            }
        }
        Err(err) => {
            let outcome = migrate_error_to_outcome(&err);
            if args.json {
                println!("{}", migrate_error_json(&args.db_path, &err));
            } else {
                eprintln!("migrate failed [{}]: {}", err.code.as_str(), err.message);
                if let Some(backup_path) = &err.backup_path {
                    eprintln!("  backup preserved at: {}", backup_path.display());
                }
            }
            outcome_to_exit_code(outcome)
        }
    }
}
