//! **FathomDB operator CLI** — the `fathomdb` binary: parser plus verb runtime.
//!
//! Installing this crate gives you the `fathomdb` command. It is
//! **operator-only** and deliberately ships no application query surface: there
//! is no `fathomdb search` / `get` / `list`. Use one of the SDKs
//! (the `fathomdb` facade crate for Rust, or the Python / TypeScript packages)
//! to read and write data.
//!
//! Three roots:
//!
//! - `fathomdb doctor <verb>` — 20 diagnostic, verification, or non-lossy
//!   maintenance subcommands: `check-integrity`, `compact`, `cuda-allocator`,
//!   `cuda-libraries`, `data-plane-integrity`, `dump-mutations`,
//!   `dump-profile`, `dump-row-counts`, `dump-schema`, `gpu`,
//!   `migration-history`, `orphan-provenance`, `platform`, `recompute-mean`,
//!   `reranker-gpu`, `safe-export`, `trace`, `verify-embedder`,
//!   `verify-export`, `warm-cache`.
//! - `fathomdb recover --accept-data-loss <flag>` — the only lossy,
//!   non-bit-preserving root: `--truncate-wal`, `--rebuild-vec0`,
//!   `--rebuild-projections`, `--excise-source`, and the
//!   `--excise-collection` / `--excise-record-key` pair.
//! - `fathomdb migrate --backup-dir <dir> [--json] <db_path>` — explicit
//!   offline Schema 37..=39 -> 40 database upgrade (plus `--plan` / `--dry-run`,
//!   `--allow-current`, and `--restore`) with SHA-256-verified backup and
//!   post-upgrade full integrity verification.
//!
//! `--json` is the normative machine-readable contract on every verb; exit
//! codes are a stable class set (`0` clean, `64` data-loss acknowledged, `65`
//! findings, `66` artifact failure, `70` unrecoverable, `71` lock-held).
//!
//! **The CLI is not required for deletion on request.** Since 0.8.20 the SDKs
//! ship `purge` and `erase_source` themselves. `recover --excise-source`
//! remains the only route into the engine's reserved `_`-prefixed provenance
//! namespace, and `--excise-collection` / `--excise-record-key` has no SDK
//! peer.
//!
//! This crate enables the `operator` cargo feature on the `fathomdb` facade,
//! which is what un-gates the recovery seam it drives.
//!
//! Surface owned by `dev/interfaces/cli.md`; verb semantics by
//! `dev/design/recovery.md`. Each verb invokes its governed facade seam and
//! serializes the typed report under a per-verb JSON discriminator. The
//! immutable data-plane inspection seam is a free function rather than an
//! [`fathomdb::Engine`] method.

mod cli;
pub use cli::*;

use fathomdb::{EngineError, EngineOpenError};

use crate::cli::{
    doctor::run_doctor,
    export::{run_export, run_import},
    migrate::run_migrate,
    recover::run_recover,
};

/// Stable exit-code classes for the operator CLI.
///
/// Sourced from `dev/interfaces/cli.md` § Exit-code classes; meanings remain
/// load-bearing across `recover` + `doctor` outcomes.
pub mod exit_code {
    /// Successful completion with no findings that require a non-zero exit.
    pub const OK: i32 = 0;

    /// `recover` completed only because lossy action was explicitly accepted.
    pub const RECOVERY_ACCEPTED_LOSS: i32 = 64;

    /// Doctor / verification surface found actionable non-clean state.
    pub const DOCTOR_FOUND_ISSUES: i32 = 65;

    /// Export / materialization failure on an artifact-producing doctor verb.
    pub const EXPORT_FAILURE: i32 = 66;

    /// Unrecoverable command failure.
    pub const UNRECOVERABLE: i32 = 70;

    /// Lock-held or equivalent precondition-blocked outcome.
    pub const LOCK_HELD: i32 = 71;
}

/// `dev/interfaces/cli.md` § Exit-code classes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CliOutcome {
    /// Verb completed successfully with no findings.
    Clean,
    /// Doctor / verification surface found actionable non-clean state.
    Findings,
    /// Export / materialization failure on an artifact-producing doctor verb.
    ExportFailure,
    /// `recover` completed only because lossy action was explicitly accepted.
    RecoveryAcceptedLoss,
    /// Lock-held or equivalent precondition-blocked outcome.
    LockHeld,
    /// Unrecoverable command failure.
    Unrecoverable,
}

/// Map an outcome to the stable exit code defined in `cli.md`.
#[must_use]
pub fn outcome_to_exit_code(outcome: CliOutcome) -> i32 {
    match outcome {
        CliOutcome::Clean => exit_code::OK,
        CliOutcome::Findings => exit_code::DOCTOR_FOUND_ISSUES,
        CliOutcome::ExportFailure => exit_code::EXPORT_FAILURE,
        CliOutcome::RecoveryAcceptedLoss => exit_code::RECOVERY_ACCEPTED_LOSS,
        CliOutcome::LockHeld => exit_code::LOCK_HELD,
        CliOutcome::Unrecoverable => exit_code::UNRECOVERABLE,
    }
}

/// Map an [`EngineError`] to the [`CliOutcome`] class per
/// `dev/interfaces/cli.md` § Error to exit-code mapping.
#[must_use]
pub fn engine_error_to_outcome(err: &EngineError) -> CliOutcome {
    match err {
        EngineError::Closing => CliOutcome::LockHeld,
        // 0.8.20 Slice 5b (R-20-E5) — `LOCK_HELD` (71), NOT `UNRECOVERABLE` (70).
        //
        // `LOCK_HELD` is documented as "lock-held or equivalent
        // precondition-blocked outcome", and that is exactly this case: the
        // erasure verb's row deletions committed, and the only step that failed
        // — `wal_checkpoint(TRUNCATE)` — failed because a CONCURRENT READER is
        // pinning a WAL snapshot. It is precondition-blocked and retryable, so
        // `UNRECOVERABLE` would tell an operator's script the opposite of the
        // truth and invite a destructive escalation instead of a retry.
        //
        // Non-zero either way, so the "an erasure verb must never report success
        // on an incomplete erasure" contract holds under both mappings; 71 is
        // chosen for the ACTIONABILITY of the signal. Caveat (accepted): the
        // rarer `stage = "telemetry_redaction"` failure is a sink I/O error
        // rather than a lock, and it also lands on 71; the JSON envelope carries
        // `code` + `detail` naming the real stage, so the precise cause is not
        // lost.
        EngineError::ErasureIncomplete { .. } => CliOutcome::LockHeld,
        EngineError::ScopeViolation { .. } => CliOutcome::Unrecoverable,
        EngineError::CudaPoolExhausted { .. }
        | EngineError::CudaContextLost { .. }
        | EngineError::CudaPrivateBuildRefused { .. } => CliOutcome::Unrecoverable,
        _ => CliOutcome::Unrecoverable,
    }
}

/// Map an [`EngineOpenError`] to the [`CliOutcome`] class per
/// `dev/interfaces/cli.md` § Error to exit-code mapping.
#[must_use]
pub fn engine_open_error_to_outcome(err: &EngineOpenError) -> CliOutcome {
    match err {
        EngineOpenError::DatabaseLocked { .. } => CliOutcome::LockHeld,
        EngineOpenError::CudaPoolExhausted { .. }
        | EngineOpenError::CudaContextLost { .. }
        | EngineOpenError::CudaPrivateBuildRefused { .. } => CliOutcome::Unrecoverable,
        _ => CliOutcome::Unrecoverable,
    }
}

/// Run a parsed CLI command.
///
/// Phase 10a wires the six landed engine seams. The CLI opens the engine
/// at the verb's `<db_path>`, calls the seam, serializes the typed report
/// under a `verb`-discriminated JSON envelope, and maps `EngineError` to
/// the stable exit-code matrix.
///
/// `recover` invoked without `--accept-data-loss` is refused at the CLI
/// layer (no engine call) per `dev/design/recovery.md`: recovery is the
/// only lossy root and must not proceed without explicit acknowledgement.
#[must_use]
pub fn run(cli: Cli) -> i32 {
    match cli.command {
        Command::Recover(args) => run_recover(args),
        Command::Doctor(d) => run_doctor(d.command),
        Command::Migrate(args) => run_migrate(args),
        Command::Export(args) => run_export(args),
        Command::Import(args) => run_import(args),
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use clap::Parser;
    use serde_json::json;

    use super::*;
    use crate::cli::doctor_gpu::*;
    use crate::cli::output::*;

    #[derive(Clone)]
    struct PlatformFixture {
        aarch64: bool,
        compatible: Option<String>,
        l4t: Option<String>,
        acpi: bool,
        smi: NvidiaSmiProbe,
        stdout: Option<String>,
    }

    impl PlatformFixture {
        fn non_aarch64() -> Self {
            Self {
                aarch64: false,
                compatible: None,
                l4t: None,
                acpi: false,
                smi: NvidiaSmiProbe::Missing,
                stdout: None,
            }
        }

        fn arm64_sbsa() -> Self {
            Self {
                aarch64: true,
                compatible: None,
                l4t: None,
                acpi: true,
                smi: NvidiaSmiProbe::Missing,
                stdout: None,
            }
        }

        fn generic_aarch64() -> Self {
            Self {
                aarch64: true,
                compatible: None,
                l4t: None,
                acpi: false,
                smi: NvidiaSmiProbe::Missing,
                stdout: None,
            }
        }

        fn classic_tegra() -> Self {
            Self {
                aarch64: true,
                compatible: Some("nvidia,tegra234\0".to_owned()),
                l4t: Some("# R36 (release), REVISION: 5.2, GCID: test".to_owned()),
                acpi: false,
                smi: NvidiaSmiProbe::Output,
                stdout: Some("Orin (nvgpu)\n".to_owned()),
            }
        }

        fn thor() -> Self {
            Self { stdout: Some("NVIDIA Thor\n".to_owned()), ..Self::classic_tegra() }
        }

        fn missing_smi() -> Self {
            Self { smi: NvidiaSmiProbe::Missing, stdout: None, ..Self::classic_tegra() }
        }

        fn timeout_smi() -> Self {
            Self { smi: NvidiaSmiProbe::Timeout, stdout: None, ..Self::classic_tegra() }
        }

        fn nonzero_smi() -> Self {
            Self { smi: NvidiaSmiProbe::Nonzero, stdout: None, ..Self::classic_tegra() }
        }
    }

    impl PlatformProbe for PlatformFixture {
        fn is_aarch64(&self) -> bool {
            self.aarch64
        }

        fn read_file(&self, path: &Path) -> Option<String> {
            match path.to_str() {
                Some("/proc/device-tree/compatible") => self.compatible.clone(),
                Some("/etc/nv_tegra_release") => self.l4t.clone(),
                _ => None,
            }
        }

        fn acpi_tables_present(&self) -> bool {
            self.acpi
        }

        fn nvidia_smi(&self) -> (NvidiaSmiProbe, Option<String>) {
            (self.smi, self.stdout.clone())
        }
    }

    struct PlatformGpuFixtureOutcome {
        status: fathomdb_embedder::DoctorGpuStatus,
        reason: Option<&'static str>,
        effective_device: Option<String>,
        exit_code: i32,
        provider_marker: String,
    }

    fn doctor_gpu_for_platform(
        raw_policy: &str,
        cuda_compiled: bool,
        platform: &PlatformReport,
        provider: impl FnOnce() -> &'static str,
    ) -> PlatformGpuFixtureOutcome {
        if raw_policy == "cpu" {
            return PlatformGpuFixtureOutcome {
                status: fathomdb_embedder::DoctorGpuStatus::SelectedCpuNoCuda,
                reason: None,
                effective_device: Some("cpu".to_owned()),
                exit_code: 0,
                provider_marker: "provider-not-called".to_owned(),
            };
        }
        match platform_gpu_override(raw_policy, cuda_compiled, platform) {
            Some(report) => PlatformGpuFixtureOutcome {
                status: report.status,
                reason: report.reason.map(fathomdb_embedder::DeviceResolutionReason::as_str),
                effective_device: report.effective_device(),
                exit_code: report.exit_code(),
                provider_marker: "provider-not-called".to_owned(),
            },
            None => PlatformGpuFixtureOutcome {
                status: fathomdb_embedder::DoctorGpuStatus::SelectedCpuNoCuda,
                reason: None,
                effective_device: Some("cpu".to_owned()),
                exit_code: 0,
                provider_marker: provider().to_owned(),
            },
        }
    }

    #[test]
    fn cli_verification_provider_payload_retains_original_cuda_details() {
        use fathomdb::VectorVerificationFailure;
        let error = EngineOpenError::VectorVerification {
            probe_ordinal: 7,
            cause: VectorVerificationFailure::Provider(
                fathomdb_embedder_api::EmbedderError::CudaPoolExhausted {
                    ordinal: 2,
                    max_size_bytes: 12345,
                    message: "original allocator detail".into(),
                },
            ),
        };
        let payload = engine_open_error_json("inspect", &error);
        assert_eq!(payload["providerKind"], "cuda_pool_exhausted");
        assert_eq!(payload["providerError"]["code"], "CudaPoolExhaustedError");
        assert_eq!(payload["providerError"]["payload"]["ordinal"], 2);
        assert_eq!(payload["providerError"]["payload"]["maxSizeBytes"], 12345);
        assert_eq!(payload["providerError"]["payload"]["message"], "original allocator detail");
    }

    #[test]
    fn vector_open_refusals_have_stable_class_payload_and_exit_code() {
        use fathomdb::VectorVerificationFailure;
        let numeric = EngineOpenError::VectorEquivalenceMismatch { reason: "P1 flips=3".into() };
        assert_eq!(engine_open_error_code(&numeric), "VectorEquivalenceMismatchError");
        assert_eq!(engine_open_error_json("inspect", &numeric)["reason"], "P1 flips=3");
        let error = EngineOpenError::VectorVerification {
            probe_ordinal: 7,
            cause: VectorVerificationFailure::StartedTimeout,
        };
        assert_eq!(engine_open_error_code(&error), "VectorVerificationError");
        assert_eq!(outcome_to_exit_code(engine_open_error_to_outcome(&error)), 70);
        let payload = engine_open_error_json("inspect", &error);
        assert_eq!(payload["probeOrdinal"], 7);
        assert_eq!(payload["causeCode"], "started_timeout");
        assert!(payload["providerError"].is_null());
        let state = EngineOpenError::VectorVerification {
            probe_ordinal: 0,
            cause: VectorVerificationFailure::InvalidState {
                message: "stored reference detail".into(),
            },
        };
        let payload = engine_open_error_json("inspect", &state);
        assert_eq!(payload["causeCode"], "invalid_state");
        assert_eq!(payload["causeMessage"], "stored reference detail");
        assert!(payload["providerError"].is_null());
    }

    #[test]
    fn outcome_mapping_covers_cli_md_exit_classes() {
        assert_eq!(outcome_to_exit_code(CliOutcome::Clean), 0);
        assert_eq!(outcome_to_exit_code(CliOutcome::RecoveryAcceptedLoss), 64);
        assert_eq!(outcome_to_exit_code(CliOutcome::Findings), 65);
        assert_eq!(outcome_to_exit_code(CliOutcome::ExportFailure), 66);
        assert_eq!(outcome_to_exit_code(CliOutcome::Unrecoverable), 70);
        assert_eq!(outcome_to_exit_code(CliOutcome::LockHeld), 71);
    }

    #[test]
    fn engine_error_storage_maps_to_unrecoverable() {
        assert_eq!(engine_error_to_outcome(&EngineError::Storage), CliOutcome::Unrecoverable);
        assert_eq!(engine_error_to_outcome(&EngineError::Closing), CliOutcome::LockHeld);
    }

    #[test]
    fn embedder_required_uses_the_stable_cli_error_code() {
        let error = EngineError::EmbedderRequired(fathomdb::EmbedderRequired {
            code: "FDB_EMBEDDER_REQUIRED",
            operation: fathomdb::EmbeddingOperation::GraphEdgeBodyProjection,
            state: fathomdb::EmbeddingReadinessState::Blocked,
            remediations: vec!["configure_default_embedder"],
            documentation_url: "https://fathomdb.dev/errors/FDB_EMBEDDER_REQUIRED",
        });
        assert_eq!(engine_error_code(&error), "EmbedderRequiredError");
    }

    #[test]
    fn evidence_refusal_uses_the_stable_cli_error_code() {
        let error = EngineError::Evidence(fathomdb::EvidenceErrorV1 {
            reason: fathomdb::EvidenceErrorReasonV1::EvidenceUnavailable,
            field_path: "/evidenceRef".to_owned(),
        });
        assert_eq!(engine_error_code(&error), "EvidenceError");
    }

    #[test]
    fn maintenance_refusal_uses_the_stable_cli_error_code() {
        let error = EngineError::Maintenance(fathomdb::MaintenanceError::MaintenanceRequired);
        assert_eq!(engine_error_code(&error), "MaintenanceError");
        assert_eq!(engine_error_to_outcome(&error), CliOutcome::Unrecoverable);
    }

    #[test]
    fn scope_violation_uses_the_stable_cli_error_code_and_exits_70() {
        let error = EngineError::ScopeViolation { detail: "write scope denied".to_owned() };
        assert_eq!(engine_error_code(&error), "ScopeViolationError");
        let outcome = engine_error_to_outcome(&error);
        assert_eq!(outcome, CliOutcome::Unrecoverable);
        assert_eq!(outcome_to_exit_code(outcome), 70);
    }

    /// 0.8.28 Slice 30 (R30-04) — each CUDA pool kind has its own stable code
    /// and exits 70 (`cli.md` § Error to exit-code mapping).
    #[test]
    fn cuda_pool_kinds_use_their_class_codes_and_exit_unrecoverable() {
        let engine_errors = [
            (
                EngineError::CudaPoolExhausted {
                    ordinal: 0,
                    max_size_bytes: 1,
                    message: "m".to_owned(),
                },
                "CudaPoolExhaustedError",
            ),
            (
                EngineError::CudaContextLost {
                    recorded_context_id: 1,
                    current_context_id: None,
                    driver_error: "d".to_owned(),
                    operation: "o".to_owned(),
                },
                "CudaContextLostError",
            ),
            (
                EngineError::CudaPrivateBuildRefused { ordinal: 0, message: "m".to_owned() },
                "CudaPrivateBuildRefusedError",
            ),
        ];
        for (error, code) in engine_errors {
            assert_eq!(engine_error_code(&error), code);
            assert_eq!(outcome_to_exit_code(engine_error_to_outcome(&error)), 70);
        }
        let open_errors = [
            (
                EngineOpenError::CudaPoolExhausted {
                    ordinal: 0,
                    max_size_bytes: 1,
                    message: "m".to_owned(),
                },
                "CudaPoolExhaustedError",
            ),
            (
                EngineOpenError::CudaContextLost {
                    recorded_context_id: 1,
                    current_context_id: None,
                    driver_error: "d".to_owned(),
                    operation: "o".to_owned(),
                },
                "CudaContextLostError",
            ),
            (
                EngineOpenError::CudaPrivateBuildRefused { ordinal: 0, message: "m".to_owned() },
                "CudaPrivateBuildRefusedError",
            ),
        ];
        for (error, code) in open_errors {
            assert_eq!(engine_open_error_code(&error), code);
            assert_eq!(outcome_to_exit_code(engine_open_error_to_outcome(&error)), 70);
        }
    }

    #[test]
    fn engine_open_database_locked_maps_to_lock_held() {
        let err = EngineOpenError::DatabaseLocked { holder_pid: Some(1234) };
        assert_eq!(engine_open_error_to_outcome(&err), CliOutcome::LockHeld);
    }

    #[test]
    fn runtime_configuration_open_error_has_a_stable_cli_code_and_failure_class() {
        let err =
            EngineOpenError::RuntimeConfiguration(fathomdb::RuntimeConfigurationError::TooLate);

        assert_eq!(engine_open_error_code(&err), "RuntimeConfigurationError");
        assert_eq!(engine_open_error_to_outcome(&err), CliOutcome::Unrecoverable);
    }

    #[test]
    fn embed_device_policy_open_error_has_a_stable_cli_code_and_failure_class() {
        let err = EngineOpenError::EmbedDevicePolicy(
            fathomdb_embedder::EmbedDevicePolicyError::Resolution(
                fathomdb_embedder::DeviceResolutionError::CudaNotCompiled { ordinal: 2 },
            ),
        );

        assert_eq!(engine_open_error_code(&err), "EmbedDevicePolicyError");
        assert_eq!(engine_open_error_to_outcome(&err), CliOutcome::Unrecoverable);
    }

    #[test]
    fn doctor_gpu_json_is_database_free_and_binds_selected_uuid_to_inventory() {
        let report = fathomdb_embedder::DoctorGpuDiagnosticResult {
            policy: "cuda:1".to_owned(),
            cuda_compiled: true,
            status: fathomdb_embedder::DoctorGpuStatus::SelectedCuda,
            effective_device: Some(fathomdb_embedder::EffectiveEmbedDevice::Cuda(
                fathomdb_embedder::CudaDeviceInfo::new(
                    1,
                    Some("GPU-second".to_owned()),
                    Some("RTX 3090".to_owned()),
                    None,
                    Some("8.6".to_owned()),
                    None,
                ),
            )),
            devices: vec![
                fathomdb_embedder::CudaVisibleDevice {
                    visible_ordinal: 0,
                    uuid: "GPU-first".to_owned(),
                    name: "RTX 3090".to_owned(),
                    compute_capability: Some("8.6".to_owned()),
                },
                fathomdb_embedder::CudaVisibleDevice {
                    visible_ordinal: 1,
                    uuid: "GPU-second".to_owned(),
                    name: "RTX 3090".to_owned(),
                    compute_capability: Some("8.6".to_owned()),
                },
            ],
            selected_uuid: Some("GPU-second".to_owned()),
            reason: None,
        };

        assert_eq!(
            doctor_gpu_diagnostic_json(&report),
            json!({
                "schema_version": "fathomdb.doctor.gpu.v1",
                "policy": "cuda:1",
                "cuda_compiled": true,
                "status": "selected_cuda",
                "effective_device": "cuda:1",
                "devices": [
                    {"visible_ordinal": 0, "uuid": "GPU-first", "name": "RTX 3090", "compute_capability": "8.6"},
                    {"visible_ordinal": 1, "uuid": "GPU-second", "name": "RTX 3090", "compute_capability": "8.6"},
                ],
                "reason": null,
                "selected_uuid": "GPU-second",
            })
        );
        let parsed = Cli::try_parse_from(["fathomdb", "doctor", "gpu", "--json"]);
        assert!(matches!(
            parsed,
            Ok(Cli { command: Command::Doctor(DoctorArgs { command: DoctorCommand::Gpu(_) }) })
        ));
        let parsed = Cli::try_parse_from(["fathomdb", "doctor", "reranker-gpu", "--json"]);
        assert!(matches!(
            parsed,
            Ok(Cli {
                command: Command::Doctor(DoctorArgs { command: DoctorCommand::RerankerGpu(_) })
            })
        ));
    }

    #[test]
    fn platform_classifier_covers_all_two_tier_outcomes_and_json_contract() {
        let cases = [
            (
                PlatformFixture::non_aarch64(),
                "{\"schema_version\":\"fathomdb.doctor.platform.v1\",\"platform_class\":\"non_aarch64\",\"tegra_family\":false,\"sbsa_capable\":false,\"l4t_release\":null,\"reason\":null}\n",
                0,
            ),
            (
                PlatformFixture::arm64_sbsa(),
                "{\"schema_version\":\"fathomdb.doctor.platform.v1\",\"platform_class\":\"arm64_sbsa\",\"tegra_family\":false,\"sbsa_capable\":true,\"l4t_release\":null,\"reason\":null}\n",
                0,
            ),
            (
                PlatformFixture::generic_aarch64(),
                "{\"schema_version\":\"fathomdb.doctor.platform.v1\",\"platform_class\":\"generic_aarch64\",\"tegra_family\":false,\"sbsa_capable\":false,\"l4t_release\":null,\"reason\":null}\n",
                0,
            ),
            (
                PlatformFixture::classic_tegra(),
                "{\"schema_version\":\"fathomdb.doctor.platform.v1\",\"platform_class\":\"tegra\",\"tegra_family\":true,\"sbsa_capable\":false,\"l4t_release\":\"R36.5.2\",\"reason\":null}\n",
                0,
            ),
            (
                PlatformFixture::thor(),
                "{\"schema_version\":\"fathomdb.doctor.platform.v1\",\"platform_class\":\"arm64_sbsa\",\"tegra_family\":true,\"sbsa_capable\":true,\"l4t_release\":\"R36.5.2\",\"reason\":null}\n",
                0,
            ),
            (
                PlatformFixture::missing_smi(),
                "{\"schema_version\":\"fathomdb.doctor.platform.v1\",\"platform_class\":\"unknown\",\"tegra_family\":true,\"sbsa_capable\":null,\"l4t_release\":\"R36.5.2\",\"reason\":\"nvidia_smi_missing\"}\n",
                exit_code::UNRECOVERABLE,
            ),
            (
                PlatformFixture::timeout_smi(),
                "{\"schema_version\":\"fathomdb.doctor.platform.v1\",\"platform_class\":\"unknown\",\"tegra_family\":true,\"sbsa_capable\":null,\"l4t_release\":\"R36.5.2\",\"reason\":\"nvidia_smi_timeout\"}\n",
                exit_code::UNRECOVERABLE,
            ),
            (
                PlatformFixture::nonzero_smi(),
                "{\"schema_version\":\"fathomdb.doctor.platform.v1\",\"platform_class\":\"unknown\",\"tegra_family\":true,\"sbsa_capable\":null,\"l4t_release\":\"R36.5.2\",\"reason\":\"nvidia_smi_nonzero\"}\n",
                exit_code::UNRECOVERABLE,
            ),
        ];
        for (fixture, expected_json, expected_exit) in cases {
            let report = classify_platform(&fixture);
            assert_eq!(platform_diagnostic_output(&report, true), expected_json);
            assert_eq!(report.exit_code(), expected_exit);
        }
    }

    #[test]
    fn platform_probe_uses_the_first_executable_absolute_candidate() {
        let candidates =
            ["/usr/bin/nvidia-smi", "/usr/sbin/nvidia-smi", "/usr/local/bin/nvidia-smi"];
        let selected = first_executable_candidate(&candidates, |path| {
            path == Path::new("/usr/sbin/nvidia-smi")
        });
        assert_eq!(selected, Some(Path::new("/usr/sbin/nvidia-smi")));
        assert_eq!(first_executable_candidate(&candidates, |_| false), None);
    }

    #[test]
    fn sbsa_platform_preempts_cuda_only_for_auto_and_forced_policies() {
        let platform = classify_platform(&PlatformFixture::arm64_sbsa());
        let auto = doctor_gpu_for_platform("auto", true, &platform, || panic!("provider called"));
        assert_eq!(auto.status.as_str(), "cuda_incompatible");
        assert_eq!(auto.reason, Some("arm64_sbsa_unsupported"));
        assert_eq!(auto.effective_device.as_deref(), Some("cpu"));
        assert_eq!(auto.exit_code, 0);

        let forced =
            doctor_gpu_for_platform("cuda:0", true, &platform, || panic!("provider called"));
        assert_eq!(forced.status.as_str(), "cuda_incompatible");
        assert_eq!(forced.reason, Some("arm64_sbsa_unsupported"));
        assert_eq!(forced.effective_device.as_deref(), None);
        assert_eq!(forced.exit_code, exit_code::DOCTOR_FOUND_ISSUES);

        let cpu = doctor_gpu_for_platform("cpu", true, &platform, || panic!("provider called"));
        assert_eq!(cpu.status.as_str(), "selected_cpu_no_cuda");
        assert_eq!(cpu.reason, None);
        assert_eq!(cpu.effective_device.as_deref(), Some("cpu"));
    }

    #[test]
    fn indeterminate_tier_two_never_refuses_doctor_gpu() {
        let platform = classify_platform(&PlatformFixture::missing_smi());
        let report = doctor_gpu_for_platform("auto", true, &platform, || "provider-ran");
        assert_eq!(report.provider_marker, "provider-ran");
        assert_ne!(report.reason, Some("arm64_sbsa_unsupported"));
    }

    #[derive(Clone, Copy)]
    struct DoctorProcessCase {
        name: &'static str,
        policy: &'static str,
        cuda_compiled: bool,
        status: fathomdb_embedder::DoctorGpuStatus,
        effective: Option<&'static str>,
        reason: Option<fathomdb_embedder::DeviceResolutionReason>,
        inventory: bool,
        selected: bool,
        exit: i32,
    }

    static DOCTOR_PROCESS_CASES: std::sync::LazyLock<Vec<DoctorProcessCase>> =
        std::sync::LazyLock::new(|| {
            vec![
                doctor_case(
                    "cpu",
                    "cpu",
                    false,
                    "selected_cpu_no_cuda",
                    Some("cpu"),
                    None,
                    false,
                    false,
                    0,
                ),
                doctor_case(
                    "auto-not-compiled",
                    "auto",
                    false,
                    "cuda_not_compiled",
                    Some("cpu"),
                    Some("cuda_not_compiled"),
                    false,
                    false,
                    0,
                ),
                doctor_case(
                    "auto-unavailable-pre",
                    "auto",
                    true,
                    "cuda_unavailable",
                    Some("cpu"),
                    Some("no_visible_cuda_device"),
                    false,
                    false,
                    0,
                ),
                doctor_case(
                    "auto-unavailable-post",
                    "auto",
                    true,
                    "cuda_unavailable",
                    Some("cpu"),
                    Some("no_visible_cuda_device"),
                    true,
                    false,
                    0,
                ),
                doctor_case(
                    "auto-incompatible-pre",
                    "auto",
                    true,
                    "cuda_incompatible",
                    Some("cpu"),
                    Some("cuda_incompatible"),
                    false,
                    false,
                    0,
                ),
                doctor_case(
                    "auto-incompatible-post",
                    "auto",
                    true,
                    "cuda_incompatible",
                    Some("cpu"),
                    Some("cuda_incompatible"),
                    true,
                    false,
                    0,
                ),
                doctor_case(
                    "auto-probe-failed-pre",
                    "auto",
                    true,
                    "probe_failed",
                    Some("cpu"),
                    Some("cuda_probe_failed"),
                    false,
                    false,
                    70,
                ),
                doctor_case(
                    "auto-probe-failed-post",
                    "auto",
                    true,
                    "probe_failed",
                    Some("cpu"),
                    Some("cuda_probe_failed"),
                    true,
                    false,
                    70,
                ),
                doctor_case(
                    "auto-selected",
                    "auto",
                    true,
                    "selected_cuda",
                    Some("cuda:0"),
                    None,
                    true,
                    true,
                    0,
                ),
                doctor_case(
                    "forced-not-compiled",
                    "cuda:0",
                    false,
                    "cuda_not_compiled",
                    None,
                    Some("cuda_not_compiled"),
                    false,
                    false,
                    65,
                ),
                doctor_case(
                    "forced-unavailable-pre",
                    "cuda:0",
                    true,
                    "cuda_unavailable",
                    None,
                    Some("no_visible_cuda_device"),
                    false,
                    false,
                    65,
                ),
                doctor_case(
                    "forced-unavailable-post",
                    "cuda:0",
                    true,
                    "cuda_unavailable",
                    None,
                    Some("no_visible_cuda_device"),
                    true,
                    false,
                    65,
                ),
                doctor_case(
                    "forced-incompatible-pre",
                    "cuda:0",
                    true,
                    "cuda_incompatible",
                    None,
                    Some("cuda_incompatible"),
                    false,
                    false,
                    65,
                ),
                doctor_case(
                    "forced-incompatible-post",
                    "cuda:0",
                    true,
                    "cuda_incompatible",
                    None,
                    Some("cuda_incompatible"),
                    true,
                    false,
                    65,
                ),
                doctor_case(
                    "forced-probe-failed-pre",
                    "cuda:0",
                    true,
                    "probe_failed",
                    None,
                    Some("cuda_probe_failed"),
                    false,
                    false,
                    70,
                ),
                doctor_case(
                    "forced-probe-failed-post",
                    "cuda:0",
                    true,
                    "probe_failed",
                    None,
                    Some("cuda_probe_failed"),
                    true,
                    false,
                    70,
                ),
                doctor_case(
                    "forced-selected",
                    "cuda:0",
                    true,
                    "selected_cuda",
                    Some("cuda:0"),
                    None,
                    true,
                    true,
                    0,
                ),
                doctor_case(
                    "invalid",
                    "cuda",
                    true,
                    "invalid_policy",
                    None,
                    None,
                    false,
                    false,
                    70,
                ),
            ]
        });

    #[allow(clippy::too_many_arguments)]
    fn doctor_case(
        name: &'static str,
        policy: &'static str,
        cuda_compiled: bool,
        status: &'static str,
        effective: Option<&'static str>,
        reason: Option<&'static str>,
        inventory: bool,
        selected: bool,
        exit: i32,
    ) -> DoctorProcessCase {
        DoctorProcessCase {
            name,
            policy,
            cuda_compiled,
            status: match status {
                "selected_cuda" => fathomdb_embedder::DoctorGpuStatus::SelectedCuda,
                "selected_cpu_no_cuda" => fathomdb_embedder::DoctorGpuStatus::SelectedCpuNoCuda,
                "cuda_not_compiled" => fathomdb_embedder::DoctorGpuStatus::CudaNotCompiled,
                "cuda_unavailable" => fathomdb_embedder::DoctorGpuStatus::CudaUnavailable,
                "cuda_incompatible" => fathomdb_embedder::DoctorGpuStatus::CudaIncompatible,
                "invalid_policy" => fathomdb_embedder::DoctorGpuStatus::InvalidPolicy,
                "probe_failed" => fathomdb_embedder::DoctorGpuStatus::ProbeFailed,
                _ => panic!("unknown status"),
            },
            effective,
            reason: match reason {
                None => None,
                Some("cuda_not_compiled") => {
                    Some(fathomdb_embedder::DeviceResolutionReason::CudaNotCompiled)
                }
                Some("no_visible_cuda_device") => {
                    Some(fathomdb_embedder::DeviceResolutionReason::NoVisibleCudaDevice)
                }
                Some("cuda_incompatible") => {
                    Some(fathomdb_embedder::DeviceResolutionReason::CudaIncompatible)
                }
                Some("cuda_probe_failed") => {
                    Some(fathomdb_embedder::DeviceResolutionReason::CudaProbeFailed)
                }
                Some(_) => panic!("unknown reason"),
            },
            inventory,
            selected,
            exit,
        }
    }

    fn process_case(name: &str) -> DoctorProcessCase {
        *DOCTOR_PROCESS_CASES.iter().find(|case| case.name == name).expect("known process case")
    }

    fn process_report(case: DoctorProcessCase) -> fathomdb_embedder::DoctorGpuDiagnosticResult {
        let visible = fathomdb_embedder::CudaVisibleDevice {
            visible_ordinal: 0,
            uuid: "GPU-a".to_owned(),
            name: "GPU 0".to_owned(),
            compute_capability: Some("8.6".to_owned()),
        };

        struct FixtureProvider {
            inventory: Result<
                Vec<fathomdb_embedder::CudaVisibleDevice>,
                fathomdb_embedder::CudaProbeError,
            >,
            probe: Result<fathomdb_embedder::CudaDeviceInfo, fathomdb_embedder::CudaProbeError>,
        }

        impl fathomdb_embedder::CudaProvider for FixtureProvider {
            fn enumerate_visible_cuda_devices(
                &mut self,
            ) -> Result<Vec<fathomdb_embedder::CudaVisibleDevice>, fathomdb_embedder::CudaProbeError>
            {
                self.inventory.clone()
            }

            fn probe_cuda(
                &mut self,
                _ordinal: usize,
            ) -> Result<fathomdb_embedder::CudaDeviceInfo, fathomdb_embedder::CudaProbeError>
            {
                self.probe.clone()
            }
        }

        if case.status == fathomdb_embedder::DoctorGpuStatus::InvalidPolicy {
            return fathomdb_embedder::DoctorGpuDiagnosticResult::from_invalid_policy(
                case.policy,
                case.cuda_compiled,
            );
        }

        let classified_error = match case.status {
            fathomdb_embedder::DoctorGpuStatus::CudaUnavailable => {
                fathomdb_embedder::CudaProbeError::NoVisibleDevice
            }
            fathomdb_embedder::DoctorGpuStatus::CudaIncompatible => {
                fathomdb_embedder::CudaProbeError::Incompatible {
                    message: "fixture incompatible".to_owned(),
                }
            }
            _ => fathomdb_embedder::CudaProbeError::ProbeFailed {
                message: "fixture probe failed".to_owned(),
            },
        };
        let inventory = if case.name.ends_with("-pre") {
            Err(classified_error.clone())
        } else if case.inventory {
            Ok(vec![visible])
        } else {
            Ok(Vec::new())
        };
        let probe = if case.selected {
            Ok(fathomdb_embedder::CudaDeviceInfo::new(
                0,
                Some("GPU-a".to_owned()),
                Some("GPU 0".to_owned()),
                None,
                Some("8.6".to_owned()),
                None,
            ))
        } else {
            Err(classified_error)
        };
        let mut provider = FixtureProvider { inventory, probe };
        fathomdb_embedder::diagnose_gpu(
            case.policy.parse().expect("valid fixture policy"),
            case.cuda_compiled,
            &mut provider,
        )
    }

    fn expected_doctor_json(case: DoctorProcessCase) -> String {
        let devices = if case.inventory {
            r#"[{"visible_ordinal":0,"uuid":"GPU-a","name":"GPU 0","compute_capability":"8.6"}]"#
        } else {
            "[]"
        };
        format!(
            "{{\"schema_version\":\"fathomdb.doctor.gpu.v1\",\"policy\":{},\"cuda_compiled\":{},\"status\":\"{}\",\"effective_device\":{},\"devices\":{},\"reason\":{},\"selected_uuid\":{}}}\n",
            serde_json::to_string(case.policy).unwrap(),
            case.cuda_compiled,
            case.status.as_str(),
            serde_json::to_string(&case.effective).unwrap(),
            devices,
            serde_json::to_string(&case.reason.map(|reason| reason.as_str())).unwrap(),
            serde_json::to_string(&case.selected.then_some("GPU-a")).unwrap(),
        )
    }

    fn expected_doctor_text(case: DoctorProcessCase) -> String {
        let mut output = format!(
            "doctor gpu\npolicy={}\ncuda_compiled={}\nstatus={}\neffective_device={}\nreason={}\ndevices={}\n",
            serde_json::to_string(case.policy).unwrap(),
            case.cuda_compiled,
            case.status.as_str(),
            case.effective.unwrap_or("null"),
            case.reason.map_or("null", |reason| reason.as_str()),
            usize::from(case.inventory),
        );
        if case.inventory {
            output.push_str(
                r#"device={"visible_ordinal":0,"uuid":"GPU-a","name":"GPU 0","compute_capability":"8.6"}"#,
            );
            output.push('\n');
        }
        output
            .push_str(&format!("selected_uuid={}\n", if case.selected { "GPU-a" } else { "null" }));
        output
    }

    #[test]
    fn doctor_gpu_process_fixture_child() {
        let Ok(case_name) = std::env::var("FATHOMDB_INTERNAL_TEST_DOCTOR_CASE") else {
            return;
        };
        let json_mode = std::env::var_os("FATHOMDB_INTERNAL_TEST_DOCTOR_JSON").is_some();
        let argv = if json_mode {
            vec!["fathomdb", "doctor", "gpu", "--json"]
        } else {
            vec!["fathomdb", "doctor", "gpu"]
        };
        let cli = Cli::try_parse_from(argv).expect("real doctor gpu argv parses");
        let args = match cli {
            Cli { command: Command::Doctor(DoctorArgs { command: DoctorCommand::Gpu(args) }) } => {
                args
            }
            _ => panic!("fixture argv must route only to doctor gpu"),
        };
        let case = process_case(&case_name);
        let report = process_report(case);
        let (output, exit_code) = doctor_gpu_outcome(args, &report);
        std::fs::write(
            std::env::var("FATHOMDB_INTERNAL_TEST_DOCTOR_CAPTURE").expect("capture path"),
            output,
        )
        .expect("write isolated process capture");
        std::process::exit(exit_code);
    }

    #[test]
    fn doctor_gpu_process_matrix_has_exact_outputs_and_no_side_effects() {
        if std::env::var_os("FATHOMDB_INTERNAL_TEST_DOCTOR_CASE").is_some() {
            return;
        }
        let executable = std::env::current_exe().expect("current test executable");
        for case in DOCTOR_PROCESS_CASES.iter() {
            for json_mode in [false, true] {
                let root = tempfile::tempdir().expect("isolated doctor process root");
                let capture = root.path().join("capture");
                let trace = root.path().join("trace");
                let cwd = root.path().join("cwd");
                let home = root.path().join("home-canary");
                let xdg = root.path().join("xdg-canary");
                let hf = root.path().join("hf-canary");
                let model = root.path().join("model-canary");
                let database = root.path().join("database-canary");
                for directory in [&cwd, &home, &xdg, &hf, &model, &database] {
                    std::fs::create_dir(directory).expect("create canary root");
                }

                let mut command = std::process::Command::new("strace");
                command
                    .args(["-f", "-qq", "-e", "trace=%file,%network", "-o"])
                    .arg(&trace)
                    .arg(&executable)
                    .args(["--exact", "tests::doctor_gpu_process_fixture_child", "--nocapture"])
                    .current_dir(&cwd)
                    .env("HOME", &home)
                    .env("XDG_CACHE_HOME", &xdg)
                    .env("XDG_CONFIG_HOME", &xdg)
                    .env("HF_HOME", &hf)
                    .env("HF_HUB_CACHE", &hf)
                    .env("FATHOMDB_MODEL_CACHE", &model)
                    // libtest resolves TERM through terminfo and falls back to
                    // $HOME/.terminfo (a canary) when the entry lives elsewhere,
                    // such as /lib/terminfo on Ubuntu.
                    .env_remove("TERM")
                    .env("FATHOMDB_INTERNAL_TEST_DOCTOR_CASE", case.name)
                    .env("FATHOMDB_INTERNAL_TEST_DOCTOR_CAPTURE", &capture);
                if json_mode {
                    command.env("FATHOMDB_INTERNAL_TEST_DOCTOR_JSON", "1");
                }
                let output = command.output().expect("run straced doctor fixture child");
                assert_eq!(output.status.code(), Some(case.exit), "{} json={json_mode}", case.name);
                assert!(
                    output.stderr.is_empty(),
                    "{} json={json_mode}: {}",
                    case.name,
                    String::from_utf8_lossy(&output.stderr)
                );
                let captured = std::fs::read_to_string(&capture).expect("read child output");
                let expected = if json_mode {
                    expected_doctor_json(*case)
                } else {
                    expected_doctor_text(*case)
                };
                assert_eq!(captured, expected, "{} json={json_mode}", case.name);

                let syscalls = std::fs::read_to_string(&trace).expect("read syscall evidence");
                assert!(!syscalls.contains("socket("), "{} opened a network socket", case.name);
                assert!(
                    !syscalls.contains("connect("),
                    "{} attempted a network connection",
                    case.name
                );
                let capture_path = capture.to_string_lossy();
                for syscall in syscalls.lines() {
                    let opens_for_mutation = (syscall.contains("open(")
                        || syscall.contains("openat("))
                        && ["O_WRONLY", "O_RDWR", "O_CREAT", "O_TRUNC"]
                            .iter()
                            .any(|flag| syscall.contains(flag));
                    let mutates_path = [
                        "creat(",
                        "unlink(",
                        "unlinkat(",
                        "rename(",
                        "renameat(",
                        "renameat2(",
                        "mkdir(",
                        "mkdirat(",
                        "rmdir(",
                    ]
                    .iter()
                    .any(|name| syscall.contains(name));
                    assert!(
                        !(opens_for_mutation || mutates_path)
                            || syscall.contains(capture_path.as_ref()),
                        "{} mutated the filesystem outside its capture: {syscall}",
                        case.name,
                    );
                }
                for forbidden in [&home, &xdg, &hf, &model, &database] {
                    assert!(
                        !syscalls.contains(&forbidden.to_string_lossy().into_owned()),
                        "{} accessed forbidden root {}",
                        case.name,
                        forbidden.display(),
                    );
                    assert_eq!(std::fs::read_dir(forbidden).unwrap().count(), 0);
                }
            }
        }
    }

    /// Fails the test on any CUDA activity: early returns must not reach it.
    struct NoCudaAllowed;

    impl CudaAllocatorProbe for NoCudaAllowed {
        fn run_early_init(&mut self) -> fathomdb_embedder::ModuleLoadInit {
            panic!("an early return ran the early cuInit helper")
        }

        fn resolve_device(&mut self) -> Result<Option<fathomdb_embedder::CudaDeviceInfo>, String> {
            panic!("an early return probed a CUDA device")
        }

        fn context_state(
            &mut self,
            _ordinal: usize,
        ) -> Option<fathomdb_embedder::CudaPrimaryContextState> {
            panic!("an early return read the primary context")
        }
    }

    struct FixtureAllocatorProbe {
        init: fathomdb_embedder::ModuleLoadInit,
        device: Result<Option<fathomdb_embedder::CudaDeviceInfo>, String>,
        state: Option<fathomdb_embedder::CudaPrimaryContextState>,
        calls: Vec<&'static str>,
    }

    impl CudaAllocatorProbe for FixtureAllocatorProbe {
        fn run_early_init(&mut self) -> fathomdb_embedder::ModuleLoadInit {
            self.calls.push("early_init");
            self.init
        }

        fn resolve_device(&mut self) -> Result<Option<fathomdb_embedder::CudaDeviceInfo>, String> {
            self.calls.push("resolve_device");
            self.device.clone()
        }

        fn context_state(
            &mut self,
            ordinal: usize,
        ) -> Option<fathomdb_embedder::CudaPrimaryContextState> {
            assert_eq!(ordinal, 0);
            self.calls.push("context_state");
            self.state
        }
    }

    fn allocator_inputs(
        embed_cuda: bool,
        embed_policy: Option<&'static str>,
    ) -> CudaAllocatorInputs<'static> {
        CudaAllocatorInputs {
            built: embed_cuda,
            embed_cuda_compiled: embed_cuda,
            rerank_cuda_compiled: false,
            embed_policy,
            rerank_policy: None,
            pool: default_pool_settings(),
        }
    }

    fn default_pool_settings() -> fathomdb_embedder::PoolSettingsInForce {
        let default = Some(fathomdb_embedder::PoolSettingSource::Default);
        fathomdb_embedder::PoolSettingsInForce {
            mode: Some(fathomdb_embedder::PoolMode::Auto),
            mode_source: default,
            max_size_source: default,
            release_threshold_source: default,
        }
    }

    const NOT_APPLICABLE_JSON: &str = "{\"schema_version\":\"fathomdb.doctor.cuda-allocator.v1\",\"built\":BUILT,\"module_load_init\":\"not_at_load\",\"pool_mode\":\"auto\",\"pool_mode_source\":\"default\",\"path\":null,\"reason\":\"not_applicable\",\"pool_max_size_bytes\":null,\"pool_max_size_source\":\"default\",\"release_threshold\":null,\"pool_release_threshold_source\":\"default\",\"cuda_context_state\":null}\n";

    #[test]
    fn doctor_cuda_allocator_explicit_cpu_returns_before_any_cuda_call() {
        let record = diagnose_cuda_allocator(
            &allocator_inputs(true, Some("cpu")),
            &PlatformFixture::classic_tegra(),
            &mut NoCudaAllowed,
        )
        .expect("cpu early return");
        assert_eq!(
            cuda_allocator_output(&record, true),
            NOT_APPLICABLE_JSON.replace("BUILT", "true")
        );
    }

    #[test]
    fn doctor_cuda_allocator_affirmed_sbsa_returns_before_any_cuda_call() {
        for platform in [PlatformFixture::arm64_sbsa(), PlatformFixture::thor()] {
            let record = diagnose_cuda_allocator(
                &allocator_inputs(true, None),
                &platform,
                &mut NoCudaAllowed,
            )
            .expect("sbsa early return");
            assert_eq!(
                cuda_allocator_output(&record, true),
                NOT_APPLICABLE_JSON.replace("BUILT", "true")
            );
        }
    }

    #[test]
    fn doctor_cuda_allocator_without_a_cuda_feature_returns_before_any_cuda_call() {
        let record = diagnose_cuda_allocator(
            &allocator_inputs(false, None),
            &PlatformFixture::classic_tegra(),
            &mut NoCudaAllowed,
        )
        .expect("non-CUDA early return");
        assert_eq!(
            cuda_allocator_output(&record, true),
            NOT_APPLICABLE_JSON.replace("BUILT", "false")
        );
        assert_eq!(
            cuda_allocator_output(&record, false),
            "doctor cuda-allocator\nschema_version=fathomdb.doctor.cuda-allocator.v1\nbuilt=false\nmodule_load_init=not_at_load\npool_mode=auto\npool_mode_source=default\npath=null\nreason=not_applicable\npool_max_size_bytes=null\npool_max_size_source=default\nrelease_threshold=null\npool_release_threshold_source=default\ncuda_context_state=null\n"
        );
    }

    #[test]
    fn doctor_cuda_allocator_runs_early_init_then_probe_and_reports_the_decision() {
        let report = fathomdb_embedder::CudaAllocatorReport::new(
            Some(fathomdb_embedder::CudaAllocatorPath::Private),
            fathomdb_embedder::CudaAllocatorReason::PrivatePool,
            Some(3 << 30),
            Some(fathomdb_embedder::ReleaseThreshold::Zero),
            fathomdb_embedder::ModuleLoadInit::Ran,
            Some(fathomdb_embedder::PoolMode::On),
            Some(fathomdb_embedder::PoolSettingSource::Env),
            Some(fathomdb_embedder::PoolSettingSource::Default),
            Some(fathomdb_embedder::PoolSettingSource::Default),
        );
        let mut probe = FixtureAllocatorProbe {
            init: fathomdb_embedder::ModuleLoadInit::Ran,
            device: Ok(Some(
                fathomdb_embedder::CudaDeviceInfo::new(0, None, None, None, None, None)
                    .with_cuda_allocator(Some(report)),
            )),
            state: Some(fathomdb_embedder::CudaPrimaryContextState { active: true, flags: 8 }),
            calls: Vec::new(),
        };
        let mut inputs = allocator_inputs(true, None);
        inputs.pool.mode = Some(fathomdb_embedder::PoolMode::On);
        inputs.pool.mode_source = Some(fathomdb_embedder::PoolSettingSource::Env);
        let record =
            diagnose_cuda_allocator(&inputs, &PlatformFixture::classic_tegra(), &mut probe)
                .expect("probe succeeds");
        assert_eq!(probe.calls, ["early_init", "resolve_device", "context_state"]);
        assert_eq!(
            cuda_allocator_output(&record, true),
            "{\"schema_version\":\"fathomdb.doctor.cuda-allocator.v1\",\"built\":true,\"module_load_init\":\"ran\",\"pool_mode\":\"on\",\"pool_mode_source\":\"env\",\"path\":\"private\",\"reason\":\"private_pool\",\"pool_max_size_bytes\":3221225472,\"pool_max_size_source\":\"default\",\"release_threshold\":\"0\",\"pool_release_threshold_source\":\"default\",\"cuda_context_state\":{\"state\":\"active\",\"flags\":8}}\n"
        );
        assert_eq!(
            cuda_allocator_output(&record, false),
            "doctor cuda-allocator\nschema_version=fathomdb.doctor.cuda-allocator.v1\nbuilt=true\nmodule_load_init=ran\npool_mode=on\npool_mode_source=env\npath=private\nreason=private_pool\npool_max_size_bytes=3221225472\npool_max_size_source=default\nrelease_threshold=0\npool_release_threshold_source=default\ncuda_context_state=active flags=8\n"
        );
    }

    #[test]
    fn doctor_cuda_allocator_reports_a_cpu_resolution_and_a_missing_report_as_not_applicable() {
        for device in
            [None, Some(fathomdb_embedder::CudaDeviceInfo::new(0, None, None, None, None, None))]
        {
            let has_device = device.is_some();
            let mut probe = FixtureAllocatorProbe {
                init: fathomdb_embedder::ModuleLoadInit::OptedOut,
                device: Ok(device),
                state: Some(fathomdb_embedder::CudaPrimaryContextState { active: false, flags: 0 }),
                calls: Vec::new(),
            };
            let mut inputs = allocator_inputs(true, None);
            inputs.built = false;
            let record =
                diagnose_cuda_allocator(&inputs, &PlatformFixture::non_aarch64(), &mut probe)
                    .expect("probe succeeds");
            let state = if has_device { "{\"state\":\"inactive\",\"flags\":0}" } else { "null" };
            assert_eq!(
                cuda_allocator_output(&record, true),
                format!("{{\"schema_version\":\"fathomdb.doctor.cuda-allocator.v1\",\"built\":false,\"module_load_init\":\"opted_out\",\"pool_mode\":\"auto\",\"pool_mode_source\":\"default\",\"path\":null,\"reason\":\"not_applicable\",\"pool_max_size_bytes\":null,\"pool_max_size_source\":\"default\",\"release_threshold\":null,\"pool_release_threshold_source\":\"default\",\"cuda_context_state\":{state}}}\n")
            );
        }
    }

    #[test]
    fn doctor_cuda_allocator_probe_failure_is_an_internal_failure() {
        let mut probe = FixtureAllocatorProbe {
            init: fathomdb_embedder::ModuleLoadInit::Ran,
            device: Err("cuda:0 was refused".to_owned()),
            state: None,
            calls: Vec::new(),
        };
        let error = diagnose_cuda_allocator(
            &allocator_inputs(true, Some("cuda:0")),
            &PlatformFixture::classic_tegra(),
            &mut probe,
        )
        .expect_err("a refused probe fails");
        assert!(error.contains("cuda:0 was refused"), "{error}");
        assert_eq!(cuda_allocator_exit_code(&Err(error)), exit_code::UNRECOVERABLE);
        let record = diagnose_cuda_allocator(
            &allocator_inputs(false, None),
            &PlatformFixture::classic_tegra(),
            &mut NoCudaAllowed,
        );
        assert_eq!(cuda_allocator_exit_code(&record), exit_code::OK);
    }

    /// The `--cuda-pool-max-size` flag and `FATHOMDB_POOL_MAXSIZE` share one
    /// syntax: the flag accepts exactly what the embedder's parser accepts,
    /// with the same bytes, and adds only the 32 MiB lower bound.
    #[test]
    fn the_cuda_pool_max_size_flag_parses_like_the_environment() {
        for raw in [
            "33554432",
            "64M",
            "1G",
            "3G",
            "32M",
            "31M",
            "0",
            "",
            "G",
            "M",
            "3X",
            "1g",
            "1 G",
            "-1M",
            "+1M",
            "18446744073709551615",
            "17179869184G",
            "18446744073709551616",
        ] {
            let env = fathomdb_embedder::parse_pool_max_size_bytes(raw);
            let flag = parse_cuda_pool_max_size(raw);
            match env {
                Some(bytes) if bytes >= fathomdb_embedder::CUDA_POOL_MAX_SIZE_MIN => {
                    assert_eq!(flag, Ok(bytes), "{raw:?}");
                }
                _ => assert!(flag.is_err(), "{raw:?}: env {env:?}, flag {flag:?}"),
            }
        }
        assert_eq!(fathomdb_embedder::parse_pool_max_size_bytes("64M"), Some(64 << 20));
        assert_eq!(fathomdb_embedder::parse_pool_max_size_bytes("3X"), None);
    }

    #[test]
    fn doctor_cuda_allocator_parses_as_a_doctor_verb() {
        for argv in [
            vec!["fathomdb", "doctor", "cuda-allocator"],
            vec!["fathomdb", "doctor", "cuda-allocator", "--json"],
        ] {
            let json = argv.len() == 4;
            match Cli::try_parse_from(argv) {
                Ok(Cli {
                    command:
                        Command::Doctor(DoctorArgs { command: DoctorCommand::CudaAllocator(args) }),
                }) => assert_eq!(args.json, json),
                other => panic!("unexpected parse: {other:?}"),
            }
        }
    }

    fn library_report(
        library: &str,
        opened_as: &str,
        path: &str,
        version: &str,
    ) -> fathomdb_embedder::CudaLibraryReport {
        fathomdb_embedder::CudaLibraryReport::new(
            library,
            opened_as,
            Some(path.to_owned()),
            Some(version.to_owned()),
            12,
        )
    }

    #[test]
    fn doctor_cuda_libraries_parses_as_a_doctor_verb() {
        for argv in [
            vec!["fathomdb", "doctor", "cuda-libraries"],
            vec!["fathomdb", "doctor", "cuda-libraries", "--json"],
        ] {
            let json = argv.len() == 4;
            match Cli::try_parse_from(argv) {
                Ok(Cli {
                    command:
                        Command::Doctor(DoctorArgs { command: DoctorCommand::CudaLibraries(args) }),
                }) => assert_eq!(args.json, json),
                other => panic!("unexpected parse: {other:?}"),
            }
        }
    }

    #[test]
    fn doctor_cuda_libraries_json_has_the_v1_schema_and_every_library() {
        let diagnostic = fathomdb_embedder::CudaLibrariesDiagnostic::new(
            12,
            vec![
                library_report("driver", "libcuda.so", "/usr/lib/libcuda.so.580.178.04", "13.0"),
                library_report(
                    "cublas",
                    "libcublas.so.12",
                    "/opt/cuda/libcublas.so.12.6.1.4",
                    "12.6.1",
                ),
                library_report(
                    "curand",
                    "libcurand.so.10",
                    "/opt/cuda/libcurand.so.10.3.7.68",
                    "10.3.7",
                ),
            ],
            None,
            vec!["/usr/lib/libcuda.so.580.178.04".to_owned()],
        );
        let json: serde_json::Value =
            serde_json::from_str(&cuda_libraries_output(Some(&diagnostic), true)).expect("JSON");
        assert_eq!(json["schema_version"], "fathomdb.doctor.cuda-libraries.v1");
        assert_eq!(json["built"], true);
        assert_eq!(json["built_major"], 12);
        let libraries = json["libraries"].as_array().expect("libraries");
        let names: Vec<&str> =
            libraries.iter().map(|entry| entry["library"].as_str().unwrap()).collect();
        assert_eq!(names, ["driver", "cublas", "cublasLt", "curand", "nvrtc"]);
        let statuses: Vec<&str> =
            libraries.iter().map(|entry| entry["status"].as_str().unwrap()).collect();
        assert_eq!(statuses, ["loaded", "loaded", "not_loaded", "loaded", "not_loaded"]);
        assert_eq!(libraries[1]["opened_as"], "libcublas.so.12");
        assert_eq!(libraries[1]["path"], "/opt/cuda/libcublas.so.12.6.1.4");
        assert_eq!(libraries[3]["version"], "10.3.7");
        assert!(libraries[2]["path"].is_null());
        assert!(json["refusal"].is_null());
        assert_eq!(json["maps"], serde_json::json!(["/usr/lib/libcuda.so.580.178.04"]));
        assert_eq!(cuda_libraries_exit_code(Some(&diagnostic)), exit_code::OK);

        let not_built: serde_json::Value =
            serde_json::from_str(&cuda_libraries_output(None, true)).expect("JSON");
        assert_eq!(not_built["built"], false);
        assert!(not_built["built_major"].is_null());
        assert_eq!(not_built["libraries"].as_array().map(Vec::len), Some(5));
        assert_eq!(cuda_libraries_exit_code(None), exit_code::OK);
    }

    #[test]
    fn doctor_cuda_libraries_exits_70_on_a_refusal() {
        let refusal = fathomdb_embedder::CudaLibraryRefusal::new(
            "cublas",
            fathomdb_embedder::CudaLibraryRefusalReason::Missing,
            None,
            None,
            12,
            vec![
                ("libcublas.so.12".to_owned(), "not found".to_owned()),
                ("libcublas.so".to_owned(), "not found".to_owned()),
            ],
            Vec::new(),
        );
        let diagnostic = fathomdb_embedder::CudaLibrariesDiagnostic::new(
            12,
            vec![library_report("driver", "libcuda.so", "/usr/lib/libcuda.so.580.178.04", "13.0")],
            Some(refusal),
            Vec::new(),
        );
        assert_eq!(cuda_libraries_exit_code(Some(&diagnostic)), exit_code::UNRECOVERABLE);
        let json: serde_json::Value =
            serde_json::from_str(&cuda_libraries_output(Some(&diagnostic), true)).expect("JSON");
        let refusal = &json["refusal"];
        assert_eq!(refusal["kind"], "cuda_library_unavailable");
        assert_eq!(refusal["library"], "cublas");
        assert_eq!(refusal["reason"], "missing");
        assert_eq!(refusal["required_major"], 12);
        assert_eq!(refusal["tried"][0]["name"], "libcublas.so.12");
        assert!(
            refusal["message"].as_str().is_some_and(
                |message| message.contains("pip install nvidia-cublas-cu12 nvidia-curand-cu12")
            ),
            "{refusal}"
        );
        assert_eq!(json["libraries"][1]["status"], "refused");
        let text = cuda_libraries_output(Some(&diagnostic), false);
        assert!(text.starts_with("doctor cuda-libraries\n"), "{text}");
        assert!(text.contains("refusal=cublas missing"), "{text}");
    }
}
