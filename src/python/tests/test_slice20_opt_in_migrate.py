"""0.8.34 Slice 20 (HITL-1) Python Engine.open(..., migrate=True, migrate_backup_dir=...) tests."""

from __future__ import annotations

import shutil
from pathlib import Path

import pytest

from fathomdb import Engine
from fathomdb.errors import (
    DatabaseLockedError,
    IncompatibleSchemaVersionError,
    StorageError,
)

GOLDEN_V37 = (
    Path(__file__).resolve().parents[3]
    / "dev"
    / "fixtures"
    / "golden-0.8.30-schema37.sqlite"
)
GOLDEN_V39 = (
    Path(__file__).resolve().parents[3]
    / "dev"
    / "fixtures"
    / "golden-0.8.32-schema39.sqlite"
)


def test_python_open_default_refuses_schema_39_and_opt_in_requires_backup_dir(
    tmp_path: Path,
) -> None:
    db = tmp_path / "golden39.sqlite"
    shutil.copy2(GOLDEN_V39, db)

    with pytest.raises(IncompatibleSchemaVersionError):
        Engine.open(str(db))

    with pytest.raises(StorageError):
        Engine.open(str(db), migrate=True)

    with pytest.raises(TypeError):
        Engine.open(str(db), migrate="yes")  # type: ignore[arg-type]


def test_python_open_opt_in_migrate_upgrades_39_to_40_and_populates_open_report(
    tmp_path: Path,
) -> None:
    db = tmp_path / "golden39_py.sqlite"
    shutil.copy2(GOLDEN_V39, db)
    backup_dir = tmp_path / "backups"

    eng = Engine.open(str(db), migrate=True, migrate_backup_dir=backup_dir)
    try:
        report = eng.open_report()
        assert report.schema_version_before == 39
        assert report.schema_version_after == 40
        assert len(report.migration_steps) == 1
        assert report.migration_steps[0].step_id == 40
    finally:
        eng.close()

    assert len(list(backup_dir.iterdir())) == 2

    reopened = Engine.open(str(db), migrate=True, migrate_backup_dir=backup_dir)
    try:
        report2 = reopened.open_report()
        assert report2.schema_version_before == 40
        assert report2.schema_version_after == 40
        assert len(report2.migration_steps) == 0
    finally:
        reopened.close()
    assert len(list(backup_dir.iterdir())) == 2


def test_python_open_opt_in_migrate_upgrades_37_to_40_multi_hop(
    tmp_path: Path,
) -> None:
    db = tmp_path / "golden37_py.sqlite"
    shutil.copy2(GOLDEN_V37, db)
    backup_dir = tmp_path / "backups"

    eng = Engine.open(str(db), migrate=True, migrate_backup_dir=backup_dir)
    try:
        report = eng.open_report()
        assert report.schema_version_before == 37
        assert report.schema_version_after == 40
        assert [s.step_id for s in report.migration_steps] == [38, 39, 40]
    finally:
        eng.close()

    assert len(list(backup_dir.iterdir())) == 2

    reopened = Engine.open(str(db))
    try:
        report2 = reopened.open_report()
        assert report2.schema_version_before == 40
        assert report2.schema_version_after == 40
    finally:
        reopened.close()


def test_python_open_opt_in_migrate_negative_guards(tmp_path: Path) -> None:
    db = tmp_path / "golden39_neg.sqlite"
    shutil.copy2(GOLDEN_V39, db)

    # Empty backup dir fails closed.
    with pytest.raises(StorageError):
        Engine.open(str(db), migrate=True, migrate_backup_dir="")

    # Parent-dir collision fails closed on both Schema 39 and fresh DB.
    with pytest.raises(StorageError):
        Engine.open(str(db), migrate=True, migrate_backup_dir=tmp_path)
    fresh = tmp_path / "fresh_collision.sqlite"
    with pytest.raises(StorageError):
        Engine.open(str(fresh), migrate=True, migrate_backup_dir=tmp_path)
    assert not fresh.exists()

    # Live locked DB fails with DatabaseLockedError.
    live_db = tmp_path / "live40.sqlite"
    backup_dir = tmp_path / "backups"
    live = Engine.open(str(live_db))
    try:
        with pytest.raises(DatabaseLockedError):
            Engine.open(str(live_db), migrate=True, migrate_backup_dir=backup_dir)
    finally:
        live.close()
