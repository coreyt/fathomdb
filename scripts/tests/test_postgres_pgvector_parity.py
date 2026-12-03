#!/usr/bin/env python3
"""Live PostgreSQL + pgvector data-parity and query-comparison harness.

Proves that a real FathomDB 0.8.34 (Schema 40) store exported via
``fathomdb export --include-vectors`` loads cleanly into a live PostgreSQL +
``pgvector`` database using the exact DDL and streaming NDJSON +
``vectors.f32.bin`` (``:.9g``) recipe from
``docs/operations/postgres-exit-and-combine.md``, and yields exact parity on:

1. Active (``superseded_at IS NULL``) and total ``canonical_nodes`` /
   ``canonical_edges`` counts;
2. Exact ``logical_id`` + ``body`` lookups for named rows and ``IS NULL``
   counts for anonymous rows;
3. Typed JSONB ``properties`` predicate queries
   (``properties->>'region' = 'north' AND (properties->>'priority')::int >= 5``)
   matching FathomDB's ``SearchFilter(property_predicates=...)`` results;
4. Cosine ``<=>`` top-k vector similarity ordering matching FathomDB's pure
   vector search using ``engine.embed(query)`` (``Pooling::Mean``).

Execution modes:
- ``FATHOMDB_TEST_PG_DSN`` set: connects to an existing PostgreSQL + pgvector
  database inside an isolated temporary schema (cleaned up in ``finally``).
- Unset (default): launches an ephemeral rootless ``podman`` (or ``docker``)
  ``pgvector/pgvector:pg16`` container with ``--rm`` on an ephemeral localhost
  port, waits for ``pg_isready``, runs the comparison, and stops/removes the
  container in ``finally``.
"""

from __future__ import annotations

import argparse
from contextlib import closing
import hashlib
import json
import math
import os
from pathlib import Path
import shutil
import sqlite3
import struct
import subprocess
import tempfile
import time
import uuid

REPO_ROOT = Path(__file__).resolve().parents[2]
PGVECTOR_IMAGE = os.environ.get("FATHOMDB_TEST_PGVECTOR_IMAGE", "docker.io/pgvector/pgvector:pg16")


def _find_cli() -> str:
    for candidate in (
        REPO_ROOT / "target" / "debug" / "fathomdb",
        REPO_ROOT / "target" / "release" / "fathomdb",
    ):
        if candidate.is_file():
            return str(candidate)
    found = shutil.which("fathomdb")
    if found:
        return found
    raise AssertionError("fathomdb CLI binary not found (build target/{debug,release}/fathomdb)")


def _sql_literal(value: object) -> str:
    if value is None:
        return "NULL"
    if isinstance(value, bool):
        return "TRUE" if value else "FALSE"
    if isinstance(value, int):
        return str(value)
    text = str(value).replace("'", "''")
    return f"'{text}'"


def _verify_manifest(export_dir: Path) -> dict:
    manifest = json.loads((export_dir / "manifest.json").read_text(encoding="utf-8"))
    if manifest.get("format") != "fathomdb.logical-export/v2":
        raise AssertionError(f"unsupported archive format: {manifest.get('format')}")
    if not manifest.get("include_vectors"):
        raise AssertionError("export manifest missing include_vectors=true")
    for entry in manifest["files"]:
        shard = export_dir / entry["path"]
        h = hashlib.sha256()
        total = 0
        with shard.open("rb") as fh:
            for chunk in iter(lambda: fh.read(65536), b""):
                h.update(chunk)
                total += len(chunk)
        if total != entry["byte_len"] or h.hexdigest() != entry["sha256"]:
            raise AssertionError(f"checksum/length mismatch for {entry['path']}")
    return manifest


def _normalize_properties(raw: object) -> str | None:
    if raw is None:
        return None
    if isinstance(raw, str):
        return json.dumps(json.loads(raw))
    return json.dumps(raw)


def _format_pgvector(vec: tuple[float, ...] | list[float]) -> str:
    formatted: list[str] = []
    for x in vec:
        if not math.isfinite(x):
            raise AssertionError(f"non-finite vector component: {x}")
        s = f"{x:.9g}"
        rt = struct.unpack("<f", struct.pack("<f", float(s)))[0]
        orig_f32 = struct.unpack("<f", struct.pack("<f", x))[0]
        if rt != orig_f32:
            raise AssertionError(f"float32 round-trip precision loss: {orig_f32} -> {s} -> {rt}")
        formatted.append(s)
    return "[" + ",".join(formatted) + "]"


def _stream_ndjson(path: Path):
    with path.open("r", encoding="utf-8") as fh:
        for line in fh:
            if line.strip():
                yield json.loads(line)


def _stream_vectors(export_dir: Path, dim: int):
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
                raise AssertionError("truncated vectors.f32.bin frame")
            vec = struct.unpack(fmt, raw)
            yield int(meta["rowid"]), int(meta["write_cursor"]), str(meta["kind"]), _format_pgvector(vec)


class _PgExecutor:
    """Minimal SQL executor over either an ephemeral pgvector container or FATHOMDB_TEST_PG_DSN."""

    def __init__(self) -> None:
        self._dsn = os.environ.get("FATHOMDB_TEST_PG_DSN", "").strip()
        self._runtime: str | None = None
        self._cid: str | None = None
        self._schema: str | None = None
        self._psycopg_conn = None

    def __enter__(self) -> "_PgExecutor":
        try:
            if self._dsn:
                self._schema = f"fathomdb_parity_{uuid.uuid4().hex[:12]}"
                self._init_dsn_mode()
            else:
                self._start_container()
            return self
        except BaseException:
            self.__exit__(None, None, None)
            raise

    def __exit__(self, exc_type, exc, tb) -> None:
        try:
            if self._schema:
                try:
                    self.execute(f"DROP SCHEMA IF EXISTS {self._schema} CASCADE;")
                except Exception:
                    pass
            if self._psycopg_conn is not None:
                try:
                    self._psycopg_conn.close()
                except Exception:
                    pass
        finally:
            if self._cid and self._runtime:
                subprocess.run(
                    [self._runtime, "rm", "-f", self._cid],
                    stdout=subprocess.DEVNULL,
                    stderr=subprocess.DEVNULL,
                    check=False,
                )

    def _init_dsn_mode(self) -> None:
        if shutil.which("psql") is None:
            try:
                import psycopg  # type: ignore[import-not-found]
            except ImportError as exc:
                raise RuntimeError(
                    "FATHOMDB_TEST_PG_DSN requires either `psql` on PATH or `psycopg` installed"
                ) from exc
            self._psycopg_conn = psycopg.connect(self._dsn, autocommit=True)
        # Ensure pgvector extension exists in public before isolating schema search_path.
        self.execute("CREATE EXTENSION IF NOT EXISTS vector;")
        self.execute(f"CREATE SCHEMA {self._schema};")

    def _start_container(self) -> None:
        for candidate in ("podman", "docker"):
            if shutil.which(candidate):
                self._runtime = candidate
                break
        if self._runtime is None:
            raise RuntimeError(
                "Neither `podman` nor `docker` found on PATH, and FATHOMDB_TEST_PG_DSN is unset"
            )
        name = f"fathomdb-pgvector-parity-{uuid.uuid4().hex[:10]}"
        cmd = [
            self._runtime,
            "run",
            "-d",
            "--rm",
            "--name",
            name,
            "-e",
            "POSTGRES_USER=fathomdb",
            "-e",
            "POSTGRES_PASSWORD=fathomdb",
            "-e",
            "POSTGRES_DB=fathomdb",
            "-p",
            "127.0.0.1::5432",
            PGVECTOR_IMAGE,
        ]
        proc = subprocess.run(cmd, text=True, capture_output=True, check=False)
        if proc.returncode != 0:
            raise RuntimeError(
                f"Failed to launch {PGVECTOR_IMAGE} via {self._runtime}:\n"
                f"stdout: {proc.stdout}\nstderr: {proc.stderr}"
            )
        self._cid = proc.stdout.strip().splitlines()[-1].strip()
        deadline = time.monotonic() + 60.0
        while time.monotonic() < deadline:
            # Check TCP localhost readiness (not Unix socket) so we do not race the
            # official Postgres entrypoint's temporary initdb-only server startup.
            ready = subprocess.run(
                [
                    self._runtime,
                    "exec",
                    self._cid,
                    "psql",
                    "-h",
                    "127.0.0.1",
                    "-U",
                    "fathomdb",
                    "-d",
                    "fathomdb",
                    "-c",
                    "SELECT 1",
                ],
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
                check=False,
            )
            if ready.returncode == 0:
                return
            time.sleep(0.5)
        raise RuntimeError(f"PostgreSQL container {self._cid} did not become ready within 60s")

    def _prefix_sql(self, sql: str) -> str:
        if self._schema:
            return f"SET search_path TO {self._schema}, public;\n{sql}"
        return sql

    def execute(self, sql: str) -> None:
        full_sql = self._prefix_sql(sql)
        if self._psycopg_conn is not None:
            with self._psycopg_conn.cursor() as cur:
                cur.execute(full_sql)
            return
        cmd = (
            ["psql", self._dsn, "-v", "ON_ERROR_STOP=1", "-q", "-X"]
            if self._dsn
            else [
                self._runtime,  # type: ignore[list-item]
                "exec",
                "-i",
                self._cid,  # type: ignore[list-item]
                "psql",
                "-U",
                "fathomdb",
                "-d",
                "fathomdb",
                "-v",
                "ON_ERROR_STOP=1",
                "-q",
                "-X",
            ]
        )
        proc = subprocess.run(cmd, input=full_sql, text=True, capture_output=True, check=False)
        if proc.returncode != 0:
            raise AssertionError(
                f"PostgreSQL execution failed (rc={proc.returncode}):\n{proc.stderr}\nSQL:\n{sql[:1000]}"
            )

    def query_json(self, select_sql: str) -> list[dict]:
        wrapped = (
            f"SELECT COALESCE(json_agg(row_to_json(t)), '[]'::json)::text "
            f"FROM ({select_sql.rstrip().rstrip(';')}) t;"
        )
        if self._psycopg_conn is not None:
            with self._psycopg_conn.cursor() as cur:
                if self._schema:
                    cur.execute(f"SET search_path TO {self._schema}, public;")
                cur.execute(wrapped)
                row = cur.fetchone()
            return json.loads(row[0]) if row and row[0] else []
        full_sql = self._prefix_sql(wrapped)
        cmd = (
            ["psql", self._dsn, "-v", "ON_ERROR_STOP=1", "-q", "-t", "-A", "-X"]
            if self._dsn
            else [
                self._runtime,  # type: ignore[list-item]
                "exec",
                "-i",
                self._cid,  # type: ignore[list-item]
                "psql",
                "-U",
                "fathomdb",
                "-d",
                "fathomdb",
                "-v",
                "ON_ERROR_STOP=1",
                "-q",
                "-t",
                "-A",
                "-X",
            ]
        )
        proc = subprocess.run(cmd, input=full_sql, text=True, capture_output=True, check=False)
        if proc.returncode != 0:
            raise AssertionError(
                f"PostgreSQL query failed (rc={proc.returncode}):\n{proc.stderr}\nSQL:\n{select_sql}"
            )
        lines = [ln.strip() for ln in proc.stdout.splitlines() if ln.strip()]
        payload = lines[-1] if lines else "[]"
        return json.loads(payload)


def run_postgres_pgvector_parity() -> dict:
    """Seed FathomDB, export v2 + vectors, load into live Postgres+pgvector, and verify parity."""
    os.environ.setdefault("FATHOMDB_EMBED_DEVICE", "cpu")
    from fathomdb import Engine, ProjectionRole, ProjectionSpec, PropertyPredicate, SearchFilter, read

    cli = _find_cli()
    with tempfile.TemporaryDirectory(prefix="fathomdb-pg-parity-") as tmp_str:
        tmp = Path(tmp_str)
        db_path = tmp / "parity.sqlite"
        export_dir = tmp / "export-v2"

        # 1. Seed a real FathomDB 0.8.34 store with active named/anonymous nodes,
        #    a superseded revision, named/anonymous edges, typed properties, and 384-d vectors.
        engine = Engine.open(str(db_path), use_default_embedder=True)
        try:
            engine.configure_projections(
                [
                    ProjectionSpec(
                        name="region",
                        roles=frozenset({ProjectionRole.FILTERABLE}),
                        entity_class="node",
                    ),
                    ProjectionSpec(
                        name="priority",
                        roles=frozenset({ProjectionRole.FILTERABLE}),
                        entity_class="node",
                    ),
                    ProjectionSpec(
                        name="body",
                        roles=frozenset({ProjectionRole.SEARCHABLE}),
                        vector=True,
                        vector_kinds=["doc"],
                    ),
                ]
            )
            # First write a revision that will be superseded.
            engine.write(
                [
                    {
                        "kind": "doc",
                        "logical_id": "node:arctic",
                        "source_id": "src:parity",
                        "body": "Superseded preliminary polar draft",
                        "properties": {"region": "north", "priority": 1},
                    }
                ]
            )
            # Write active named nodes (superseding node:arctic), 1 anonymous node, and 2 edges.
            engine.write(
                [
                    {
                        "kind": "doc",
                        "logical_id": "node:arctic",
                        "source_id": "src:parity",
                        "body": "Glacial icebergs drift across frozen arctic oceans",
                        "properties": {"region": "north", "priority": 9},
                    },
                    {
                        "kind": "doc",
                        "logical_id": "node:volcano",
                        "source_id": "src:parity",
                        "body": "Molten basalt lava erupts from active caldera magma chambers",
                        "properties": {"region": "north", "priority": 6},
                    },
                    {
                        "kind": "doc",
                        "logical_id": "node:botany",
                        "source_id": "src:parity",
                        "body": "Tropical rainforest orchids pollinate under humid canopy mist",
                        "properties": {"region": "north", "priority": 2},
                    },
                    {
                        "kind": "doc",
                        "logical_id": "node:astronomy",
                        "source_id": "src:parity",
                        "body": "Spiral galaxies orbit distant supermassive black holes in deep space",
                        "properties": {"region": "south", "priority": 8},
                    },
                    {
                        "kind": "anon_note",
                        "source_id": "src:parity",
                        "body": "Unindexed anonymous operational note",
                        "properties": {"region": "west", "priority": 1},
                    },
                    {
                        "edge": {
                            "kind": "relates",
                            "logical_id": "edge:named",
                            "from": "node:arctic",
                            "to": "node:volcano",
                            "source_id": "src:parity",
                            "body": "thermal contrast",
                            "properties": {"weight": 3},
                        }
                    },
                    {
                        "edge": {
                            "kind": "links",
                            "from": "node:volcano",
                            "to": "node:astronomy",
                            "source_id": "src:parity",
                        }
                    },
                ]
            )
            engine.drain(timeout_s=30)

            # Capture FathomDB ground-truth queries before closing.
            named_ids = ("node:arctic", "node:volcano", "node:botany", "node:astronomy")
            fdb_named_bodies: dict[str, str] = {}
            for lid in named_ids:
                rec = read.get(engine, lid)
                assert rec is not None, f"expected FathomDB active node {lid}"
                fdb_named_bodies[lid] = rec.body

            # Typed property predicate query: region == "north" AND priority >= 5.
            prop_filter = SearchFilter(
                property_predicates=[
                    PropertyPredicate(key="region", op="eq", value="north"),
                    PropertyPredicate(key="priority", op="gte", value=5),
                ]
            )
            prop_res = engine.search("subzero permafrost magma geology", filter=prop_filter, limit=10)
            fdb_prop_ids = sorted(
                hit.id.value for hit in prop_res.results if hit.id.space == "logical"
            )
            assert fdb_prop_ids == ["node:arctic", "node:volcano"], (
                f"unexpected FathomDB property-predicate result: {fdb_prop_ids}"
            )

            # Pure vector top-k query over kind="doc" (zero lexical overlap with doc bodies).
            sem_query = "subzero polar snowpack permafrost"
            vec_res = engine.search(sem_query, filter=SearchFilter(kind="doc"), limit=3)
            assert len(vec_res.results) == 3, f"expected 3 vector hits, got {len(vec_res.results)}"
            assert all(hit.branch == "vector" for hit in vec_res.results), (
                f"expected pure vector branch hits, got {[(h.id.value, h.branch) for h in vec_res.results]}"
            )
            assert all(hit.id.space == "logical" for hit in vec_res.results), (
                f"expected logical_id hits, got {[h.id for h in vec_res.results]}"
            )
            fdb_vec_top3 = [hit.id.value for hit in vec_res.results]
            query_vec_literal = _format_pgvector(engine.embed(sem_query))
        finally:
            engine.close()

        # Ground-truth raw canonical counts from the quiesced FathomDB SQLite file.
        with closing(sqlite3.connect(db_path)) as conn:
            fdb_counts = {
                "nodes_total": conn.execute("SELECT COUNT(*) FROM canonical_nodes").fetchone()[0],
                "nodes_active": conn.execute(
                    "SELECT COUNT(*) FROM canonical_nodes WHERE superseded_at IS NULL"
                ).fetchone()[0],
                "nodes_anon_active": conn.execute(
                    "SELECT COUNT(*) FROM canonical_nodes WHERE superseded_at IS NULL AND logical_id IS NULL"
                ).fetchone()[0],
                "edges_total": conn.execute("SELECT COUNT(*) FROM canonical_edges").fetchone()[0],
                "edges_active": conn.execute(
                    "SELECT COUNT(*) FROM canonical_edges WHERE superseded_at IS NULL"
                ).fetchone()[0],
                "edges_anon_active": conn.execute(
                    "SELECT COUNT(*) FROM canonical_edges WHERE superseded_at IS NULL AND logical_id IS NULL"
                ).fetchone()[0],
            }

        # 2. Export via `fathomdb export --include-vectors` and verify manifest SHA-256 digests.
        exp = subprocess.run(
            [cli, "export", "--include-vectors", "--out", str(export_dir), "--json", str(db_path)],
            text=True,
            capture_output=True,
            check=False,
        )
        assert exp.returncode == 0, f"fathomdb export failed:\n{exp.stdout}\n{exp.stderr}"
        manifest = _verify_manifest(export_dir)
        dim = int(manifest["vector_dimension"])
        assert dim == 384, f"expected 384-d vectors, got {dim}"

        # 3. Load into live PostgreSQL + pgvector using the exact DDL and streaming recipe.
        with _PgExecutor() as pg:
            pg.execute(
                f"""
                CREATE EXTENSION IF NOT EXISTS vector;

                CREATE TABLE IF NOT EXISTS fathom_nodes (
                    write_cursor  BIGINT PRIMARY KEY,
                    scope         TEXT NOT NULL,
                    logical_id    TEXT,
                    source_id     TEXT,
                    kind          TEXT NOT NULL,
                    state         TEXT NOT NULL,
                    body          TEXT NOT NULL,
                    properties    JSONB,
                    superseded_at BIGINT
                );

                CREATE TABLE IF NOT EXISTS fathom_edges (
                    write_cursor  BIGINT PRIMARY KEY,
                    scope         TEXT NOT NULL,
                    logical_id    TEXT,
                    source_id     TEXT,
                    kind          TEXT NOT NULL,
                    from_id       TEXT NOT NULL,
                    to_id         TEXT NOT NULL,
                    body          TEXT,
                    properties    JSONB,
                    superseded_at BIGINT
                );

                CREATE TABLE IF NOT EXISTS fathom_vectors (
                    vector_rowid BIGINT PRIMARY KEY,
                    write_cursor BIGINT NOT NULL,
                    kind         TEXT NOT NULL,
                    embedding    vector({dim}) NOT NULL
                );
                """
            )

            load_stmts: list[str] = ["BEGIN;"]
            for row in _stream_ndjson(export_dir / "canonical_nodes.ndjson"):
                props_json = _normalize_properties(row.get("properties"))
                props_sql = "NULL" if props_json is None else f"{_sql_literal(props_json)}::jsonb"
                load_stmts.append(
                    "INSERT INTO fathom_nodes "
                    "(write_cursor, scope, logical_id, source_id, kind, state, body, properties, superseded_at) "
                    f"VALUES ({int(row['write_cursor'])}, {_sql_literal(row['scope'])}, "
                    f"{_sql_literal(row.get('logical_id'))}, {_sql_literal(row.get('source_id'))}, "
                    f"{_sql_literal(row['kind'])}, {_sql_literal(row['state'])}, "
                    f"{_sql_literal(row['body'])}, {props_sql}, "
                    f"{_sql_literal(row.get('superseded_at'))});"
                )
            for row in _stream_ndjson(export_dir / "canonical_edges.ndjson"):
                props_json = _normalize_properties(row.get("properties"))
                props_sql = "NULL" if props_json is None else f"{_sql_literal(props_json)}::jsonb"
                load_stmts.append(
                    "INSERT INTO fathom_edges "
                    "(write_cursor, scope, logical_id, source_id, kind, from_id, to_id, body, properties, superseded_at) "
                    f"VALUES ({int(row['write_cursor'])}, {_sql_literal(row['scope'])}, "
                    f"{_sql_literal(row.get('logical_id'))}, {_sql_literal(row.get('source_id'))}, "
                    f"{_sql_literal(row['kind'])}, {_sql_literal(row['from_id'])}, "
                    f"{_sql_literal(row['to_id'])}, {_sql_literal(row.get('body'))}, "
                    f"{props_sql}, {_sql_literal(row.get('superseded_at'))});"
                )
            vec_count = 0
            for rowid, write_cursor, kind, pg_vec in _stream_vectors(export_dir, dim):
                vec_count += 1
                load_stmts.append(
                    "INSERT INTO fathom_vectors (vector_rowid, write_cursor, kind, embedding) "
                    f"VALUES ({rowid}, {write_cursor}, {_sql_literal(kind)}, {_sql_literal(pg_vec)}::vector);"
                )
            load_stmts.append("COMMIT;")
            assert vec_count >= 4, f"expected >= 4 exported vectors, got {vec_count}"
            pg.execute("\n".join(load_stmts))

            # 4a. Assert exact active & total counts parity.
            pg_counts = pg.query_json(
                """
                SELECT
                    (SELECT COUNT(*) FROM fathom_nodes) AS nodes_total,
                    (SELECT COUNT(*) FROM fathom_nodes WHERE superseded_at IS NULL) AS nodes_active,
                    (SELECT COUNT(*) FROM fathom_nodes WHERE superseded_at IS NULL AND logical_id IS NULL) AS nodes_anon_active,
                    (SELECT COUNT(*) FROM fathom_edges) AS edges_total,
                    (SELECT COUNT(*) FROM fathom_edges WHERE superseded_at IS NULL) AS edges_active,
                    (SELECT COUNT(*) FROM fathom_edges WHERE superseded_at IS NULL AND logical_id IS NULL) AS edges_anon_active
                """
            )[0]
            assert pg_counts == fdb_counts, f"count mismatch: pg={pg_counts} fdb={fdb_counts}"

            # 4b. Assert exact logical_id + body lookup parity for named active nodes.
            pg_named_rows = pg.query_json(
                """
                SELECT logical_id, body
                FROM fathom_nodes
                WHERE superseded_at IS NULL AND logical_id IS NOT NULL
                ORDER BY logical_id
                """
            )
            pg_named_bodies = {r["logical_id"]: r["body"] for r in pg_named_rows}
            assert pg_named_bodies == fdb_named_bodies, (
                f"named node body mismatch: pg={pg_named_bodies} fdb={fdb_named_bodies}"
            )

            # 4c. Assert typed JSONB properties predicate parity.
            pg_prop_rows = pg.query_json(
                """
                SELECT logical_id
                FROM fathom_nodes
                WHERE superseded_at IS NULL
                  AND state = 'active'
                  AND properties->>'region' = 'north'
                  AND (properties->>'priority')::int >= 5
                ORDER BY logical_id
                """
            )
            pg_prop_ids = [r["logical_id"] for r in pg_prop_rows]
            assert pg_prop_ids == fdb_prop_ids, (
                f"property predicate mismatch: pg={pg_prop_ids} fdb={fdb_prop_ids}"
            )

            # 4d. Assert cosine <=> top-k vector similarity ordering parity.
            pg_vec_rows = pg.query_json(
                f"""
                SELECT n.logical_id
                FROM fathom_vectors v
                JOIN fathom_nodes n ON n.write_cursor = v.write_cursor
                WHERE n.superseded_at IS NULL
                  AND n.state = 'active'
                  AND n.kind = 'doc'
                  AND n.logical_id IS NOT NULL
                ORDER BY v.embedding <=> {_sql_literal(query_vec_literal)}::vector
                LIMIT 3
                """
            )
            pg_vec_top3 = [r["logical_id"] for r in pg_vec_rows]
            assert pg_vec_top3 == fdb_vec_top3, (
                f"vector top-3 order mismatch: pg={pg_vec_top3} fdb={fdb_vec_top3}"
            )

            return {
                "counts": pg_counts,
                "vectors_loaded": vec_count,
                "property_predicate_ids": pg_prop_ids,
                "vector_top3_order": pg_vec_top3,
            }


def run_offline_self_test() -> dict[str, object]:
    """Pure-stdlib offline self-test of the PostgreSQL + pgvector loader helpers.

    Exercises manifest SHA-256 verification, NDJSON + binary ``vectors.f32.bin``
    streaming, float32 ``:.9g`` round-trip formatting, SQL literal escaping, and
    JSONB property normalization without requiring a container runtime or DSN.
    """
    assert _sql_literal(None) == "NULL"
    assert _sql_literal(True) == "TRUE"
    assert _sql_literal(False) == "FALSE"
    assert _sql_literal(42) == "42"
    assert _sql_literal("O'Hare") == "'O''Hare'"

    assert _normalize_properties(None) is None
    assert _normalize_properties('{"region":"north","priority":5}') == '{"region": "north", "priority": 5}'
    assert _normalize_properties({"region": "north", "priority": 5}) == '{"region": "north", "priority": 5}'

    sample_vec = list(struct.unpack("<4f", struct.pack("<4f", 0.12345679, -0.5, 1.0, 0.0)))
    formatted = _format_pgvector(sample_vec)
    assert formatted.startswith("[") and formatted.endswith("]")
    for bad in (float("nan"), float("inf"), float("-inf")):
        try:
            _format_pgvector([bad])
        except AssertionError:
            pass
        else:
            raise AssertionError(f"expected non-finite vector component {bad!r} to be rejected")

    with tempfile.TemporaryDirectory(prefix="fathomdb-pg-offline-") as tmp:
        export_dir = Path(tmp)
        nodes_bytes = (
            json.dumps({"write_cursor": 1, "scope": "default", "logical_id": "node:a", "body": "alpha"}) + "\n"
        ).encode("utf-8")
        vrows_bytes = (
            json.dumps({"rowid": 1, "write_cursor": 1, "kind": "doc"}) + "\n"
        ).encode("utf-8")
        vbin_bytes = struct.pack("<4f", *sample_vec)

        (export_dir / "canonical_nodes.ndjson").write_bytes(nodes_bytes)
        (export_dir / "vector_rows.ndjson").write_bytes(vrows_bytes)
        (export_dir / "vectors.f32.bin").write_bytes(vbin_bytes)

        manifest = {
            "format": "fathomdb.logical-export/v2",
            "include_vectors": True,
            "vector_dimension": 4,
            "files": [
                {
                    "path": name,
                    "byte_len": len(payload),
                    "sha256": hashlib.sha256(payload).hexdigest(),
                }
                for name, payload in (
                    ("canonical_nodes.ndjson", nodes_bytes),
                    ("vector_rows.ndjson", vrows_bytes),
                    ("vectors.f32.bin", vbin_bytes),
                )
            ],
        }
        (export_dir / "manifest.json").write_text(json.dumps(manifest), encoding="utf-8")

        verified = _verify_manifest(export_dir)
        assert verified["vector_dimension"] == 4
        nodes = list(_stream_ndjson(export_dir / "canonical_nodes.ndjson"))
        assert len(nodes) == 1 and nodes[0]["logical_id"] == "node:a"
        vecs = list(_stream_vectors(export_dir, 4))
        assert len(vecs) == 1 and vecs[0][:3] == (1, 1, "doc") and vecs[0][3] == formatted

        # Tampering a shard must fail SHA-256 verification.
        (export_dir / "vectors.f32.bin").write_bytes(vbin_bytes[:-1] + b"\xff")
        try:
            _verify_manifest(export_dir)
        except AssertionError:
            pass
        else:
            raise AssertionError("expected tampered vectors.f32.bin to fail _verify_manifest")

    return {"offline_self_test": "ok", "vectors_verified": len(vecs)}


def test_postgres_pgvector_parity() -> None:
    """Pytest entrypoint for live PostgreSQL + pgvector data-parity verification."""
    summary = run_postgres_pgvector_parity()
    assert summary["counts"]["nodes_active"] == 5
    assert summary["counts"]["nodes_total"] == 6
    assert summary["counts"]["nodes_anon_active"] == 1
    assert summary["counts"]["edges_active"] == 2
    assert summary["counts"]["edges_anon_active"] == 1
    assert summary["property_predicate_ids"] == ["node:arctic", "node:volcano"]
    assert len(summary["vector_top3_order"]) == 3


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description="PostgreSQL + pgvector export parity harness.")
    parser.add_argument(
        "--offline-only",
        action="store_true",
        help="Run pure-stdlib offline self-tests of manifest/NDJSON/pgvector loader helpers.",
    )
    args = parser.parse_args()
    if args.offline_only:
        result = run_offline_self_test()
        print(f"postgres+pgvector parity (offline): PASS {json.dumps(result, sort_keys=True)}")
    else:
        result = run_postgres_pgvector_parity()
        print(f"postgres+pgvector parity: PASS {json.dumps(result, sort_keys=True)}")
