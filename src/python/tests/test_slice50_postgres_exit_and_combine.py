"""Slice 50 real-DB tests for Postgres + pgvector exit and multi-DB combine recipes (R34-04)."""

from __future__ import annotations

import hashlib
import json
import math
import os
from pathlib import Path
import shutil
import socket
import sqlite3
import struct
import subprocess
import sys
import tempfile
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
    raise AssertionError("fathomdb CLI binary not built (target/{debug,release}/fathomdb)")


def _find_inspector() -> str | None:
    if sys.platform != "linux":
        return None
    for candidate in (
        REPO_ROOT / "target" / "debug" / "fathomdb-inspector",
        REPO_ROOT / "target" / "release" / "fathomdb-inspector",
    ):
        if candidate.is_file():
            return str(candidate)
    return shutil.which("fathomdb-inspector")


def _assert_inspector_admits(db_path: Path) -> None:
    """Verify fathomdb-inspector preflight/session-worker admits the combined store on Linux."""
    inspector = _find_inspector()
    if inspector is None:
        if sys.platform == "linux":
            raise AssertionError(
                "fathomdb-inspector binary not found; build with `cargo build -p fathomdb-inspector`"
            )
        return
    # Read build identity from `fathomdb-inspector --build-description`.
    desc = json.loads(
        subprocess.check_output([inspector, "--build-description"], text=True)
    )
    build_id = desc["build"]

    # Ensure the .lock sidecar exists as Engine::open leaves it.
    lock_path = Path(f"{db_path}.lock")
    if not lock_path.exists():
        lock_path.write_bytes(b"")

    with tempfile.TemporaryDirectory(prefix="fathomdb-inspector-admit-") as scratch_str:
        scratch = Path(scratch_str)
        work = scratch / "work"
        view = scratch / "view"
        work.mkdir()
        view.mkdir()
        parent_sock, child_sock = socket.socketpair(socket.AF_UNIX, socket.SOCK_STREAM)
        parent_sock.settimeout(15.0)
        child_fd = child_sock.fileno()

        def _dup_to_fd3() -> None:
            if child_fd != 3:
                os.dup2(child_fd, 3)
            os.set_inheritable(3, True)
            os.closerange(4, 1024)

        env = {
            "TMPDIR": str(work),
            "XDG_CACHE_HOME": str(view),
            "LANG": "C.UTF-8",
            "LC_ALL": "C.UTF-8",
            "FATHOMDB_EMBED_DEVICE": "cpu",
            "RAYON_NUM_THREADS": "1",
        }
        proc = subprocess.Popen(
            [inspector, "--session-worker"],
            stdin=subprocess.DEVNULL,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.PIPE,
            env=env,
            close_fds=False,
            preexec_fn=_dup_to_fd3,
        )
        child_sock.close()
        try:
            req_bytes = json.dumps(
                {
                    "build": build_id,
                    "protocol": 1,
                    "path": str(db_path.resolve()),
                    "policy": {
                        "no_show_inactive": False,
                        "show_erased": False,
                        "show_payloads": False,
                    },
                    "model_cache": None,
                    "model_view": str(view),
                }
            ).encode("utf-8")
            parent_sock.sendall(struct.pack(">I", len(req_bytes)) + req_bytes)
            hdr = b""
            while len(hdr) < 4:
                chunk = parent_sock.recv(4 - len(hdr))
                if not chunk:
                    raise AssertionError(
                        f"fathomdb-inspector worker closed before header; stderr={proc.stderr.read().decode() if proc.stderr else ''}"
                    )
                hdr += chunk
            size = struct.unpack(">I", hdr)[0]
            body = b""
            while len(body) < size:
                chunk = parent_sock.recv(size - len(body))
                if not chunk:
                    raise AssertionError("fathomdb-inspector worker truncated response frame")
                body += chunk
            payload = json.loads(body.decode("utf-8"))
            assert payload.get("status") == "complete", (
                f"fathomdb-inspector rejected {db_path}: {payload}"
            )
        finally:
            parent_sock.close()
            proc.terminate()
            try:
                proc.wait(timeout=5)
            except subprocess.TimeoutExpired:
                proc.kill()
                proc.wait(timeout=5)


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


def _normalize_properties_json(raw: object) -> str | None:
    if raw is None:
        return None
    if isinstance(raw, str):
        return json.dumps(json.loads(raw))
    return json.dumps(raw)


def stream_pgvector_exit(export_dir: Path) -> tuple[list[str], list[tuple], list[tuple], list[tuple]]:
    """Stream a verified logical-export/v2 directory into Postgres + pgvector DDL and row tuples."""
    manifest = verify_v2_manifest(export_dir)
    if not manifest.get("include_vectors"):
        raise CombineError("Postgres pgvector exit requires --include-vectors export")
    dim = int(manifest["vector_dimension"])
    ddl = [
        "CREATE EXTENSION IF NOT EXISTS vector;",
        (
            "CREATE TABLE IF NOT EXISTS fathom_nodes ("
            "write_cursor BIGINT PRIMARY KEY, scope TEXT NOT NULL, logical_id TEXT, "
            "source_id TEXT, kind TEXT NOT NULL, state TEXT NOT NULL, "
            "body TEXT NOT NULL, properties JSONB, superseded_at BIGINT);"
        ),
        (
            "CREATE TABLE IF NOT EXISTS fathom_edges ("
            "write_cursor BIGINT PRIMARY KEY, scope TEXT NOT NULL, logical_id TEXT, "
            "source_id TEXT, kind TEXT NOT NULL, from_id TEXT NOT NULL, "
            "to_id TEXT NOT NULL, body TEXT, properties JSONB, superseded_at BIGINT);"
        ),
        (
            f"CREATE TABLE IF NOT EXISTS fathom_vectors ("
            f"vector_rowid BIGINT PRIMARY KEY, write_cursor BIGINT NOT NULL, "
            f"kind TEXT NOT NULL, embedding vector({dim}) NOT NULL);"
        ),
    ]

    node_rows: list[tuple] = []
    for row in stream_ndjson(export_dir / "canonical_nodes.ndjson"):
        assert isinstance(row["write_cursor"], int)
        assert row["logical_id"] is None or isinstance(row["logical_id"], str)
        assert row.get("source_id") is None or isinstance(row["source_id"], str)
        props_json = _normalize_properties_json(row.get("properties"))
        node_rows.append(
            (
                row["write_cursor"],
                row["scope"],
                row["logical_id"],
                row.get("source_id"),
                row["kind"],
                row["state"],
                row["body"],
                props_json,
                row.get("superseded_at"),
            )
        )

    edge_rows: list[tuple] = []
    for row in stream_ndjson(export_dir / "canonical_edges.ndjson"):
        assert isinstance(row["from_id"], str) and isinstance(row["to_id"], str)
        assert row.get("logical_id") is None or isinstance(row["logical_id"], str)
        assert row.get("source_id") is None or isinstance(row["source_id"], str)
        props_json = _normalize_properties_json(row.get("properties"))
        edge_rows.append(
            (
                row["write_cursor"],
                row["scope"],
                row.get("logical_id"),
                row.get("source_id"),
                row["kind"],
                row["from_id"],
                row["to_id"],
                row.get("body"),
                props_json,
                row.get("superseded_at"),
            )
        )

    vector_rows: list[tuple] = []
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
            # Lossless IEEE-754 float32 formatting (:.9g) verified via float32 round-trip.
            formatted = [f"{x:.9g}" for x in vec]
            for orig, s in zip(vec, formatted):
                rt = struct.unpack("<f", struct.pack("<f", float(s)))[0]
                assert rt == orig, f"float32 round-trip precision loss: {orig} -> {s} -> {rt}"
            pg_literal = "[" + ",".join(formatted) + "]"
            assert isinstance(meta["write_cursor"], int)
            vector_rows.append((meta["rowid"], meta["write_cursor"], meta["kind"], pg_literal))

    return ddl, node_rows, edge_rows, vector_rows


def combine_v2_archives(
    dir_a: Path,
    dir_b: Path,
    out_dir: Path,
    *,
    conflict_policy: str = "fail",
    rename_prefix: str = "b_",
    extra_erased_sources: set[tuple[str, str]] | set[str] | None = None,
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
    if man_a["source_schema_version"] != man_b["source_schema_version"]:
        raise CombineError(
            f"source_schema_version mismatch: {man_a['source_schema_version']} vs {man_b['source_schema_version']}"
        )
    if man_a["physical_erasure_policy"] != man_b["physical_erasure_policy"]:
        raise CombineError(
            f"physical_erasure_policy mismatch: {man_a['physical_erasure_policy']} vs {man_b['physical_erasure_policy']}"
        )
    emb_a = man_a.get("embedder_identity")
    emb_b = man_b.get("embedder_identity")
    if emb_a is not None and emb_b is not None and emb_a != emb_b:
        raise CombineError(f"embedder_identity mismatch: {emb_a} vs {emb_b}")

    # Pass 1 (streaming): collect scoped erased targets from completed dependency_closures
    # plus operator-supplied denylist (supports (scope, source_id) or global source_id).
    erased_scoped_sources: set[tuple[str, str]] = set()
    erased_global_sources: set[str] = set()
    for item in extra_erased_sources or ():
        if isinstance(item, tuple):
            erased_scoped_sources.add(item)
        else:
            erased_global_sources.add(item)
    erased_scoped_revisions: set[tuple[str, str]] = set()
    for d in (dir_a, dir_b):
        for row in stream_ndjson(d / "dependency_closures.ndjson"):
            if row.get("phase") == "complete":
                scope = row.get("scope", "")
                if row.get("cause") == "source_erased" and row.get("root_kind") == "source_bucket":
                    erased_scoped_sources.add((scope, row["root_value"]))
                elif row.get("cause") == "purged" and row.get("root_kind") == "source_revision":
                    erased_scoped_revisions.add((scope, row["root_value"]))

    def _is_erased_source(scope: str, source_id: str | None) -> bool:
        if source_id is None:
            return False
        return (scope, source_id) in erased_scoped_sources or source_id in erased_global_sources

    # Block erasure resurrection across both inputs (scoped to (scope, value)).
    for label, d in (("A", dir_a), ("B", dir_b)):
        for table in ("canonical_nodes.ndjson", "canonical_edges.ndjson", "source_versions.ndjson"):
            for row in stream_ndjson(d / table):
                scope = row.get("scope", "")
                if _is_erased_source(scope, row.get("source_id")) or (
                    (scope, row.get("source_revision_id")) in erased_scoped_revisions
                ):
                    raise CombineError(
                        f"erasure resurrection blocked: archive {label} {table} contains erased target in scope={scope!r}"
                    )
        for row in stream_ndjson(d / "source_links.ndjson"):
            scope = row.get("scope", "")
            if _is_erased_source(scope, row.get("source_id")) or (
                (scope, row.get("source_revision_id")) in erased_scoped_revisions
            ):
                raise CombineError(
                    f"erasure resurrection blocked: archive {label} source_links references erased target in scope={scope!r}"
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

    # Collect active-only (superseded_at is None) IDs in A and all existing IDs in A & B
    # so secondary rename collisions are caught fail-closed.
    a_active_node_lids: set[tuple[str, str]] = set()
    a_active_edge_lids: set[tuple[str, str]] = set()
    a_source_ids: set[tuple[str, str]] = set()
    all_node_lids: set[tuple[str, str]] = set()
    all_edge_lids: set[tuple[str, str]] = set()
    all_source_ids: set[tuple[str, str]] = set()

    for d, is_a in ((dir_a, True), (dir_b, False)):
        for row in stream_ndjson(d / "canonical_nodes.ndjson"):
            scope = row["scope"]
            lid = row.get("logical_id")
            sid = row["source_id"]
            if lid is not None:
                all_node_lids.add((scope, lid))
                if is_a and row.get("superseded_at") is None:
                    a_active_node_lids.add((scope, lid))
            all_source_ids.add((scope, sid))
            if is_a and row.get("superseded_at") is None:
                a_source_ids.add((scope, sid))
        for row in stream_ndjson(d / "canonical_edges.ndjson"):
            scope = row["scope"]
            lid = row.get("logical_id")
            sid = row["source_id"]
            if lid is not None:
                all_edge_lids.add((scope, lid))
                if is_a and row.get("superseded_at") is None:
                    a_active_edge_lids.add((scope, lid))
            all_source_ids.add((scope, sid))
            if is_a and row.get("superseded_at") is None:
                a_source_ids.add((scope, sid))

    renamed_nodes_b: dict[tuple[str, str], str] = {}
    renamed_edges_b: dict[tuple[str, str], str] = {}
    renamed_sources_b: dict[tuple[str, str], str] = {}

    def _assign_rename(
        mapping: dict[tuple[str, str], str],
        existing_all: set[tuple[str, str]],
        key: tuple[str, str],
        kind_label: str,
    ) -> None:
        if key in mapping:
            return
        candidate = f"{rename_prefix}{key[1]}"
        if (key[0], candidate) in existing_all:
            raise CombineError(
                f"secondary rename collision for {kind_label}: {(key[0], candidate)!r} already exists"
            )
        mapping[key] = candidate
        existing_all.add((key[0], candidate))

    for row in stream_ndjson(dir_b / "canonical_nodes.ndjson"):
        if row.get("superseded_at") is not None:
            continue
        scope = row["scope"]
        lid = row.get("logical_id")
        if lid is not None and (scope, lid) in a_active_node_lids:
            if conflict_policy == "fail":
                raise CombineError(f"logical_id collision on {(scope, lid)}")
            _assign_rename(renamed_nodes_b, all_node_lids, (scope, lid), "node logical_id")
        sid_key = (scope, row["source_id"])
        if sid_key in a_source_ids:
            if conflict_policy == "fail":
                raise CombineError(f"source_id collision on {sid_key}")
            _assign_rename(renamed_sources_b, all_source_ids, sid_key, "source_id")

    for row in stream_ndjson(dir_b / "canonical_edges.ndjson"):
        if row.get("superseded_at") is not None:
            continue
        scope = row["scope"]
        lid = row.get("logical_id")
        if lid is not None and (scope, lid) in a_active_edge_lids:
            if conflict_policy == "fail":
                raise CombineError(f"edge logical_id collision on {(scope, lid)}")
            _assign_rename(renamed_edges_b, all_edge_lids, (scope, lid), "edge logical_id")
        sid_key = (scope, row["source_id"])
        if sid_key in a_source_ids:
            if conflict_policy == "fail":
                raise CombineError(f"edge source_id collision on {sid_key}")
            _assign_rename(renamed_sources_b, all_source_ids, sid_key, "source_id")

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
            scope = row["scope"]
            lid = row.get("logical_id")
            if lid is not None and (scope, lid) in renamed_nodes_b:
                row["logical_id"] = renamed_nodes_b[(scope, lid)]
            sid_key = (scope, row["source_id"])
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
            lid = row.get("logical_id")
            if lid is not None and (scope, lid) in renamed_edges_b:
                row["logical_id"] = renamed_edges_b[(scope, lid)]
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
    all_revs: set[tuple[str, str]] = set()
    for d in (dir_a, dir_b):
        for row in stream_ndjson(d / "artifact_revisions.ndjson"):
            all_revs.add((row["scope"], row["revision_id"]))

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
                _assign_rename(renamed_revs_b, all_revs, key, "artifact revision_id")
                row["revision_id"] = renamed_revs_b[key]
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
            scope = row.get("scope", "")
            row["closure_sequence"] = int(row["closure_sequence"]) + max_closure_a
            row["admitted_write_boundary"] = shift_cursor(row["admitted_write_boundary"])
            row["structural_proof_write_boundary"] = shift_cursor(
                row.get("structural_proof_write_boundary")
            )
            if row.get("root_kind") == "source_bucket" and (scope, row["root_value"]) in renamed_sources_b:
                row["root_value"] = renamed_sources_b[(scope, row["root_value"])]
            elif row.get("root_kind") == "source_revision" and (scope, row["root_value"]) in renamed_revs_b:
                row["root_value"] = renamed_revs_b[(scope, row["root_value"])]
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

    # Add an anonymous node (logical_id = None) with typed properties and an anonymous edge
    # to prove NULL logical_id and non-double-encoded JSONB properties handling.
    eng = Engine.open(str(db), use_default_embedder=False)
    try:
        eng.write(
            [
                {
                    "kind": "anon_note",
                    "body": "anonymous node without logical_id",
                    "source_id": "src-anon",
                    "properties": {"priority": 1, "verified": True, "tag": "exit"},
                },
                {
                    "edge": {
                        "kind": "links",
                        "from": "req:1",
                        "to": "ver:1",
                        "source_id": "src-anon",
                    }
                },
            ]
        )
        eng.drain(timeout_s=5)
    finally:
        eng.close()

    # Also verify nullable source_id (migrated pre-provenance legacy rows) round-trips cleanly.
    conn = sqlite3.connect(db)
    try:
        conn.execute("UPDATE canonical_nodes SET source_id = NULL WHERE kind = 'anon_note'")
        conn.commit()
    finally:
        conn.close()

    export_dir = tmp_path / "pg-export-v2"
    _run_cli(cli, ["export", "--include-vectors", "--out", str(export_dir), "--json", str(db)])

    ddl, node_rows, edge_rows, vector_rows = stream_pgvector_exit(export_dir)
    assert len(ddl) == 4
    assert any("CREATE TABLE IF NOT EXISTS fathom_nodes" in stmt and "logical_id TEXT," in stmt and "source_id TEXT," in stmt for stmt in ddl)
    assert any("CREATE TABLE IF NOT EXISTS fathom_edges" in stmt and "logical_id TEXT," in stmt and "source_id TEXT," in stmt for stmt in ddl)
    assert any("vector(384)" in stmt for stmt in ddl)
    assert len(node_rows) >= 7, f"real-data precondition failed: nodes={len(node_rows)}"
    assert any(r[2] is None for r in node_rows), "expected anonymous node (logical_id=None)"
    assert any(r[3] is None for r in node_rows), "expected nullable source_id=None node"
    anon_props = [r[7] for r in node_rows if r[4] == "anon_note"]
    assert len(anon_props) == 1 and isinstance(anon_props[0], str)
    assert json.loads(anon_props[0]) == {"priority": 1, "verified": True, "tag": "exit"}
    assert len(edge_rows) >= 2, f"real-data precondition failed: edges={len(edge_rows)}"
    assert any(r[2] is None for r in edge_rows), "expected anonymous edge (logical_id=None)"
    assert len(vector_rows) == 7, f"real-data precondition failed: vectors={len(vector_rows)}"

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
                        "admin_schema": {
                            "name": "checkpoints",
                            "kind": "latest_state",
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
            eng.write(
                [
                    {
                        "op_store": {
                            "collection": "checkpoints",
                            "record_key": f"ckpt-{prefix}",
                            "body": json.dumps({"step": 1}),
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

    # Verify both scopes, global monotonic operational_mutations.id, operational_state, and commit_timestamps.
    conn = sqlite3.connect(f"{combined_db.as_uri()}?mode=ro", uri=True)
    try:
        scopes = {r[0] for r in conn.execute("SELECT DISTINCT scope FROM canonical_nodes").fetchall()}
        assert scopes == {"tenant-a", "tenant-b"}
        mut_ids = [r[0] for r in conn.execute("SELECT id FROM operational_mutations ORDER BY id ASC").fetchall()]
        assert mut_ids == [1, 2, 3, 4], f"expected global monotonic IDs [1,2,3,4], got {mut_ids}"
        op_state_keys = {
            (r[0], r[1], r[2])
            for r in conn.execute("SELECT scope, collection_name, record_key FROM operational_state").fetchall()
        }
        assert ("tenant-a", "checkpoints", "ckpt-a") in op_state_keys
        assert ("tenant-b", "checkpoints", "ckpt-b") in op_state_keys
        ct_count = conn.execute("SELECT count(*) FROM _fathomdb_commit_timestamps").fetchone()[0]
        assert ct_count > 0, "expected merged _fathomdb_commit_timestamps rows"
    finally:
        conn.close()

    # Verify fathomdb-inspector preflight/session-worker admits the combined store.
    _assert_inspector_admits(combined_db)


def test_multi_db_combine_conflict_fail_rename_secondary_collision_and_anonymous(tmp_path: Path) -> None:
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
                        "kind": "note",
                        "body": f"anonymous note {label}",
                        "source_id": "src-shared",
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
                    {
                        "edge": {
                            "kind": "links",
                            "from": "shared-n2",
                            "to": "shared-n1",
                            "source_id": "src-shared",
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

    # Negative 1: conflict_policy="fail" must refuse colliding named IDs.
    with pytest.raises(CombineError, match="collision"):
        combine_v2_archives(exp_a, exp_b, tmp_path / "combined-fail", conflict_policy="fail")

    # Negative 2: secondary rename collision (empty rename_prefix collides with existing ID).
    with pytest.raises(CombineError, match="secondary rename collision"):
        combine_v2_archives(
            exp_a, exp_b, tmp_path / "combined-sec-fail", conflict_policy="rename", rename_prefix=""
        )

    # Positive: conflict_policy="rename" rewrites colliding nodes/edges while preserving anonymous rows.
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
        anon_nodes = conn.execute("SELECT count(*) FROM canonical_nodes WHERE logical_id IS NULL").fetchone()[0]
        assert anon_nodes == 2, f"expected 2 anonymous nodes preserved, got {anon_nodes}"
    finally:
        conn.close()

    _assert_inspector_admits(combined_db)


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

    man_b_path = exp_b / "manifest.json"
    man_b = json.loads(man_b_path.read_text(encoding="utf-8"))
    man_b["physical_erasure_policy"] = "explicit_maintenance"
    man_b_path.write_text(json.dumps(man_b, indent=2) + "\n", encoding="utf-8")

    with pytest.raises(CombineError, match="physical_erasure_policy mismatch"):
        combine_v2_archives(exp_a, exp_b, tmp_path / "combined-pol")


def test_multi_db_combine_blocks_completed_closure_erasure_resurrection_and_scopes_isolation(
    tmp_path: Path,
) -> None:
    cli = _find_cli()
    db_a = tmp_path / "erasure-a.sqlite"
    db_b_same_scope = tmp_path / "erasure-b-same.sqlite"
    db_b_other_scope = tmp_path / "erasure-b-other.sqlite"

    # Archive A (scope "tenant-a"): create source + derived dependent (affected_count > 0), then erase_source.
    root_body = "erased source root"
    root_hash = hashlib.sha256(root_body.encode("utf-8")).hexdigest()
    eng_a = Engine.open(
        str(db_a), use_default_embedder=False, config=EngineConfig(scope_policy=ScopePolicy.single("tenant-a"))
    )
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

    # Archive B1 (same scope "tenant-a"): stale copy of erased source_id -> MUST be blocked.
    eng_b1 = Engine.open(
        str(db_b_same_scope),
        use_default_embedder=False,
        config=EngineConfig(scope_policy=ScopePolicy.single("tenant-a")),
    )
    try:
        eng_b1.write(
            [
                {
                    "kind": "note",
                    "body": "stale copy that must not resurrect",
                    "source_id": "src-gdpr-victim",
                    "logical_id": "stale-victim-copy",
                }
            ]
        )
        eng_b1.drain(timeout_s=5)
    finally:
        eng_b1.close()

    # Archive B2 (unrelated scope "tenant-b"): same source_id string in a different tenant -> MUST NOT be falsely blocked.
    eng_b2 = Engine.open(
        str(db_b_other_scope),
        use_default_embedder=False,
        config=EngineConfig(scope_policy=ScopePolicy.single("tenant-b")),
    )
    try:
        eng_b2.write(
            [
                {
                    "kind": "note",
                    "body": "unrelated tenant-b row",
                    "source_id": "src-gdpr-victim",
                    "logical_id": "tenant-b-node",
                }
            ]
        )
        eng_b2.drain(timeout_s=5)
    finally:
        eng_b2.close()

    exp_a = tmp_path / "exp-erasure-a"
    exp_b1 = tmp_path / "exp-erasure-b1"
    exp_b2 = tmp_path / "exp-erasure-b2"
    _run_cli(cli, ["export", "--out", str(exp_a), "--json", str(db_a)])
    _run_cli(cli, ["export", "--out", str(exp_b1), "--json", str(db_b_same_scope)])
    _run_cli(cli, ["export", "--out", str(exp_b2), "--json", str(db_b_other_scope)])

    # Precondition: export-a MUST contain a real completed dependency closure for ("tenant-a", "src-gdpr-victim").
    closures = list(stream_ndjson(exp_a / "dependency_closures.ndjson"))
    assert any(
        c.get("phase") == "complete"
        and c.get("cause") == "source_erased"
        and c.get("root_kind") == "source_bucket"
        and c.get("root_value") == "src-gdpr-victim"
        and c.get("scope") == "tenant-a"
        for c in closures
    ), f"precondition failed: expected completed source_erased closure in {closures}"

    # 1. Same-scope resurrection blocked.
    with pytest.raises(CombineError, match="erasure resurrection blocked"):
        combine_v2_archives(exp_a, exp_b1, tmp_path / "combined-resurrect-same")

    # 2. Cross-scope ("tenant-b") is NOT falsely blocked by tenant-a's erasure.
    combined_other = tmp_path / "combined-other-scope"
    combine_v2_archives(exp_a, exp_b2, combined_other, conflict_policy="fail")
    combined_other_db = tmp_path / "combined-other-scope.sqlite"
    _run_cli(cli, ["import", "--in", str(combined_other), "--json", str(combined_other_db)])

    # 3. Operator denylist blocks 0-dependent / explicit sources across scopes when supplied.
    with pytest.raises(CombineError, match="erasure resurrection blocked"):
        combine_v2_archives(
            exp_a,
            exp_b2,
            tmp_path / "combined-denylist",
            extra_erased_sources={"src-gdpr-victim"},
        )


def test_multi_db_combine_blocks_purged_closure_resurrection(tmp_path: Path) -> None:
    cli = _find_cli()
    db_a = tmp_path / "purge-a.sqlite"
    db_b = tmp_path / "purge-b.sqlite"
    root_body = "purged root body"
    root_hash = hashlib.sha256(root_body.encode("utf-8")).hexdigest()

    eng_a = Engine.open(str(db_a), use_default_embedder=False)
    try:
        eng_a.write(
            [
                {
                    "kind": "note",
                    "body": root_body,
                    "source_id": "src-purge-1",
                    "logical_id": "purge-root",
                    "provenance": {
                        "schema_version": 1,
                        "role": "canonical",
                        "artifact_revision_id": "rev-purge-root",
                        "source_version_id": "ver-purge-1",
                    },
                }
            ]
        )
        eng_a.write(
            [
                {
                    "kind": "summary",
                    "body": "derived from purged root",
                    "source_id": "src-purge-1",
                    "logical_id": "purge-derived",
                    "provenance": {
                        "schema_version": 1,
                        "role": "derived",
                        "artifact_revision_id": "rev-purge-derived",
                        "source_version_id": "ver-purge-1",
                        "source_revision_id": "rev-purge-root",
                        "source_locator": {"kind": "whole_body"},
                        "canonical_source_hash": {"algorithm": "sha256", "digest_hex": root_hash},
                    },
                }
            ]
        )
        eng_a.register_source_dependency(
            {
                "schema_version": 1,
                "dependency_id": "dep-purge-1",
                "source_revision_id": "rev-purge-root",
                "derived_revision_id": "rev-purge-derived",
            }
        )
        eng_a.transition("purge-root", "deleted", reason="gdpr_purge_test")
        eng_a.purge("purge-root")
        eng_a.drain(timeout_s=5)
    finally:
        eng_a.close()

    eng_b = Engine.open(str(db_b), use_default_embedder=False)
    try:
        eng_b.write(
            [
                {
                    "kind": "note",
                    "body": root_body,
                    "source_id": "src-purge-2",
                    "logical_id": "stale-purged-copy",
                    "provenance": {
                        "schema_version": 1,
                        "role": "canonical",
                        "artifact_revision_id": "rev-purge-root",
                        "source_version_id": "ver-purge-stale",
                    },
                }
            ]
        )
        eng_b.drain(timeout_s=5)
    finally:
        eng_b.close()

    exp_a = tmp_path / "exp-purge-a"
    exp_b = tmp_path / "exp-purge-b"
    _run_cli(cli, ["export", "--out", str(exp_a), "--json", str(db_a)])
    _run_cli(cli, ["export", "--out", str(exp_b), "--json", str(db_b)])

    closures = list(stream_ndjson(exp_a / "dependency_closures.ndjson"))
    assert any(
        c.get("phase") == "complete"
        and c.get("cause") == "purged"
        and c.get("root_kind") == "source_revision"
        and c.get("root_value") == "rev-purge-root"
        for c in closures
    ), f"precondition failed: expected completed purged closure in {closures}"

    with pytest.raises(CombineError, match="erasure resurrection blocked"):
        combine_v2_archives(exp_a, exp_b, tmp_path / "combined-purge-resurrect")
