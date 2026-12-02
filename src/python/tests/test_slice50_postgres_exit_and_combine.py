"""Slice 50 real-DB tests for Postgres + pgvector exit and multi-DB combine recipes (R34-04)."""

from __future__ import annotations

import hashlib
import json
import math
from pathlib import Path
import shutil
import sqlite3
import struct
import subprocess
from typing import Iterator

import pytest

from fathomdb import Engine, EngineConfig, ScopePolicy


REPO_ROOT = Path(__file__).resolve().parents[3]
FIXTURES_DIR = REPO_ROOT / "dev" / "fixtures"


class CombineError(ValueError):
    """Raised when a multi-DB combine invariant is violated."""


def _find_cli() -> str:
    candidates = [
        REPO_ROOT / "target" / "debug" / "fathomdb",
        REPO_ROOT / "target" / "release" / "fathomdb",
    ]
    for c in candidates:
        if c.is_file():
            return str(c)
    found = shutil.which("fathomdb")
    if found:
        return found
    pytest.skip("fathomdb CLI binary not built (target/{debug,release}/fathomdb)")


def _run_cli(cli: str, args: list[str]) -> dict:
    proc = subprocess.run([cli, *args], text=True, capture_output=True, check=False)
    if proc.returncode != 0:
        raise AssertionError(
            f"CLI {[cli, *args]} exited {proc.returncode}\nstdout:\n{proc.stdout}\nstderr:\n{proc.stderr}"
        )
    return json.loads(proc.stdout)


def verify_v2_manifest(export_dir: Path) -> dict:
    manifest_path = export_dir / "manifest.json"
    manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
    if manifest.get("format") != "fathomdb.logical-export/v2":
        raise CombineError(f"unsupported format: {manifest.get('format')}")
    for entry in manifest["files"]:
        shard = export_dir / entry["path"]
        if not shard.is_file():
            raise CombineError(f"missing shard: {entry['path']}")
        h = hashlib.sha256()
        total = 0
        with shard.open("rb") as fh:
            for chunk in iter(lambda: fh.read(65536), b""):
                h.update(chunk)
                total += len(chunk)
        if total != entry["byte_len"] or h.hexdigest() != entry["sha256"]:
            raise CombineError(f"manifest SHA-256/byte_len mismatch for {entry['path']}")
    return manifest


def stream_ndjson(path: Path) -> Iterator[dict]:
    with path.open("r", encoding="utf-8") as fh:
        for line in fh:
            if line.strip():
                yield json.loads(line)


def stream_pgvector_exit(export_dir: Path) -> tuple[list[str], int, int, int]:
    """Stream a verified logical-export/v2 directory into Postgres + pgvector DDL + counts."""
    manifest = verify_v2_manifest(export_dir)
    if not manifest.get("include_vectors"):
        raise CombineError("Postgres pgvector exit requires --include-vectors export")
    dim = int(manifest["vector_dimension"])
    ddl = [
        "CREATE EXTENSION IF NOT EXISTS vector;",
        f"CREATE TABLE IF NOT EXISTS fathom_vectors (vector_rowid BIGINT PRIMARY KEY, write_cursor BIGINT NOT NULL, kind TEXT NOT NULL, embedding vector({dim}) NOT NULL);",
    ]

    nodes = 0
    for row in stream_ndjson(export_dir / "canonical_nodes.ndjson"):
        assert isinstance(row["write_cursor"], int)
        assert isinstance(row["logical_id"], str)
        if row.get("properties") is not None:
            json.dumps(row["properties"])  # valid JSONB payload
        nodes += 1

    edges = 0
    for row in stream_ndjson(export_dir / "canonical_edges.ndjson"):
        assert isinstance(row["from_id"], str) and isinstance(row["to_id"], str)
        edges += 1

    vectors = 0
    frame_bytes = dim * 4
    fmt = f"<{dim}f"
    with (
        (export_dir / "vector_rows.ndjson").open("r", encoding="utf-8") as rows_fh,
        (export_dir / "vectors.f32.bin").open("rb") as bin_fh,
    ):
        for line in rows_fh:
            if not line.strip():
                continue
            meta = json.loads(line)
            raw = bin_fh.read(frame_bytes)
            if len(raw) != frame_bytes:
                raise CombineError("truncated vectors.f32.bin frame")
            vec = struct.unpack(fmt, raw)
            assert len(vec) == dim
            assert all(math.isfinite(x) for x in vec)
            pg_literal = "[" + ",".join(f"{x:.8g}" for x in vec) + "]"
            assert pg_literal.startswith("[") and pg_literal.endswith("]")
            assert isinstance(meta["write_cursor"], int)
            vectors += 1

    return ddl, nodes, edges, vectors


def combine_v2_archives(
    dir_a: Path,
    dir_b: Path,
    out_dir: Path,
    *,
    conflict_policy: str = "fail",
    rename_prefix: str = "b_",
    extra_erased_sources: set[str] | None = None,
) -> dict:
    """Stream two verified logical-export/v2 (include_vectors=false) directories into one."""
    if conflict_policy not in {"fail", "rename"}:
        raise CombineError(f"unsupported conflict_policy: {conflict_policy}")

    man_a = verify_v2_manifest(dir_a)
    man_b = verify_v2_manifest(dir_b)

    if man_a.get("include_vectors") or man_b.get("include_vectors"):
        raise CombineError("multi-DB combine requires include_vectors == false exports")
    if man_a.get("include_audit") or man_b.get("include_audit"):
        raise CombineError("multi-DB combine recipe expects include_audit == false exports")
    if man_a["physical_erasure_policy"] != man_b["physical_erasure_policy"]:
        raise CombineError(
            f"physical_erasure_policy mismatch: {man_a['physical_erasure_policy']} vs {man_b['physical_erasure_policy']}"
        )

    # Pass 1 (streaming): collect erased targets from completed dependency_closures,
    # max write_cursor in A, and active (scope, logical_id) / (scope, source_id) in A.
    erased_sources: set[str] = set(extra_erased_sources or ())
    erased_revisions: set[str] = set()
    for d in (dir_a, dir_b):
        for row in stream_ndjson(d / "dependency_closures.ndjson"):
            if row.get("phase") == "complete":
                if row.get("cause") == "source_erased" and row.get("root_kind") == "source_bucket":
                    erased_sources.add(row["root_value"])
                elif row.get("cause") == "purged" and row.get("root_kind") == "source_revision":
                    erased_revisions.add(row["root_value"])

    # Block erasure resurrection across both inputs (including source_versions).
    for label, d in (("A", dir_a), ("B", dir_b)):
        for table in ("canonical_nodes.ndjson", "canonical_edges.ndjson", "source_versions.ndjson"):
            for row in stream_ndjson(d / table):
                if row.get("source_id") in erased_sources or row.get("source_revision_id") in erased_revisions:
                    raise CombineError(
                        f"erasure resurrection blocked: archive {label} {table} contains erased target"
                    )
        for row in stream_ndjson(d / "source_links.ndjson"):
            if row.get("source_id") in erased_sources or row.get("source_revision_id") in erased_revisions:
                raise CombineError(
                    f"erasure resurrection blocked: archive {label} source_links references erased target"
                )

    max_cursor_a = 0
    for cursor_file in (
        "canonical_nodes.ndjson",
        "canonical_edges.ndjson",
        "operational_mutations.ndjson",
        "operational_state.ndjson",
        "artifact_revisions.ndjson",
        "commit_timestamps.ndjson",
        "non_canonical_terminal_cursors.ndjson",
    ):
        for row in stream_ndjson(dir_a / cursor_file):
            wc = row.get("write_cursor")
            if isinstance(wc, int) and wc > max_cursor_a:
                max_cursor_a = wc
            sup = row.get("superseded_at")
            if isinstance(sup, int) and sup > max_cursor_a:
                max_cursor_a = sup
    for row in stream_ndjson(dir_a / "dependency_closures.ndjson"):
        for k in ("admitted_write_boundary", "structural_proof_write_boundary"):
            val = row.get(k)
            if isinstance(val, int) and val > max_cursor_a:
                max_cursor_a = val

    a_node_logical_ids: set[tuple[str, str]] = set()
    a_edge_logical_ids: set[tuple[str, str]] = set()
    a_source_ids: set[tuple[str, str]] = set()
    for row in stream_ndjson(dir_a / "canonical_nodes.ndjson"):
        a_node_logical_ids.add((row["scope"], row["logical_id"]))
        a_source_ids.add((row["scope"], row["source_id"]))
    for row in stream_ndjson(dir_a / "canonical_edges.ndjson"):
        if row.get("logical_id"):
            a_edge_logical_ids.add((row["scope"], row["logical_id"]))
        a_source_ids.add((row["scope"], row["source_id"]))

    renamed_nodes_b: dict[tuple[str, str], str] = {}
    renamed_edges_b: dict[tuple[str, str], str] = {}
    renamed_sources_b: dict[tuple[str, str], str] = {}
    for row in stream_ndjson(dir_b / "canonical_nodes.ndjson"):
        lid_key = (row["scope"], row["logical_id"])
        sid_key = (row["scope"], row["source_id"])
        if lid_key in a_node_logical_ids:
            if conflict_policy == "fail":
                raise CombineError(f"logical_id collision on {lid_key}")
            renamed_nodes_b[lid_key] = f"{rename_prefix}{row['logical_id']}"
        if sid_key in a_source_ids:
            if conflict_policy == "fail":
                raise CombineError(f"source_id collision on {sid_key}")
            renamed_sources_b[sid_key] = f"{rename_prefix}{row['source_id']}"
    for row in stream_ndjson(dir_b / "canonical_edges.ndjson"):
        if row.get("logical_id"):
            elid_key = (row["scope"], row["logical_id"])
            if elid_key in a_edge_logical_ids:
                if conflict_policy == "fail":
                    raise CombineError(f"edge logical_id collision on {elid_key}")
                renamed_edges_b[elid_key] = f"{rename_prefix}{row['logical_id']}"
        sid_key = (row["scope"], row["source_id"])
        if sid_key in a_source_ids and sid_key not in renamed_sources_b:
            if conflict_policy == "fail":
                raise CombineError(f"edge source_id collision on {sid_key}")
            renamed_sources_b[sid_key] = f"{rename_prefix}{row['source_id']}"

    out_dir.mkdir(parents=True, exist_ok=False)

    def write_ndjson(filename: str, rows_iter: Iterator[dict]) -> dict:
        target = out_dir / filename
        h = hashlib.sha256()
        total_bytes = 0
        count = 0
        with target.open("wb") as fh:
            for row in rows_iter:
                line = (json.dumps(row, separators=(",", ":"), sort_keys=False) + "\n").encode("utf-8")
                fh.write(line)
                h.update(line)
                total_bytes += len(line)
                count += 1
        return {"path": filename, "byte_len": total_bytes, "sha256": h.hexdigest(), "row_count": count}

    def shift_cursor(val: int | None) -> int | None:
        return None if val is None else val + max_cursor_a

    def gen_nodes() -> Iterator[dict]:
        yield from stream_ndjson(dir_a / "canonical_nodes.ndjson")
        for row in stream_ndjson(dir_b / "canonical_nodes.ndjson"):
            row["write_cursor"] = shift_cursor(row["write_cursor"])
            row["superseded_at"] = shift_cursor(row.get("superseded_at"))
            lid_key = (row["scope"], row["logical_id"])
            sid_key = (row["scope"], row["source_id"])
            if lid_key in renamed_nodes_b:
                row["logical_id"] = renamed_nodes_b[lid_key]
            if sid_key in renamed_sources_b:
                row["source_id"] = renamed_sources_b[sid_key]
            yield row

    def gen_edges() -> Iterator[dict]:
        yield from stream_ndjson(dir_a / "canonical_edges.ndjson")
        for row in stream_ndjson(dir_b / "canonical_edges.ndjson"):
            row["write_cursor"] = shift_cursor(row["write_cursor"])
            row["superseded_at"] = shift_cursor(row.get("superseded_at"))
            scope = row["scope"]
            if (scope, row["from_id"]) in renamed_nodes_b:
                row["from_id"] = renamed_nodes_b[(scope, row["from_id"])]
            if (scope, row["to_id"]) in renamed_nodes_b:
                row["to_id"] = renamed_nodes_b[(scope, row["to_id"])]
            if (scope, row["source_id"]) in renamed_sources_b:
                row["source_id"] = renamed_sources_b[(scope, row["source_id"])]
            if row.get("logical_id") and (scope, row["logical_id"]) in renamed_edges_b:
                row["logical_id"] = renamed_edges_b[(scope, row["logical_id"])]
            yield row

    def gen_dedup(filename: str, key_fn, *, ignore_fields: tuple[str, ...] = ()) -> Iterator[dict]:
        seen: dict = {}
        for d in (dir_a, dir_b):
            for row in stream_ndjson(d / filename):
                k = key_fn(row)
                comparable = {fk: fv for fk, fv in row.items() if fk not in ignore_fields}
                if k in seen:
                    if seen[k] != comparable:
                        raise CombineError(f"conflicting catalog definition in {filename} for key {k!r}")
                    continue
                seen[k] = comparable
                yield row

    def gen_mutations() -> Iterator[dict]:
        next_id = 1
        for row in stream_ndjson(dir_a / "operational_mutations.ndjson"):
            row["id"] = next_id
            next_id += 1
            yield row
        for row in stream_ndjson(dir_b / "operational_mutations.ndjson"):
            row["id"] = next_id
            next_id += 1
            row["write_cursor"] = shift_cursor(row["write_cursor"])
            yield row

    def gen_op_state() -> Iterator[dict]:
        seen: set[tuple[str, str, str]] = set()
        for row in stream_ndjson(dir_a / "operational_state.ndjson"):
            seen.add((row["scope"], row["collection_name"], row["record_key"]))
            yield row
        for row in stream_ndjson(dir_b / "operational_state.ndjson"):
            k = (row["scope"], row["collection_name"], row["record_key"])
            if k in seen:
                raise CombineError(f"operational_state PK collision on {k!r}")
            row["write_cursor"] = shift_cursor(row["write_cursor"])
            yield row

    renamed_revs_b: dict[tuple[str, str], str] = {}

    def gen_artifact_revisions() -> Iterator[dict]:
        seen_revs: set[tuple[str, str]] = set()
        for row in stream_ndjson(dir_a / "artifact_revisions.ndjson"):
            seen_revs.add((row["scope"], row["revision_id"]))
            yield row
        for row in stream_ndjson(dir_b / "artifact_revisions.ndjson"):
            row["write_cursor"] = shift_cursor(row["write_cursor"])
            key = (row["scope"], row["revision_id"])
            if key in seen_revs:
                if conflict_policy == "fail":
                    raise CombineError(f"artifact_revisions PK collision on {key!r}")
                new_rev = f"{rename_prefix}{row['revision_id']}"
                renamed_revs_b[key] = new_rev
                row["revision_id"] = new_rev
            yield row

    def gen_source_versions() -> Iterator[dict]:
        seen_pk: set[tuple[str, str, str]] = set()
        seen_rev: set[tuple[str, str]] = set()
        for row in stream_ndjson(dir_a / "source_versions.ndjson"):
            seen_pk.add((row["scope"], row["source_id"], row["source_version_id"]))
            seen_rev.add((row["scope"], row["source_revision_id"]))
            yield row
        for row in stream_ndjson(dir_b / "source_versions.ndjson"):
            scope = row["scope"]
            if (scope, row["source_id"]) in renamed_sources_b:
                row["source_id"] = renamed_sources_b[(scope, row["source_id"])]
            if (scope, row["source_revision_id"]) in renamed_revs_b:
                row["source_revision_id"] = renamed_revs_b[(scope, row["source_revision_id"])]
            pk = (scope, row["source_id"], row["source_version_id"])
            rk = (scope, row["source_revision_id"])
            if pk in seen_pk or rk in seen_rev:
                raise CombineError(f"source_versions collision on {pk!r} / {rk!r}")
            yield row

    def gen_source_links() -> Iterator[dict]:
        seen: set[tuple[str, str]] = set()
        for row in stream_ndjson(dir_a / "source_links.ndjson"):
            seen.add((row["scope"], row["artifact_revision_id"]))
            yield row
        for row in stream_ndjson(dir_b / "source_links.ndjson"):
            scope = row["scope"]
            if (scope, row["source_id"]) in renamed_sources_b:
                row["source_id"] = renamed_sources_b[(scope, row["source_id"])]
            if (scope, row["artifact_revision_id"]) in renamed_revs_b:
                row["artifact_revision_id"] = renamed_revs_b[(scope, row["artifact_revision_id"])]
            if (scope, row["source_revision_id"]) in renamed_revs_b:
                row["source_revision_id"] = renamed_revs_b[(scope, row["source_revision_id"])]
            pk = (scope, row["artifact_revision_id"])
            if pk in seen:
                raise CombineError(f"source_links PK collision on {pk!r}")
            yield row

    def gen_source_dependencies() -> Iterator[dict]:
        seen_pk: set[tuple[str, str]] = set()
        seen_derived: set[tuple[str, str]] = set()
        for row in stream_ndjson(dir_a / "source_dependencies.ndjson"):
            seen_pk.add((row["scope"], row["dependency_id"]))
            seen_derived.add((row["scope"], row["derived_revision_id"]))
            yield row
        for row in stream_ndjson(dir_b / "source_dependencies.ndjson"):
            scope = row["scope"]
            if (scope, row["derived_revision_id"]) in renamed_revs_b:
                row["derived_revision_id"] = renamed_revs_b[(scope, row["derived_revision_id"])]
            pk = (scope, row["dependency_id"])
            dk = (scope, row["derived_revision_id"])
            if pk in seen_pk or dk in seen_derived:
                raise CombineError(f"source_dependencies collision on {pk!r} / {dk!r}")
            yield row

    def gen_commit_timestamps() -> Iterator[dict]:
        yield from stream_ndjson(dir_a / "commit_timestamps.ndjson")
        for row in stream_ndjson(dir_b / "commit_timestamps.ndjson"):
            row["write_cursor"] = shift_cursor(row["write_cursor"])
            yield row

    def gen_non_canonical_cursors() -> Iterator[dict]:
        yield from stream_ndjson(dir_a / "non_canonical_terminal_cursors.ndjson")
        for row in stream_ndjson(dir_b / "non_canonical_terminal_cursors.ndjson"):
            row["write_cursor"] = shift_cursor(row["write_cursor"])
            yield row

    max_closure_a = int(man_a["max_closure_sequence"])
    max_closure_combined = max_closure_a + int(man_b["max_closure_sequence"])

    def gen_closures() -> Iterator[dict]:
        yield from stream_ndjson(dir_a / "dependency_closures.ndjson")
        for row in stream_ndjson(dir_b / "dependency_closures.ndjson"):
            row["closure_sequence"] = int(row["closure_sequence"]) + max_closure_a
            row["admitted_write_boundary"] = shift_cursor(row["admitted_write_boundary"])
            row["structural_proof_write_boundary"] = shift_cursor(
                row.get("structural_proof_write_boundary")
            )
            yield row

    files = [
        write_ndjson("canonical_nodes.ndjson", gen_nodes()),
        write_ndjson("canonical_edges.ndjson", gen_edges()),
        write_ndjson(
            "operational_collections.ndjson",
            gen_dedup("operational_collections.ndjson", lambda r: r["name"], ignore_fields=("created_at",)),
        ),
        write_ndjson("operational_mutations.ndjson", gen_mutations()),
        write_ndjson("operational_state.ndjson", gen_op_state()),
        write_ndjson("artifact_revisions.ndjson", gen_artifact_revisions()),
        write_ndjson("source_versions.ndjson", gen_source_versions()),
        write_ndjson("source_links.ndjson", gen_source_links()),
        write_ndjson("source_dependencies.ndjson", gen_source_dependencies()),
        write_ndjson(
            "projection_registry.ndjson",
            gen_dedup("projection_registry.ndjson", lambda r: (r["entity_class"], r["name"])),
        ),
        write_ndjson(
            "vector_kinds.ndjson",
            gen_dedup("vector_kinds.ndjson", lambda r: r["kind"], ignore_fields=("created_at",)),
        ),
        write_ndjson("commit_timestamps.ndjson", gen_commit_timestamps()),
        write_ndjson("non_canonical_terminal_cursors.ndjson", gen_non_canonical_cursors()),
        write_ndjson("dependency_closures.ndjson", gen_closures()),
    ]

    combined_manifest = dict(man_a)
    combined_manifest["dependency_generation"] = max(
        int(man_a["dependency_generation"]), int(man_b["dependency_generation"])
    )
    combined_manifest["max_closure_sequence"] = max_closure_combined
    combined_manifest["files"] = files
    (out_dir / "manifest.json").write_text(
        json.dumps(combined_manifest, indent=2) + "\n", encoding="utf-8"
    )
    return combined_manifest


def test_postgres_pgvector_exit_streaming_from_real_v2_export(tmp_path: Path) -> None:
    cli = _find_cli()
    db = tmp_path / "v38-upgraded.sqlite"
    shutil.copy2(FIXTURES_DIR / "golden-0.8.31-schema38.sqlite", db)
    _run_cli(cli, ["migrate", "--backup-dir", str(tmp_path / "backups"), "--json", str(db)])

    export_dir = tmp_path / "pg-export-v2"
    _run_cli(cli, ["export", "--include-vectors", "--out", str(export_dir), "--json", str(db)])

    ddl, nodes, edges, vectors = stream_pgvector_exit(export_dir)
    assert any("vector(384)" in stmt for stmt in ddl)
    assert nodes >= 6, f"real-data precondition failed: nodes={nodes}"
    assert edges >= 1, f"real-data precondition failed: edges={edges}"
    assert vectors == 7, f"real-data precondition failed: vectors={vectors}"

    # Negative: 1-byte tamper in canonical_nodes.ndjson must fail manifest SHA-256 verification.
    nodes_file = export_dir / "canonical_nodes.ndjson"
    nodes_file.write_bytes(nodes_file.read_bytes() + b" ")
    with pytest.raises(CombineError, match="SHA-256"):
        stream_pgvector_exit(export_dir)


def test_multi_db_combine_disjoint_scopes_and_global_reindexing(tmp_path: Path) -> None:
    cli = _find_cli()
    db_a = tmp_path / "store-a.sqlite"
    db_b = tmp_path / "store-b.sqlite"

    for db_path, scope, prefix in ((db_a, "tenant-a", "a"), (db_b, "tenant-b", "b")):
        cfg = EngineConfig(scope_policy=ScopePolicy.single(scope))
        eng = Engine.open(str(db_path), use_default_embedder=False, config=cfg)
        try:
            eng.write(
                [
                    {
                        "admin_schema": {
                            "name": "audit_log",
                            "kind": "append_only_log",
                            "schema_json": '{"type":"object"}',
                            "retention_json": "{}",
                        }
                    },
                    {
                        "kind": "note",
                        "body": f"node {prefix}-1 in {scope}",
                        "source_id": f"src-{prefix}-1",
                        "logical_id": f"{prefix}-n1",
                    },
                    {
                        "kind": "note",
                        "body": f"node {prefix}-2 in {scope}",
                        "source_id": f"src-{prefix}-1",
                        "logical_id": f"{prefix}-n2",
                    },
                    {
                        "edge": {
                            "kind": "links",
                            "from": f"{prefix}-n1",
                            "to": f"{prefix}-n2",
                            "source_id": f"src-{prefix}-1",
                            "logical_id": f"{prefix}-e1",
                        }
                    },
                ]
            )
            eng.write(
                [
                    {
                        "op_store": {
                            "collection": "audit_log",
                            "record_key": f"k-{prefix}-1",
                            "body": json.dumps({"ok": True}),
                        }
                    }
                ]
            )
            eng.write(
                [
                    {
                        "op_store": {
                            "collection": "audit_log",
                            "record_key": f"k-{prefix}-2",
                            "body": json.dumps({"ok": True}),
                        }
                    }
                ]
            )
            eng.drain(timeout_s=5)
        finally:
            eng.close()

    exp_a = tmp_path / "exp-a"
    exp_b = tmp_path / "exp-b"
    _run_cli(cli, ["export", "--out", str(exp_a), "--json", str(db_a)])
    _run_cli(cli, ["export", "--out", str(exp_b), "--json", str(db_b)])

    combined_dir = tmp_path / "combined-v2"
    combine_v2_archives(exp_a, exp_b, combined_dir, conflict_policy="fail")

    combined_db = tmp_path / "combined.sqlite"
    _run_cli(cli, ["import", "--in", str(combined_dir), "--json", str(combined_db)])

    ci = _run_cli(cli, ["doctor", "check-integrity", "--full", "--json", str(combined_db)])
    for sec in ("physical", "logical", "semantic"):
        assert ci[sec]["status"] == "clean"
    dpi = _run_cli(cli, ["doctor", "data-plane-integrity", "--unbounded", "--json", str(combined_db)])
    assert dpi["status"] == "clean"
    assert dpi["report"]["findings"] == []

    # Verify both scopes and globally unique monotonic operational_mutations.id.
    conn = sqlite3.connect(f"{combined_db.as_uri()}?mode=ro", uri=True)
    try:
        scopes = {r[0] for r in conn.execute("SELECT DISTINCT scope FROM canonical_nodes").fetchall()}
        assert scopes == {"tenant-a", "tenant-b"}
        mut_ids = [r[0] for r in conn.execute("SELECT id FROM operational_mutations ORDER BY id ASC").fetchall()]
        assert mut_ids == [1, 2, 3, 4], f"expected global monotonic IDs [1,2,3,4], got {mut_ids}"
    finally:
        conn.close()


def test_multi_db_combine_conflict_fail_and_rename_updates_edges(tmp_path: Path) -> None:
    cli = _find_cli()
    db_a = tmp_path / "same-a.sqlite"
    db_b = tmp_path / "same-b.sqlite"

    for db_path, label in ((db_a, "from-a"), (db_b, "from-b")):
        eng = Engine.open(str(db_path), use_default_embedder=False)
        try:
            eng.write(
                [
                    {
                        "kind": "note",
                        "body": f"shared root {label}",
                        "source_id": "src-shared",
                        "logical_id": "shared-n1",
                    },
                    {
                        "kind": "note",
                        "body": f"shared child {label}",
                        "source_id": "src-shared",
                        "logical_id": "shared-n2",
                    },
                    {
                        "edge": {
                            "kind": "links",
                            "from": "shared-n1",
                            "to": "shared-n2",
                            "source_id": "src-shared",
                            "logical_id": "shared-e1",
                        }
                    },
                ]
            )
            eng.drain(timeout_s=5)
        finally:
            eng.close()

    exp_a = tmp_path / "exp-same-a"
    exp_b = tmp_path / "exp-same-b"
    _run_cli(cli, ["export", "--out", str(exp_a), "--json", str(db_a)])
    _run_cli(cli, ["export", "--out", str(exp_b), "--json", str(db_b)])

    # Negative: conflict_policy="fail" must refuse.
    with pytest.raises(CombineError, match="collision"):
        combine_v2_archives(exp_a, exp_b, tmp_path / "combined-fail", conflict_policy="fail")

    # Positive: conflict_policy="rename" rewrites colliding nodes AND referencing edges.
    combined_dir = tmp_path / "combined-rename"
    combine_v2_archives(exp_a, exp_b, combined_dir, conflict_policy="rename", rename_prefix="b_")
    combined_db = tmp_path / "combined-rename.sqlite"
    _run_cli(cli, ["import", "--in", str(combined_dir), "--json", str(combined_db)])

    ci = _run_cli(cli, ["doctor", "check-integrity", "--full", "--json", str(combined_db)])
    for sec in ("physical", "logical", "semantic"):
        assert ci[sec]["status"] == "clean"
    dpi = _run_cli(cli, ["doctor", "data-plane-integrity", "--unbounded", "--json", str(combined_db)])
    assert dpi["status"] == "clean"

    conn = sqlite3.connect(f"{combined_db.as_uri()}?mode=ro", uri=True)
    try:
        edge_pairs = set(
            conn.execute("SELECT from_id, to_id FROM canonical_edges WHERE superseded_at IS NULL").fetchall()
        )
        assert ("shared-n1", "shared-n2") in edge_pairs
        assert ("b_shared-n1", "b_shared-n2") in edge_pairs
    finally:
        conn.close()


def test_multi_db_combine_refuses_physical_erasure_policy_mismatch(tmp_path: Path) -> None:
    cli = _find_cli()
    db_a = tmp_path / "pol-a.sqlite"
    db_b = tmp_path / "pol-b.sqlite"
    for db_path in (db_a, db_b):
        eng = Engine.open(str(db_path), use_default_embedder=False)
        try:
            eng.write([{"kind": "note", "body": "policy test", "source_id": "src-p", "logical_id": "p1"}])
            eng.drain(timeout_s=5)
        finally:
            eng.close()

    exp_a = tmp_path / "exp-pol-a"
    exp_b = tmp_path / "exp-pol-b"
    _run_cli(cli, ["export", "--out", str(exp_a), "--json", str(db_a)])
    _run_cli(cli, ["export", "--out", str(exp_b), "--json", str(db_b)])

    # Flip physical_erasure_policy in archive B's manifest to simulate explicit_maintenance.
    man_b_path = exp_b / "manifest.json"
    man_b = json.loads(man_b_path.read_text(encoding="utf-8"))
    man_b["physical_erasure_policy"] = "explicit_maintenance"
    man_b_path.write_text(json.dumps(man_b, indent=2) + "\n", encoding="utf-8")

    with pytest.raises(CombineError, match="physical_erasure_policy mismatch"):
        combine_v2_archives(exp_a, exp_b, tmp_path / "combined-pol")


def test_multi_db_combine_blocks_completed_closure_erasure_resurrection(tmp_path: Path) -> None:
    cli = _find_cli()
    db_a = tmp_path / "erasure-a.sqlite"
    db_b = tmp_path / "erasure-b.sqlite"

    # Archive A: create a source + derived dependent (so affected_count > 0), then erase_source.
    root_body = "erased source root"
    root_hash = hashlib.sha256(root_body.encode("utf-8")).hexdigest()
    eng_a = Engine.open(str(db_a), use_default_embedder=False)
    try:
        eng_a.write(
            [
                {
                    "kind": "note",
                    "body": root_body,
                    "source_id": "src-gdpr-victim",
                    "logical_id": "victim-root",
                    "provenance": {
                        "schema_version": 1,
                        "role": "canonical",
                        "artifact_revision_id": "rev-victim-root",
                        "source_version_id": "ver-victim-1",
                    },
                },
            ]
        )
        eng_a.write(
            [
                {
                    "kind": "summary",
                    "body": "derived summary from victim",
                    "source_id": "src-gdpr-victim",
                    "logical_id": "derived-summary-1",
                    "provenance": {
                        "schema_version": 1,
                        "role": "derived",
                        "artifact_revision_id": "rev-derived-1",
                        "source_version_id": "ver-victim-1",
                        "source_revision_id": "rev-victim-root",
                        "source_locator": {"kind": "whole_body"},
                        "canonical_source_hash": {"algorithm": "sha256", "digest_hex": root_hash},
                    },
                },
            ]
        )
        eng_a.register_source_dependency(
            {
                "schema_version": 1,
                "dependency_id": "dep-victim-1",
                "source_revision_id": "rev-victim-root",
                "derived_revision_id": "rev-derived-1",
            }
        )
        eng_a.erase_source("src-gdpr-victim")
        eng_a.drain(timeout_s=5)
    finally:
        eng_a.close()

    # Archive B: still holds an active node for the erased source_id.
    eng_b = Engine.open(str(db_b), use_default_embedder=False)
    try:
        eng_b.write(
            [
                {
                    "kind": "note",
                    "body": "stale copy that must not resurrect",
                    "source_id": "src-gdpr-victim",
                    "logical_id": "stale-victim-copy",
                }
            ]
        )
        eng_b.drain(timeout_s=5)
    finally:
        eng_b.close()

    exp_a = tmp_path / "exp-erasure-a"
    exp_b = tmp_path / "exp-erasure-b"
    _run_cli(cli, ["export", "--out", str(exp_a), "--json", str(db_a)])
    _run_cli(cli, ["export", "--out", str(exp_b), "--json", str(db_b)])

    # Precondition: export-a MUST contain a real completed dependency closure for src-gdpr-victim.
    closures = list(stream_ndjson(exp_a / "dependency_closures.ndjson"))
    assert any(
        c.get("phase") == "complete"
        and c.get("cause") == "source_erased"
        and c.get("root_kind") == "source_bucket"
        and c.get("root_value") == "src-gdpr-victim"
        for c in closures
    ), f"precondition failed: expected completed source_erased closure in {closures}"

    with pytest.raises(CombineError, match="erasure resurrection blocked"):
        combine_v2_archives(exp_a, exp_b, tmp_path / "combined-resurrect")
