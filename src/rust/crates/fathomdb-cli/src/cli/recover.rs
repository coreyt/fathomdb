use fathomdb::{recover_complete_erasures, recover_truncate_wal, TruncateWalStatus};

use super::args::RecoverArgs;
use super::output::{
    complete_erasures_report_json, emit_engine_open_error, excise_record_report_json,
    excise_report_json, rebuild_report_json, truncate_wal_report_json, wire_recover,
};
use crate::exit_code;

pub(crate) fn run_recover(args: RecoverArgs) -> i32 {
    if !args.accept_data_loss {
        println!(
            r#"{{"status":"refused","verb":"recover","code":"E_RECOVER_REQUIRES_ACCEPT_DATA_LOSS"}}"#
        );
        return exit_code::UNRECOVERABLE;
    }

    if args.complete_erasures {
        return match recover_complete_erasures(&args.db_path) {
            Ok(report) => {
                println!("{}", complete_erasures_report_json(&report));
                if report.closure_ids.is_empty() {
                    return exit_code::OK;
                }
                match report.status {
                    TruncateWalStatus::Done => exit_code::RECOVERY_ACCEPTED_LOSS,
                    TruncateWalStatus::Busy => exit_code::LOCK_HELD,
                }
            }
            Err(error) => emit_engine_open_error("complete-erasures", &error),
        };
    }

    if args.rebuild_projections {
        return wire_recover(&args.db_path, "rebuild-projections", |e| {
            e.rebuild_projections().map(|r| rebuild_report_json("rebuild-projections", &r))
        });
    }
    if args.rebuild_vec0 {
        return wire_recover(&args.db_path, "rebuild-vec0", |e| {
            e.rebuild_vec0().map(|r| rebuild_report_json("rebuild-vec0", &r))
        });
    }
    if let Some(source_id) = args.excise_source.as_deref() {
        return wire_recover(&args.db_path, "excise-source", |e| {
            e.excise_source(source_id).map(|r| excise_report_json(&r))
        });
    }
    // 0.8.20 Slice 5b (R-20-E7) — op-store record erasure. Clap's `requires`
    // pairing guarantees both flags arrive together.
    if let (Some(collection), Some(record_key)) =
        (args.excise_collection.as_deref(), args.excise_record_key.as_deref())
    {
        return wire_recover(&args.db_path, "excise-record", |e| {
            e.excise_collection_record(collection, record_key)
                .map(|r| excise_record_report_json(&r))
        });
    }
    if args.truncate_wal {
        return match recover_truncate_wal(&args.db_path) {
            Ok(report) => {
                println!("{}", truncate_wal_report_json(&report));
                match report.status {
                    TruncateWalStatus::Done => exit_code::RECOVERY_ACCEPTED_LOSS,
                    TruncateWalStatus::Busy => exit_code::LOCK_HELD,
                }
            }
            Err(error) => emit_engine_open_error("truncate-wal", &error),
        };
    }

    // No bound sub-action selected → stub.
    println!(r#"{{"status":"not_implemented","verb":"recover"}}"#);
    exit_code::UNRECOVERABLE
}
