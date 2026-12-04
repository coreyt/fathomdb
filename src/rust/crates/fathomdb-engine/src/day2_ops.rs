//! Un-gated Day-2 maintenance operations (`PR-03` Phase A hot backup,
//! `PR-05` online incremental compaction) and operator-gated offline helpers
//! (`verify_export_file`, `compact_offline`).

use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use rusqlite::Connection;
use sha2::{Digest, Sha256};

use crate::connection_runtime::internal_debt_probe;
use crate::errors::EngineError;
use crate::identity::hex_encode;
use crate::open::{immutable_uri, open_regular_file_nofollow};
use crate::Engine;

#[cfg(feature = "operator")]
use std::time::{Duration, SystemTime};

#[cfg(feature = "operator")]
use fathomdb_schema::SCHEMA_VERSION;

#[cfg(feature = "operator")]
use crate::errors::{map_open_sqlite_error, EngineOpenError, OpenStage};
#[cfg(feature = "operator")]
use crate::open::{
    acquire_lock_without_metadata_mutation, canonical_database_path, classify_wal_sidecar,
    probe_database_header, probe_open_integrity, read_only_sqlite_uri, reject_legacy_shape,
    sqlite_uri, ShmSnapshot, WalSidecarHeader,
};
#[cfg(feature = "operator")]
use crate::{configure_runtime_for_open, register_sqlite_vec_extension};

const STREAM_HASH_BUF_BYTES: usize = 64 * 1024;
const INCREMENTAL_VACUUM_CHUNK_PAGES: u32 = 256;

/// Execute `PRAGMA incremental_vacuum(N)` by stepping all returned rows to completion.
///
/// SQLite yields one result row per freed page; calling `execute_batch` without
/// draining all rows stops after reclaiming a single page.
fn run_incremental_vacuum_chunk(conn: &Connection, chunk: u32) -> rusqlite::Result<()> {
    if chunk == 0 {
        return Ok(());
    }
    let mut stmt = conn.prepare(&format!("PRAGMA incremental_vacuum({chunk})"))?;
    let mut rows = stmt.query([])?;
    while rows.next()?.is_some() {}
    Ok(())
}

/// Outcome of a hot in-process backup produced by [`Engine::backup`].
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BackupReport {
    /// Final verified snapshot path on disk.
    pub path: PathBuf,
    /// Lowercase hex SHA-256 digest of the snapshot bytes (matching `<path>.sha256`).
    pub sha256: String,
    /// Exact byte length of the snapshot file.
    pub bytes: u64,
    /// SQLite `PRAGMA user_version` recorded in the verified snapshot.
    pub schema_version: u32,
}

/// Outcome of bounded incremental disk-space reclamation produced by
/// [`Engine::compact`] or offline `fathomdb doctor compact`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CompactReport {
    /// SQLite `PRAGMA auto_vacuum` mode (`"incremental"`, `"full"`, or `"none"`).
    pub auto_vacuum_mode: String,
    /// Total database page count before compaction.
    pub page_count_before: u64,
    /// Total database page count after compaction.
    pub page_count_after: u64,
    /// Freelist page count before compaction.
    pub freelist_before: u64,
    /// Freelist page count after compaction.
    pub freelist_after: u64,
    /// Total pages reclaimed across `PRAGMA incremental_vacuum` chunks (may differ
    /// from `page_count_before - page_count_after` under concurrent writes).
    pub pages_reclaimed: u64,
    /// SQLite `PRAGMA wal_checkpoint(PASSIVE)` busy indicator (`0` = not blocked).
    pub wal_busy: u32,
    /// Total WAL frames observed by the passive checkpoint.
    pub wal_log: u32,
    /// WAL frames copied into the main database file by the passive checkpoint.
    pub wal_checkpointed: u32,
}

/// Outcome of `fathomdb doctor verify-export`.
#[cfg(feature = "operator")]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VerifyExportReport {
    /// Verified snapshot path.
    pub path: PathBuf,
    /// Verified lowercase hex SHA-256 digest.
    pub sha256: String,
    /// Verified snapshot byte length.
    pub bytes: u64,
    /// Verified SQLite `PRAGMA user_version`.
    pub schema_version: u32,
    /// SQLite `PRAGMA quick_check` status (`"ok"`).
    pub integrity: String,
}

/// Typed refusal returned by [`verify_export_file`].
#[cfg(feature = "operator")]
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum VerifyExportError {
    /// Snapshot digest mismatch, corrupt SQLite payload, invalid schema version, or TOCTOU drift (`exit 65`).
    Corrupt { code: &'static str, message: String },
    /// Missing/unreadable/symlink snapshot or missing/symlinked/malformed digest file (`exit 70`).
    Unavailable { code: &'static str, message: String },
}

fn append_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut os = path.as_os_str().to_os_string();
    os.push(suffix);
    PathBuf::from(os)
}

fn random_hex_suffix() -> Result<String, EngineError> {
    let mut buf = [0u8; 8];
    getrandom::fill(&mut buf).map_err(|_| EngineError::Storage)?;
    Ok(hex_encode(&buf))
}

fn sync_parent_dir(path: &Path) {
    if let Some(parent) = path.parent() {
        if let Ok(dir) = File::open(parent) {
            let _ = dir.sync_all();
        }
    }
}

/// Stream a regular (non-symlink) file through a 64 KiB SHA-256 buffer.
pub(crate) fn stream_sha256_file(path: &Path) -> Result<(String, u64), EngineError> {
    let mut file =
        open_regular_file_nofollow(path, false, false).map_err(|_| EngineError::Storage)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; STREAM_HASH_BUF_BYTES];
    let mut total_bytes: u64 = 0;
    loop {
        let read = file.read(&mut buf).map_err(|_| EngineError::Storage)?;
        if read == 0 {
            break;
        }
        hasher.update(&buf[..read]);
        total_bytes = total_bytes.checked_add(read as u64).ok_or(EngineError::Storage)?;
    }
    let digest = hasher.finalize();
    Ok((hex_encode(digest.as_slice()), total_bytes))
}

/// Atomically write `bytes` to `target` via `<target>.part` -> `sync_all()` -> rename.
///
/// Refuses if `<target>.part` already exists (preserving it untouched) and cleans up
/// `<target>.part` only when created by this invocation.
#[cfg(feature = "operator")]
pub(crate) fn atomic_write_file(target: &Path, bytes: &[u8]) -> Result<(), EngineError> {
    let part_path = append_suffix(target, ".part");
    match std::fs::symlink_metadata(&part_path) {
        Ok(_) => return Err(EngineError::Storage),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
        Err(_) => return Err(EngineError::Storage),
    }
    let mut created_part = false;
    let write_res = (|| -> Result<(), EngineError> {
        let mut file =
            open_regular_file_nofollow(&part_path, true, true).map_err(|_| EngineError::Storage)?;
        created_part = true;
        file.write_all(bytes).map_err(|_| EngineError::Storage)?;
        file.sync_all().map_err(|_| EngineError::Storage)?;
        drop(file);
        std::fs::rename(&part_path, target).map_err(|_| EngineError::Storage)?;
        created_part = false;
        sync_parent_dir(target);
        Ok(())
    })();
    if write_res.is_err() && created_part {
        let _ = std::fs::remove_file(&part_path);
    }
    write_res
}

fn verify_backup_part_integrity(part_path: &Path) -> Result<u32, EngineError> {
    let conn = rusqlite::Connection::open_with_flags(
        immutable_uri(part_path),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY
            | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX
            | rusqlite::OpenFlags::SQLITE_OPEN_URI,
    )
    .map_err(|_| EngineError::Storage)?;
    conn.pragma_update(None, "query_only", "ON").map_err(|_| EngineError::Storage)?;
    let integrity: String = conn
        .query_row("PRAGMA integrity_check", [], |row| row.get(0))
        .map_err(|_| EngineError::Storage)?;
    if integrity != "ok" {
        return Err(EngineError::Storage);
    }
    let schema_version: u32 = conn
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .map_err(|_| EngineError::Storage)?;
    drop(conn);
    Ok(schema_version)
}

fn auto_vacuum_mode_str(raw: i64) -> &'static str {
    match raw {
        1 => "full",
        2 => "incremental",
        _ => "none",
    }
}

fn read_page_stats(conn: &rusqlite::Connection) -> Result<(i64, u64, u64), EngineError> {
    let auto_vacuum: i64 = conn
        .query_row("PRAGMA auto_vacuum", [], |row| row.get(0))
        .map_err(|_| EngineError::Storage)?;
    let page_count: i64 = conn
        .query_row("PRAGMA page_count", [], |row| row.get(0))
        .map_err(|_| EngineError::Storage)?;
    let freelist_count: i64 = conn
        .query_row("PRAGMA freelist_count", [], |row| row.get(0))
        .map_err(|_| EngineError::Storage)?;
    Ok((auto_vacuum, page_count.max(0) as u64, freelist_count.max(0) as u64))
}

fn run_wal_checkpoint_passive(conn: &rusqlite::Connection) -> Result<(u32, u32, u32), EngineError> {
    let (busy, log_frames, checkpointed): (i64, i64, i64) = internal_debt_probe(|| {
        conn.query_row("PRAGMA wal_checkpoint(PASSIVE)", [], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })
    })
    .map_err(|_| EngineError::Storage)?;
    Ok((busy.max(0) as u32, log_frames.max(0) as u32, checkpointed.max(0) as u32))
}

impl Engine {
    /// Materialize a hot, point-in-time SQLite backup at `out_path` without
    /// acquiring the writer mutex.
    ///
    /// Executes `VACUUM INTO` on a pooled reader connection, verifies
    /// `PRAGMA integrity_check == "ok"` and streams a 64 KiB SHA-256 digest
    /// before atomically promoting the snapshot to `out_path` and writing its
    /// companion `<out_path>.sha256` digest file.
    ///
    /// # Errors
    ///
    /// Returns [`EngineError::Closing`] if the engine is closed or closing, or
    /// [`EngineError::Storage`] if `out_path` (or any staging/companion path)
    /// already exists, is a symlink, collides with the live database or its
    /// sidecars, or if snapshot creation/verification fails.
    pub fn backup(&self, out_path: impl AsRef<Path>) -> Result<BackupReport, EngineError> {
        let _operation = self.ensure_open()?;
        let raw_out = out_path.as_ref();
        if raw_out.as_os_str().is_empty() || raw_out.as_os_str().to_string_lossy().contains('\0') {
            return Err(EngineError::Storage);
        }
        // Reject paths with trailing separators or without a final filename component.
        let raw_str = raw_out.to_string_lossy();
        if raw_str.ends_with('/') || raw_str.ends_with('\\') {
            return Err(EngineError::Storage);
        }
        let file_name = raw_out.file_name().ok_or(EngineError::Storage)?;
        let parent = raw_out
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        let canon_parent = parent.canonicalize().map_err(|_| EngineError::Storage)?;
        if !canon_parent.is_dir() {
            return Err(EngineError::Storage);
        }
        let target = canon_parent.join(file_name);
        #[cfg(windows)]
        crate::connection_runtime::ensure_sqlite_local_verbatim_path_safe(&target)
            .map_err(|_| EngineError::Storage)?;
        let fixed_part = append_suffix(&target, ".part");
        let sha_path = append_suffix(&target, ".sha256");
        let sha_part_path = append_suffix(&target, ".sha256.part");

        // Ordered precondition barrier: refuse if ANY of the 4 paths already exists
        // (regular file, 0-byte file, directory, or symlink) so pre-existing files
        // are never clobbered or deleted on error cleanup.
        for candidate in [&target, &fixed_part, &sha_path, &sha_part_path] {
            match std::fs::symlink_metadata(candidate) {
                Ok(_) => return Err(EngineError::Storage),
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
                Err(_) => return Err(EngineError::Storage),
            }
        }

        // Refuse collisions with the live DB path or any of its sidecars.
        let live_db = self.path.canonicalize().unwrap_or_else(|_| self.path.clone());
        let live_paths = [
            live_db.clone(),
            append_suffix(&live_db, "-wal"),
            append_suffix(&live_db, "-shm"),
            append_suffix(&live_db, "-journal"),
            append_suffix(&live_db, ".lock"),
        ];
        for candidate in [&target, &fixed_part, &sha_path, &sha_part_path] {
            if live_paths.iter().any(|live| live == candidate) {
                return Err(EngineError::Storage);
            }
        }

        // Use an unpredictable staging filename in `canon_parent` so SQLite's
        // `sqlite3OsOpen` cannot be raced with a pre-planted dangling symlink.
        let staging_path = append_suffix(&target, &format!(".part.{}", random_hex_suffix()?));
        #[cfg(windows)]
        crate::connection_runtime::ensure_sqlite_local_verbatim_path_safe(&staging_path)
            .map_err(|_| EngineError::Storage)?;
        if std::fs::symlink_metadata(&staging_path).is_ok() {
            return Err(EngineError::Storage);
        }

        let mut created_staging = false;
        let result = (|| -> Result<BackupReport, EngineError> {
            // Line above proved `staging_path` did not exist (`NotFound`), so mark
            // it created before `VACUUM INTO` so any partial file is unlinked on error.
            created_staging = true;
            self.reader_pool.vacuum_into(staging_path.clone())?;

            // Verify staging file is a regular file (not a symlink).
            let staging_meta =
                std::fs::symlink_metadata(&staging_path).map_err(|_| EngineError::Storage)?;
            if !staging_meta.file_type().is_file() {
                return Err(EngineError::Storage);
            }

            // Stream 64 KiB SHA-256 digest and drop read handle before SQLite probe.
            let (sha256, bytes) = stream_sha256_file(&staging_path)?;

            // Verify PRAGMA integrity_check == "ok" and read schema version via immutable URI.
            let schema_version = verify_backup_part_integrity(&staging_path)?;

            // Flush staging file with write handle (required for FlushFileBuffers on Windows),
            // explicitly drop before atomic rename.
            {
                let flush_handle = open_regular_file_nofollow(&staging_path, true, false)
                    .map_err(|_| EngineError::Storage)?;
                flush_handle.sync_all().map_err(|_| EngineError::Storage)?;
            }

            // Atomically promote staging snapshot -> final target WITHOUT overwriting
            // a concurrent winner (`hard_link` or `O_CREAT|O_EXCL` fallback).
            promote_file_no_clobber(&staging_path, &target).map_err(|_| EngineError::Storage)?;
            let promoted_target = true;
            created_staging = false;

            // Write companion `<target>.sha256` atomically without clobbering;
            // if this fails, unlink `<target>` only because this call won promotion.
            let file_name_utf8 = file_name.to_string_lossy();
            let sha_line = format!("{sha256}  {file_name_utf8}\n");
            let mut created_sha_part = false;
            let sha_res = (|| -> Result<(), EngineError> {
                let mut sha_file = open_regular_file_nofollow(&sha_part_path, true, true)
                    .map_err(|_| EngineError::Storage)?;
                created_sha_part = true;
                sha_file.write_all(sha_line.as_bytes()).map_err(|_| EngineError::Storage)?;
                sha_file.sync_all().map_err(|_| EngineError::Storage)?;
                drop(sha_file);
                promote_file_no_clobber(&sha_part_path, &sha_path)
                    .map_err(|_| EngineError::Storage)?;
                created_sha_part = false;
                Ok(())
            })();
            if sha_res.is_err() {
                if created_sha_part {
                    let _ = std::fs::remove_file(&sha_part_path);
                }
                if promoted_target {
                    let _ = std::fs::remove_file(&target);
                }
                return Err(EngineError::Storage);
            }

            sync_parent_dir(&target);
            Ok(BackupReport { path: target.clone(), sha256, bytes, schema_version })
        })();

        if result.is_err() && created_staging {
            let _ = std::fs::remove_file(&staging_path);
        }
        result
    }

    /// Reclaim up to `max_pages` freelist pages incrementally without blocking
    /// concurrent readers, followed by a non-blocking `PRAGMA wal_checkpoint(PASSIVE)`.
    ///
    /// Never runs a full in-place `VACUUM`. On legacy `PRAGMA auto_vacuum = NONE`
    /// stores, skips `incremental_vacuum`, runs `wal_checkpoint(PASSIVE)`, and
    /// reports `auto_vacuum_mode: "none"` with `pages_reclaimed: 0`.
    ///
    /// # Errors
    ///
    /// Returns [`EngineError::Closing`] if the engine is closed or closing, or
    /// [`EngineError::Storage`] on SQLite failure.
    pub fn compact(&self, max_pages: u32) -> Result<CompactReport, EngineError> {
        let _operation = self.ensure_open()?;

        let (auto_vacuum_raw, page_count_before, freelist_before) = {
            let guard = self.physical_writer(false)?;
            let conn = guard.as_ref().ok_or(EngineError::Closing)?;
            read_page_stats(conn)?
        };
        let auto_vacuum_mode = auto_vacuum_mode_str(auto_vacuum_raw).to_string();

        let mut reclaimed_total: u64 = 0;
        if auto_vacuum_raw == 2 && max_pages > 0 && freelist_before > 0 {
            let mut remaining = max_pages;
            while remaining > 0 {
                let chunk = remaining.min(INCREMENTAL_VACUUM_CHUNK_PAGES);
                let (fl_progress, pages_freed) = {
                    let guard = self.physical_writer(false)?;
                    let conn = guard.as_ref().ok_or(EngineError::Closing)?;
                    let (_, pc_before_chunk, fl_before_chunk) = read_page_stats(conn)?;
                    if fl_before_chunk == 0 {
                        break;
                    }
                    internal_debt_probe(|| run_incremental_vacuum_chunk(conn, chunk))
                        .map_err(|_| EngineError::Storage)?;
                    let (_, pc_after_chunk, fl_after_chunk) = read_page_stats(conn)?;
                    (
                        fl_before_chunk.saturating_sub(fl_after_chunk),
                        pc_before_chunk.saturating_sub(pc_after_chunk),
                    )
                };
                reclaimed_total = reclaimed_total.saturating_add(pages_freed);
                if fl_progress == 0 && pages_freed == 0 {
                    break;
                }
                remaining = remaining.saturating_sub(chunk);
            }
        }

        let (wal_busy, wal_log, wal_checkpointed, page_count_after, freelist_after) = {
            let guard = self.physical_writer(false)?;
            let conn = guard.as_ref().ok_or(EngineError::Closing)?;
            let (busy, log, ckpt) = run_wal_checkpoint_passive(conn)?;
            let (_, pc_after, fl_after) = read_page_stats(conn)?;
            (busy, log, ckpt, pc_after, fl_after)
        };

        Ok(CompactReport {
            auto_vacuum_mode,
            page_count_before,
            page_count_after,
            freelist_before,
            freelist_after,
            pages_reclaimed: reclaimed_total,
            wal_busy,
            wal_log,
            wal_checkpointed,
        })
    }
}

/// Promote `src` to `dst` without overwriting an existing `dst`.
///
/// Uses `std::fs::hard_link` when supported by the filesystem, and falls back to
/// a non-clobbering `O_CREAT|O_EXCL` (`create_new(true)`) streaming copy +
/// `sync_all` when `hard_link` fails with `Unsupported` or `PermissionDenied`
/// (e.g., FAT/exFAT/restricted Windows volumes).
fn promote_file_no_clobber(src: &Path, dst: &Path) -> std::io::Result<()> {
    match std::fs::hard_link(src, dst) {
        Ok(()) => {
            let _ = std::fs::remove_file(src);
            Ok(())
        }
        Err(err)
            if matches!(
                err.kind(),
                std::io::ErrorKind::Unsupported | std::io::ErrorKind::PermissionDenied
            ) =>
        {
            let mut reader = open_regular_file_nofollow(src, false, false)?;
            let mut writer = open_regular_file_nofollow(dst, true, true)?;
            let copy_res = std::io::copy(&mut reader, &mut writer).and_then(|_| writer.sync_all());
            drop(writer);
            drop(reader);
            if let Err(copy_err) = copy_res {
                let _ = std::fs::remove_file(dst);
                return Err(copy_err);
            }
            let _ = std::fs::remove_file(src);
            Ok(())
        }
        Err(err) => Err(err),
    }
}

#[cfg(feature = "operator")]
fn is_valid_sha256_hex(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

#[cfg(feature = "operator")]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct FileFingerprint {
    len: u64,
    modified: Option<SystemTime>,
    #[cfg(unix)]
    dev: u64,
    #[cfg(unix)]
    ino: u64,
}

#[cfg(feature = "operator")]
impl FileFingerprint {
    fn from_metadata(meta: &std::fs::Metadata) -> Self {
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt;
        Self {
            len: meta.len(),
            modified: meta.modified().ok(),
            #[cfg(unix)]
            dev: meta.dev(),
            #[cfg(unix)]
            ino: meta.ino(),
        }
    }
}

#[cfg(feature = "operator")]
fn load_expected_export_digest(path: &Path) -> Result<(String, Option<u64>), VerifyExportError> {
    let sha_path = append_suffix(path, ".sha256");
    let manifest_path = append_suffix(path, ".manifest.json");

    let sha_exists = match std::fs::symlink_metadata(&sha_path) {
        Ok(meta) => {
            if !meta.file_type().is_file() {
                return Err(VerifyExportError::Unavailable {
                    code: "E_VERIFY_DIGEST_INVALID",
                    message: "companion .sha256 path is not a regular file".to_string(),
                });
            }
            true
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => false,
        Err(_) => {
            return Err(VerifyExportError::Unavailable {
                code: "E_VERIFY_DIGEST_UNREADABLE",
                message: "companion .sha256 file is not accessible".to_string(),
            });
        }
    };

    if sha_exists {
        let file = open_regular_file_nofollow(&sha_path, false, false).map_err(|_| {
            VerifyExportError::Unavailable {
                code: "E_VERIFY_DIGEST_UNREADABLE",
                message: "companion .sha256 file cannot be opened safely".to_string(),
            }
        })?;
        const MAX_SHA256_SIDE_BYTES: usize = 16 * 1024;
        let mut raw_bytes = Vec::new();
        file.take((MAX_SHA256_SIDE_BYTES + 1) as u64).read_to_end(&mut raw_bytes).map_err(
            |_| VerifyExportError::Unavailable {
                code: "E_VERIFY_DIGEST_UNREADABLE",
                message: "failed reading companion .sha256 file".to_string(),
            },
        )?;
        if raw_bytes.len() > MAX_SHA256_SIDE_BYTES {
            return Err(VerifyExportError::Unavailable {
                code: "E_VERIFY_DIGEST_MALFORMED",
                message: "companion .sha256 file exceeds 16 KiB limit".to_string(),
            });
        }
        let content = String::from_utf8(raw_bytes).map_err(|_| VerifyExportError::Unavailable {
            code: "E_VERIFY_DIGEST_MALFORMED",
            message: "companion .sha256 file is not valid UTF-8".to_string(),
        })?;
        let lines: Vec<&str> = content.lines().filter(|l| !l.trim().is_empty()).collect();
        if lines.len() != 1 {
            return Err(VerifyExportError::Unavailable {
                code: "E_VERIFY_DIGEST_MALFORMED",
                message: "companion .sha256 file must contain exactly one digest line".to_string(),
            });
        }
        let line = lines[0];
        let mut parts = line.split_whitespace();
        let digest = parts.next().unwrap_or("");
        let filename = parts.next().unwrap_or("");
        let expected_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if !is_valid_sha256_hex(digest)
            || filename.is_empty()
            || parts.next().is_some()
            || filename != expected_name
        {
            return Err(VerifyExportError::Unavailable {
                code: "E_VERIFY_DIGEST_MALFORMED",
                message: "companion .sha256 line is malformed or filename does not match target"
                    .to_string(),
            });
        }
        return Ok((digest.to_string(), None));
    }

    // Fallback to `.manifest.json` written by `doctor safe-export`.
    match std::fs::symlink_metadata(&manifest_path) {
        Ok(meta) if meta.file_type().is_file() => {}
        Ok(_) => {
            return Err(VerifyExportError::Unavailable {
                code: "E_VERIFY_DIGEST_INVALID",
                message: "companion .manifest.json path is not a regular file".to_string(),
            });
        }
        Err(_) => {
            return Err(VerifyExportError::Unavailable {
                code: "E_VERIFY_DIGEST_MISSING",
                message: "missing companion .sha256 or .manifest.json digest file".to_string(),
            });
        }
    }
    let file = open_regular_file_nofollow(&manifest_path, false, false).map_err(|_| {
        VerifyExportError::Unavailable {
            code: "E_VERIFY_DIGEST_UNREADABLE",
            message: "companion .manifest.json cannot be opened safely".to_string(),
        }
    })?;
    const MAX_MANIFEST_BYTES: usize = 1024 * 1024;
    let mut raw_bytes = Vec::new();
    file.take((MAX_MANIFEST_BYTES + 1) as u64).read_to_end(&mut raw_bytes).map_err(|_| {
        VerifyExportError::Unavailable {
            code: "E_VERIFY_DIGEST_UNREADABLE",
            message: "failed reading companion .manifest.json".to_string(),
        }
    })?;
    if raw_bytes.len() > MAX_MANIFEST_BYTES {
        return Err(VerifyExportError::Unavailable {
            code: "E_VERIFY_DIGEST_MALFORMED",
            message: "companion .manifest.json exceeds 1 MiB limit".to_string(),
        });
    }
    let raw = String::from_utf8(raw_bytes).map_err(|_| VerifyExportError::Unavailable {
        code: "E_VERIFY_DIGEST_MALFORMED",
        message: "companion .manifest.json is not valid UTF-8".to_string(),
    })?;
    let parsed: serde_json::Value =
        serde_json::from_str(&raw).map_err(|_| VerifyExportError::Unavailable {
            code: "E_VERIFY_DIGEST_MALFORMED",
            message: "companion .manifest.json is not valid JSON".to_string(),
        })?;
    let obj = parsed.as_object().ok_or_else(|| VerifyExportError::Unavailable {
        code: "E_VERIFY_DIGEST_MALFORMED",
        message: "companion .manifest.json must be a JSON object".to_string(),
    })?;
    let digest = obj
        .get("sha256")
        .and_then(serde_json::Value::as_str)
        .filter(|s| is_valid_sha256_hex(s))
        .ok_or_else(|| VerifyExportError::Unavailable {
            code: "E_VERIFY_DIGEST_MALFORMED",
            message: "companion .manifest.json has missing or invalid sha256".to_string(),
        })?;
    let expected_bytes = match obj.get("byte_count") {
        None => None,
        Some(v) => Some(v.as_u64().ok_or_else(|| VerifyExportError::Unavailable {
            code: "E_VERIFY_DIGEST_MALFORMED",
            message: "companion .manifest.json byte_count must be an unsigned integer".to_string(),
        })?),
    };
    Ok((digest.to_string(), expected_bytes))
}

/// Read-only verification of a snapshot produced by [`Engine::backup`] or
/// [`Engine::safe_export`]. Safe in read-only directories (`immutable=1`).
#[cfg(feature = "operator")]
pub fn verify_export_file(path: impl AsRef<Path>) -> Result<VerifyExportReport, VerifyExportError> {
    let path = path.as_ref();
    let pre_meta = std::fs::symlink_metadata(path).map_err(|_| VerifyExportError::Unavailable {
        code: "E_VERIFY_EXPORT_MISSING",
        message: "export snapshot path does not exist or is unreadable".to_string(),
    })?;
    if !pre_meta.file_type().is_file() {
        return Err(VerifyExportError::Unavailable {
            code: "E_VERIFY_EXPORT_NOT_REGULAR",
            message: "export snapshot path must be a regular file (not a symlink or directory)"
                .to_string(),
        });
    }

    let (expected_sha, expected_bytes) = load_expected_export_digest(path)?;

    // Pin metadata while streaming SHA-256 through a 64 KiB buffer.
    let mut file = open_regular_file_nofollow(path, false, false).map_err(|_| {
        VerifyExportError::Unavailable {
            code: "E_VERIFY_EXPORT_UNREADABLE",
            message: "export snapshot cannot be opened safely".to_string(),
        }
    })?;
    let open_meta = file.metadata().map_err(|_| VerifyExportError::Unavailable {
        code: "E_VERIFY_EXPORT_UNREADABLE",
        message: "cannot read export snapshot metadata".to_string(),
    })?;
    let fp_before = FileFingerprint::from_metadata(&open_meta);

    let mut hasher = Sha256::new();
    let mut buf = [0u8; STREAM_HASH_BUF_BYTES];
    let mut bytes: u64 = 0;
    loop {
        let n = file.read(&mut buf).map_err(|_| VerifyExportError::Unavailable {
            code: "E_VERIFY_EXPORT_UNREADABLE",
            message: "failed reading export snapshot bytes".to_string(),
        })?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        bytes = bytes.checked_add(n as u64).ok_or_else(|| VerifyExportError::Corrupt {
            code: "E_VERIFY_EXPORT_CORRUPT",
            message: "export snapshot size overflow".to_string(),
        })?;
    }
    let actual_sha = hex_encode(hasher.finalize().as_slice());

    if let Some(exp_len) = expected_bytes {
        if bytes != exp_len {
            return Err(VerifyExportError::Corrupt {
                code: "E_VERIFY_BYTE_COUNT_MISMATCH",
                message: format!(
                    "export snapshot byte count mismatch: expected {exp_len}, got {bytes}"
                ),
            });
        }
    }
    if actual_sha != expected_sha {
        return Err(VerifyExportError::Corrupt {
            code: "E_VERIFY_SHA256_MISMATCH",
            message: format!(
                "export snapshot SHA-256 mismatch: expected {expected_sha}, got {actual_sha}"
            ),
        });
    }

    // Open read-only via immutable URI (never creates -shm; safe in read-only directories).
    // On Linux, prefer `/proc/self/fd/{fd}` pinned to our already-hashed file descriptor to
    // close the hash-to-SQLite TOCTOU window, falling back to canonical path when unavailable.
    let canonical = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    #[cfg(target_os = "linux")]
    let sqlite_probe_path = {
        use std::os::unix::io::AsRawFd;
        let fd_path = PathBuf::from(format!("/proc/self/fd/{}", file.as_raw_fd()));
        if std::fs::File::open(&fd_path).is_ok() {
            fd_path
        } else {
            canonical.clone()
        }
    };
    #[cfg(not(target_os = "linux"))]
    let sqlite_probe_path = canonical.clone();
    let conn = Connection::open_with_flags(
        immutable_uri(&sqlite_probe_path),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY
            | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX
            | rusqlite::OpenFlags::SQLITE_OPEN_URI,
    )
    .map_err(|_| VerifyExportError::Corrupt {
        code: "E_VERIFY_SQLITE_OPEN",
        message: "export snapshot could not be opened as a SQLite database".to_string(),
    })?;
    conn.pragma_update(None, "query_only", "ON").map_err(|_| VerifyExportError::Corrupt {
        code: "E_VERIFY_SQLITE_CORRUPT",
        message: "export snapshot failed query_only setup".to_string(),
    })?;
    let integrity: String =
        conn.query_row("PRAGMA quick_check", [], |row| row.get(0)).map_err(|_| {
            VerifyExportError::Corrupt {
                code: "E_VERIFY_QUICK_CHECK",
                message: "export snapshot failed PRAGMA quick_check".to_string(),
            }
        })?;
    if integrity != "ok" {
        return Err(VerifyExportError::Corrupt {
            code: "E_VERIFY_QUICK_CHECK",
            message: format!("export snapshot PRAGMA quick_check reported: {integrity}"),
        });
    }
    let schema_version: u32 =
        conn.query_row("PRAGMA user_version", [], |row| row.get(0)).map_err(|_| {
            VerifyExportError::Corrupt {
                code: "E_VERIFY_SCHEMA_VERSION",
                message: "export snapshot failed PRAGMA user_version".to_string(),
            }
        })?;
    if schema_version == 0 {
        return Err(VerifyExportError::Corrupt {
            code: "E_VERIFY_SCHEMA_VERSION",
            message: "export snapshot has PRAGMA user_version == 0".to_string(),
        });
    }
    drop(conn);
    drop(file);

    // Post-verification TOCTOU check against pre-hash fingerprint.
    let post_meta = std::fs::symlink_metadata(path).map_err(|_| VerifyExportError::Corrupt {
        code: "E_VERIFY_TOCTOU_MISMATCH",
        message: "export snapshot disappeared during verification".to_string(),
    })?;
    if !post_meta.file_type().is_file() || FileFingerprint::from_metadata(&post_meta) != fp_before {
        return Err(VerifyExportError::Corrupt {
            code: "E_VERIFY_TOCTOU_MISMATCH",
            message: "export snapshot changed on disk during verification".to_string(),
        });
    }

    Ok(VerifyExportReport {
        path: path.to_path_buf(),
        sha256: actual_sha,
        bytes,
        schema_version,
        integrity,
    })
}

/// Offline CLI compaction (`fathomdb doctor compact`) under hardened `.lock`.
#[cfg(feature = "operator")]
pub fn compact_offline(
    path: impl Into<PathBuf>,
    max_pages: u32,
) -> Result<CompactReport, EngineOpenError> {
    let requested_path = path.into();
    let canonical_path = canonical_database_path(&requested_path)?;
    let meta = std::fs::symlink_metadata(&canonical_path).map_err(|_| EngineOpenError::Io {
        message: "compact requires an existing database file".to_string(),
    })?;
    if !meta.file_type().is_file() || meta.len() == 0 {
        return Err(EngineOpenError::Io {
            message: "compact requires a non-empty regular database file".to_string(),
        });
    }

    let pending_lock = acquire_lock_without_metadata_mutation(&canonical_path)?;

    // Validate all three sidecars are non-symlinks under `.lock`, and refuse non-empty -journal.
    for suffix in ["-journal", "-wal", "-shm"] {
        let sidecar = append_suffix(&canonical_path, suffix);
        match std::fs::symlink_metadata(&sidecar) {
            Ok(sm) => {
                if !sm.file_type().is_file() {
                    return Err(EngineOpenError::Io {
                        message: format!("database sidecar {suffix} must be a regular file"),
                    });
                }
                if suffix == "-journal" && sm.len() > 0 {
                    return Err(EngineOpenError::Io {
                        message: "non-empty rollback journal blocks offline compaction".to_string(),
                    });
                }
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => {
                return Err(EngineOpenError::Io {
                    message: format!("database sidecar {suffix} is not accessible"),
                });
            }
        }
    }

    // Refuse corrupt or short (< 32-byte) non-empty WAL before opening RW.
    let wal_header = classify_wal_sidecar(&canonical_path)?;
    let malformed_wal = matches!(wal_header, WalSidecarHeader::Malformed { .. });
    let wal_short_nonempty = match std::fs::symlink_metadata(append_suffix(&canonical_path, "-wal"))
    {
        Ok(sm) => sm.len() > 0 && sm.len() < 32,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => false,
        Err(_) => {
            return Err(EngineOpenError::Io {
                message: "database WAL sidecar is not accessible".to_string(),
            });
        }
    };
    if malformed_wal || wal_short_nonempty {
        return Err(EngineOpenError::Io {
            message: "malformed or truncated WAL blocks offline compaction; use recovery"
                .to_string(),
        });
    }

    configure_runtime_for_open().map_err(EngineOpenError::RuntimeConfiguration)?;
    register_sqlite_vec_extension();

    // Read-only schema & integrity preflight with ShmSnapshot restore on refusal.
    let shm = ShmSnapshot::capture(&canonical_path)?;
    let preflight_res = (|| -> Result<(), EngineOpenError> {
        let ro = Connection::open_with_flags(
            read_only_sqlite_uri(&canonical_path),
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY
                | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX
                | rusqlite::OpenFlags::SQLITE_OPEN_URI,
        )
        .map_err(|err| map_open_sqlite_error(err, OpenStage::WalReplay))?;
        ro.pragma_update(None, "query_only", "ON")
            .map_err(|err| map_open_sqlite_error(err, OpenStage::SchemaProbe))?;
        probe_database_header(&ro)?;
        probe_open_integrity(&ro)?;
        reject_legacy_shape(&ro)?;
        let seen: u32 = ro
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .map_err(|err| map_open_sqlite_error(err, OpenStage::SchemaProbe))?;
        if seen != SCHEMA_VERSION {
            return Err(EngineOpenError::IncompatibleSchemaVersion {
                seen,
                supported: SCHEMA_VERSION,
            });
        }
        Ok(())
    })();
    if let Err(err) = preflight_res {
        shm.restore()?;
        return Err(err);
    }

    // All preflights passed: initialize `.lock` and open hardened RW connection.
    let _lock = pending_lock.initialize()?;
    let conn = Connection::open_with_flags(
        sqlite_uri(&canonical_path, "mode=rw"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE
            | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX
            | rusqlite::OpenFlags::SQLITE_OPEN_URI,
    )
    .map_err(|err| map_open_sqlite_error(err, OpenStage::WalReplay))?;
    conn.busy_timeout(Duration::ZERO)
        .map_err(|err| map_open_sqlite_error(err, OpenStage::WalReplay))?;
    conn.pragma_update(None, "secure_delete", "ON")
        .map_err(|err| map_open_sqlite_error(err, OpenStage::WalReplay))?;
    conn.pragma_update(None, "synchronous", "FULL")
        .map_err(|err| map_open_sqlite_error(err, OpenStage::WalReplay))?;

    let (auto_vacuum_raw, page_count_before, freelist_before) =
        read_page_stats(&conn).map_err(|_| EngineOpenError::Io {
            message: "failed to read SQLite page statistics".to_string(),
        })?;
    let auto_vacuum_mode = auto_vacuum_mode_str(auto_vacuum_raw).to_string();

    let mut reclaimed_total: u64 = 0;
    if auto_vacuum_raw == 2 && max_pages > 0 && freelist_before > 0 {
        let mut remaining = max_pages;
        while remaining > 0 {
            let chunk = remaining.min(INCREMENTAL_VACUUM_CHUNK_PAGES);
            let (_, pc_before_chunk, fl_before_chunk) = read_page_stats(&conn).map_err(|_| {
                EngineOpenError::Io { message: "failed to read SQLite freelist count".to_string() }
            })?;
            if fl_before_chunk == 0 {
                break;
            }
            run_incremental_vacuum_chunk(&conn, chunk)
                .map_err(|err| map_open_sqlite_error(err, OpenStage::WalReplay))?;
            let (_, pc_after_chunk, fl_after_chunk) = read_page_stats(&conn).map_err(|_| {
                EngineOpenError::Io { message: "failed to read SQLite freelist count".to_string() }
            })?;
            let fl_progress = fl_before_chunk.saturating_sub(fl_after_chunk);
            let pages_freed = pc_before_chunk.saturating_sub(pc_after_chunk);
            reclaimed_total = reclaimed_total.saturating_add(pages_freed);
            if fl_progress == 0 && pages_freed == 0 {
                break;
            }
            remaining = remaining.saturating_sub(chunk);
        }
    }

    let (wal_busy, wal_log, wal_checkpointed) =
        run_wal_checkpoint_passive(&conn).map_err(|_| EngineOpenError::Io {
            message: "failed to run PRAGMA wal_checkpoint(PASSIVE)".to_string(),
        })?;
    let (_, page_count_after, freelist_after) =
        read_page_stats(&conn).map_err(|_| EngineOpenError::Io {
            message: "failed to read post-compaction SQLite page statistics".to_string(),
        })?;

    Ok(CompactReport {
        auto_vacuum_mode,
        page_count_before,
        page_count_after,
        freelist_before,
        freelist_after,
        pages_reclaimed: reclaimed_total,
        wal_busy,
        wal_log,
        wal_checkpointed,
    })
}
