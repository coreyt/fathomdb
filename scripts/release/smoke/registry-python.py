"""Verify an exact installed wheel with a real store in two process phases."""

from contextlib import closing
import importlib.machinery
import importlib.metadata
import os
from pathlib import Path
import shutil
import sqlite3
import sys
import tempfile


def _find_golden_schema39_fixture() -> Path | None:
    resolved = Path(__file__).resolve()
    if len(resolved.parents) <= 3:
        return None
    candidate = resolved.parents[3] / "dev" / "fixtures" / "golden-0.8.32-schema39.sqlite"
    return candidate if candidate.is_file() else None


def _verify_day2_ops(engine, record_id: str, body: str) -> None:
    from fathomdb import Engine, read

    with tempfile.TemporaryDirectory(prefix="fathomdb-pypi-day2-") as tmp:
        tmp_dir = Path(tmp)
        backup_target = tmp_dir / "snapshot.sqlite"
        backup_report = engine.backup(backup_target)
        backup_path = Path(backup_report.path)
        sha_path = Path(f"{backup_report.path}.sha256")
        if not backup_path.is_file() or not sha_path.is_file():
            raise AssertionError("backup snapshot or .sha256 receipt missing")
        if len(backup_report.sha256) != 64 or backup_report.bytes <= 0:
            raise AssertionError(f"invalid BackupReport metadata: {backup_report}")
        if backup_report.schema_version != 40:
            raise AssertionError(f"expected backup schema_version=40, got {backup_report.schema_version}")
        receipt_digest = sha_path.read_text(encoding="utf-8").strip().split()[0]
        if receipt_digest != backup_report.sha256:
            raise AssertionError("backup .sha256 receipt digest mismatch")

        reopened = Engine.open(str(backup_path), use_default_embedder=False)
        try:
            snap_rec = read.get(reopened, record_id)
            if snap_rec is None or snap_rec.body != body:
                raise AssertionError("backup snapshot missing expected record")
        finally:
            reopened.close()

        compact_report = engine.compact(64)
        if compact_report.auto_vacuum_mode != "incremental":
            raise AssertionError(
                f"expected auto_vacuum_mode='incremental', got {compact_report.auto_vacuum_mode!r}"
            )
        if compact_report.page_count_after > compact_report.page_count_before:
            raise AssertionError(f"compact grew page count: {compact_report}")
        if compact_report.pages_reclaimed < 0:
            raise AssertionError(f"negative pages_reclaimed: {compact_report}")

        fixture = _find_golden_schema39_fixture()
        if fixture is not None:
            mig_dir = tmp_dir / "mig"
            bak_dir = tmp_dir / "mig-backups"
            mig_dir.mkdir()
            bak_dir.mkdir()
            mig_db = mig_dir / "schema39.sqlite"
            shutil.copy2(fixture, mig_db)
            migrated = Engine.open(
                str(mig_db),
                use_default_embedder=False,
                migrate=True,
                migrate_backup_dir=str(bak_dir),
            )
            try:
                report = migrated.open_report()
                if report.schema_version_before != 39 or report.schema_version_after != 40:
                    raise AssertionError(f"unexpected migrate open_report: {report}")
            finally:
                migrated.close()
            with closing(sqlite3.connect(mig_db)) as conn:
                user_version = conn.execute("PRAGMA user_version").fetchone()[0]
            if user_version != 40:
                raise AssertionError(f"expected migrated user_version=40, got {user_version}")
            receipts = list(bak_dir.glob("*.sha256"))
            if not receipts:
                raise AssertionError("migrate_backup_dir missing .sha256 backup receipt")


def main() -> None:
    """Check native identity, exact content, missing lookup, day-2 ops, and close."""
    expected, store, phase, *expected_native = sys.argv[1:]
    if phase not in {"write", "reopen"}:
        raise SystemExit("expected write or reopen phase")
    if phase == "reopen" and not Path(store).is_file():
        raise SystemExit("persisted store is missing")

    actual = importlib.metadata.version("fathomdb")
    if actual != expected:
        raise SystemExit(f"wheel version mismatch: expected={expected} resolved={actual}")
    from fathomdb import Engine, _fathomdb, read

    native = Path(_fathomdb.__file__).resolve()
    prefix = Path(sys.prefix).resolve()
    if not native.is_relative_to(prefix) or not any(
        native.name.endswith(suffix) for suffix in importlib.machinery.EXTENSION_SUFFIXES
    ):
        raise SystemExit(f"unexpected installed native module {native} for {prefix}")
    if expected_native and native != Path(expected_native[0]).resolve():
        raise SystemExit(f"loaded native module {native} differs from checked binary {expected_native[0]}")

    record_id = "registry-smoke:record"
    body = "registry Python persisted café"
    engine = Engine.open(store, use_default_embedder=False)
    try:
        if phase == "write":
            engine.write([{
                "kind": "doc", "body": body, "source_id": "smoke:pypi-wheel", "logical_id": record_id,
            }])
        found = read.get(engine, record_id)
        if found is None or found.body != body:
            raise AssertionError("persisted body is absent or wrong")
        if read.get(engine, "registry-smoke:missing") is not None:
            raise AssertionError("missing lookup resolved a record")
        if phase == "reopen":
            _verify_day2_ops(engine, record_id, body)
    finally:
        engine.close()
    print(f"wheel {phase}: pid={os.getpid()} exact body and missing record verified; native={native}")


if __name__ == "__main__":
    main()
