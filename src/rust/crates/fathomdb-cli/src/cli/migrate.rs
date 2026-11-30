use std::path::Path;

use fathomdb::{
    migrate_to_current, plan_migration_chain, restore_migration_backup, MigrateError,
    MigrateErrorCode, MigratePlanReport, MigrateReport, RestoreBackupReport, Section,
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
    if report.already_current {
        return json!({
            "verb": "migrate",
            "status": "already_current",
            "from_version": report.from_version,
            "to_version": report.to_version,
            "db_path": report.db_path.to_string_lossy(),
            "completed_steps": [],
            "projections_pending": false,
            "queued_erasure_requests": report.queued_erasure_requests,
            "findings": [],
        });
    }
    let clean = report.integrity_clean();
    let findings = collect_migrate_findings(report);
    let steps: Vec<Value> = report
        .completed_steps
        .iter()
        .map(|s| {
            json!({
                "from_version": s.from_version,
                "to_version": s.to_version,
                "step_id": s.step_id,
                "step_checksum_sha256": s.step_checksum_sha256,
                "duration_ms": s.duration_ms,
                "applied_at_ms": s.applied_at_ms,
            })
        })
        .collect();
    json!({
        "verb": "migrate",
        "status": if clean { "ok" } else { "findings" },
        "from_version": report.from_version,
        "to_version": report.to_version,
        "db_path": report.db_path.to_string_lossy(),
        "backup_path": report.backup_path.to_string_lossy(),
        "backup_sha256_path": report.backup_sha256_path.to_string_lossy(),
        "backup_sha256": report.backup_sha256,
        "completed_steps": steps,
        "projections_pending": report.projections_pending,
        "queued_erasure_requests": report.queued_erasure_requests,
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

fn migrate_plan_json(plan: &MigratePlanReport) -> Value {
    let steps: Vec<Value> = plan
        .steps
        .iter()
        .map(|s| {
            json!({
                "from_version": s.from_version,
                "to_version": s.to_version,
                "step_id": s.step_id,
                "tier": s.tier,
                "step_checksum_sha256": s.step_checksum_sha256,
                "needs_projection_rebuild": s.needs_projection_rebuild,
            })
        })
        .collect();
    json!({
        "verb": "migrate",
        "mode": "plan",
        "status": if plan.already_current { "already_current" } else { "plan" },
        "db_path": plan.db_path.to_string_lossy(),
        "from_version": plan.from_version,
        "to_version": plan.to_version,
        "steps": steps,
        "projections_pending": plan.projections_pending,
        "estimated_backup_bytes": plan.estimated_backup_bytes,
        "queued_erasure_requests": plan.queued_erasure_requests,
        "preflight": {
            "dangling_edge_endpoints": plan.preflight.dangling_edge_endpoints,
            "superseded_edge_endpoints": plan.preflight.superseded_edge_endpoints,
        },
    })
}

fn restore_report_json(report: &RestoreBackupReport) -> Value {
    json!({
        "verb": "migrate",
        "mode": "restore",
        "status": "ok",
        "db_path": report.db_path.to_string_lossy(),
        "backup_path": report.backup_path.to_string_lossy(),
        "backup_sha256": report.backup_sha256,
        "restored_schema_version": report.restored_schema_version,
        "removed_sidecars": report.removed_sidecars,
    })
}

pub(crate) fn migrate_error_json(db_path: &Path, err: &MigrateError) -> Value {
    let completed: Vec<Value> = err
        .completed_steps
        .iter()
        .map(|s| {
            json!({
                "from_version": s.from_version,
                "to_version": s.to_version,
                "step_id": s.step_id,
                "step_checksum_sha256": s.step_checksum_sha256,
                "duration_ms": s.duration_ms,
                "applied_at_ms": s.applied_at_ms,
            })
        })
        .collect();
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
        "completed_steps": completed,
        "failed_step": err.failed_step,
    })
}

pub(crate) fn run_migrate(args: MigrateArgs) -> i32 {
    if args.plan {
        return match plan_migration_chain(&args.db_path) {
            Ok(plan) => {
                if args.json {
                    println!("{}", migrate_plan_json(&plan));
                } else if plan.already_current {
                    println!(
                        "migrate --plan: {} is already at Schema {}",
                        plan.db_path.display(),
                        plan.to_version
                    );
                } else {
                    println!(
                        "migrate --plan: {} (Schema {} -> {}, {} step(s))",
                        plan.db_path.display(),
                        plan.from_version,
                        plan.to_version,
                        plan.steps.len()
                    );
                    for s in &plan.steps {
                        println!(
                            "  {} ({} -> {}, tier={}, rebuild={})",
                            s.step_id,
                            s.from_version,
                            s.to_version,
                            s.tier,
                            s.needs_projection_rebuild
                        );
                    }
                    println!("  estimated_backup_bytes: {}", plan.estimated_backup_bytes);
                }
                exit_code::OK
            }
            Err(err) => {
                let outcome = migrate_error_to_outcome(&err);
                if args.json {
                    println!("{}", migrate_error_json(&args.db_path, &err));
                } else {
                    eprintln!("migrate --plan failed [{}]: {}", err.code.as_str(), err.message);
                }
                outcome_to_exit_code(outcome)
            }
        };
    }

    if let Some(backup_sqlite) = args.restore {
        return match restore_migration_backup(&args.db_path, &backup_sqlite) {
            Ok(report) => {
                if args.json {
                    println!("{}", restore_report_json(&report));
                } else {
                    println!(
                        "migrate --restore: restored {} from {} (Schema {})",
                        report.db_path.display(),
                        report.backup_path.display(),
                        report.restored_schema_version
                    );
                    println!("  backup_sha256: {}", report.backup_sha256);
                }
                exit_code::OK
            }
            Err(err) => {
                let outcome = migrate_error_to_outcome(&err);
                if args.json {
                    println!("{}", migrate_error_json(&args.db_path, &err));
                } else {
                    eprintln!("migrate --restore failed [{}]: {}", err.code.as_str(), err.message);
                }
                outcome_to_exit_code(outcome)
            }
        };
    }

    let backup_dir = match args.backup_dir {
        Some(dir) => dir,
        None => {
            let err = MigrateError {
                code: MigrateErrorCode::BackupDirInvalid,
                message: "--backup-dir is required unless --plan or --restore is given".to_string(),
                seen_version: None,
                preflight: None,
                backup_path: None,
                backup_sha256: None,
                completed_steps: Vec::new(),
                failed_step: None,
            };
            if args.json {
                println!("{}", migrate_error_json(&args.db_path, &err));
            } else {
                eprintln!("migrate failed [{}]: {}", err.code.as_str(), err.message);
            }
            return exit_code::UNRECOVERABLE;
        }
    };

    match migrate_to_current(&args.db_path, &backup_dir, args.allow_current) {
        Ok(report) => {
            if report.already_current {
                if args.json {
                    println!("{}", migrate_report_json(&report));
                } else {
                    println!(
                        "migrate: {} is already at Schema {} (--allow-current)",
                        report.db_path.display(),
                        report.to_version
                    );
                }
                return exit_code::OK;
            }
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
