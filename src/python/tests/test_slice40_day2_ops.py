"""Slice 40 (DAY2-OPS / HITL-5): Python SDK tests for Engine.backup and Engine.compact."""

from __future__ import annotations

import hashlib
import os
from pathlib import Path

import pytest

import fathomdb
from fathomdb import BackupReport, CompactReport, Engine
from fathomdb.errors import EngineError


def _write_sample_nodes(engine: Engine, count: int, prefix: str = "node") -> None:
    batch = [
        {
            "kind": "node",
            "logical_id": f"{prefix}-{idx}",
            "body": f"payload-{idx} " + ("x" * 2048),
            "source_id": "test:slice40",
        }
        for idx in range(count)
    ]
    engine.write(batch)


def test_backup_creates_verified_snapshot_and_sha256_sidecar(tmp_path: Path) -> None:
    db_path = tmp_path / "live.sqlite"
    out_path = tmp_path / "backup.sqlite"

    engine = Engine.open(str(db_path))
    try:
        _write_sample_nodes(engine, 8)
        report = engine.backup(out_path)

        assert isinstance(report, BackupReport)
        assert Path(report.path).resolve() == out_path.resolve()
        assert report.bytes == out_path.stat().st_size
        assert report.bytes > 0
        assert report.schema_version >= 40

        expected_sha = hashlib.sha256(out_path.read_bytes()).hexdigest()
        assert report.sha256 == expected_sha

        sidecar = Path(f"{out_path}.sha256")
        assert sidecar.is_file()
        assert sidecar.read_text(encoding="utf-8").strip().startswith(expected_sha)
        assert not Path(f"{out_path}.part").exists()
        assert not Path(f"{out_path}.sha256.part").exists()
    finally:
        engine.close()

    # The snapshot opens cleanly and contains all committed rows.
    snap = Engine.open(str(out_path), create_if_missing=False)
    try:
        node = fathomdb.read.get(snap, "node-0")
        assert node is not None
        assert node.logical_id == "node-0"
    finally:
        snap.close()


def test_backup_refuses_existing_target_part_and_symlink(tmp_path: Path) -> None:
    db_path = tmp_path / "live.sqlite"
    engine = Engine.open(str(db_path))
    try:
        _write_sample_nodes(engine, 2)

        existing = tmp_path / "existing.sqlite"
        existing.write_bytes(b"preexisting")
        with pytest.raises(EngineError):
            engine.backup(existing)
        assert existing.read_bytes() == b"preexisting"

        with_part = tmp_path / "with_part.sqlite"
        part = Path(f"{with_part}.part")
        part.write_bytes(b"stale-part")
        with pytest.raises(EngineError):
            engine.backup(with_part)
        # Existing .part must not be clobbered or deleted on preflight failure.
        assert part.read_bytes() == b"stale-part"

        if hasattr(os, "symlink"):
            target = tmp_path / "real.sqlite"
            link = tmp_path / "link.sqlite"
            os.symlink(target, link)
            with pytest.raises(EngineError):
                engine.backup(link)
            assert link.is_symlink()
    finally:
        engine.close()


def test_compact_reclaims_freelist_pages_and_respects_max_pages(tmp_path: Path) -> None:
    db_path = tmp_path / "compact.sqlite"
    engine = Engine.open(str(db_path))
    try:
        _write_sample_nodes(engine, 40, prefix="churn")
        engine.erase_source("test:slice40")

        zero_report = engine.compact(max_pages=0)
        assert isinstance(zero_report, CompactReport)
        assert zero_report.auto_vacuum_mode == "incremental"
        assert zero_report.pages_reclaimed == 0

        report = engine.compact(max_pages=4096)
        assert isinstance(report, CompactReport)
        assert report.auto_vacuum_mode == "incremental"
        assert report.freelist_before >= report.freelist_after
        assert report.pages_reclaimed == report.page_count_before - report.page_count_after
        assert report.pages_reclaimed > 0

        with pytest.raises(ValueError):
            engine.compact(max_pages=-1)
        with pytest.raises(ValueError):
            engine.compact(max_pages=0x1_0000_0000)
        with pytest.raises(TypeError):
            engine.compact(max_pages=True)  # type: ignore[arg-type]
        with pytest.raises(TypeError):
            engine.compact(max_pages=1.5)  # type: ignore[arg-type]
        with pytest.raises(TypeError):
            engine.compact(max_pages="10")  # type: ignore[arg-type]
    finally:
        engine.close()


def test_backup_and_compact_reject_closed_engine(tmp_path: Path) -> None:
    db_path = tmp_path / "closed.sqlite"
    engine = Engine.open(str(db_path))
    engine.close()

    with pytest.raises(EngineError):
        engine.backup(tmp_path / "out.sqlite")
    with pytest.raises(EngineError):
        engine.compact()
