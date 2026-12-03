"""Explicit normal-program G controls; never model execution or silent skips."""

from contextlib import closing

import json
import os
from pathlib import Path
import subprocess
import sqlite3
import tempfile
import unittest


class GNormalCliTests(unittest.TestCase):
    def test_actual_engine_sdk_observer_and_nested_unwind_are_reported_by_normal_cli(
        self,
    ):
        binary = Path(os.environ["FATHOMDB_SLICE30_G_BINARY"]).resolve(strict=True)
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            corpus, queries = root / "corpus.jsonl", root / "queries.jsonl"
            corpus.write_text('"alpha needle"\n"beta"\n')
            queries.write_text('"needle"\n')
            config = root / "cell.json"
            config.write_text(
                json.dumps(
                    {
                        "family": "G-control",
                        "provider": "none",
                        "n": 2,
                        "corpus": str(corpus),
                        "queries": str(queries),
                        "observe": True,
                        "nested_control": True,
                    }
                )
            )
            child = subprocess.run(
                [str(binary), str(config), str(root / "out")],
                text=True,
                capture_output=True,
                timeout=30,
                check=False,
            )
            self.assertEqual(child.returncode, 0, child.stdout + child.stderr)
            result = json.loads((root / "out" / "result.json").read_text())
            self.assertTrue(result["complete"])
            self.assertEqual(result["control"], "negative_no_provider")
            self.assertFalse(result["qualified_dense_fixture"])
            self.assertEqual(
                [(row["adapter"], row["route"]) for row in result["samples"]],
                [
                    (adapter, route)
                    for adapter in ["engine", "sdk"]
                    for route in ["text", "hybrid", "embed"]
                ],
            )
            self.assertEqual(len(result["observation_batches"]), 6)
            for sample, trace in zip(result["samples"], result["observation_batches"]):
                route = sample["route"]
                self.assertGreater(
                    len(trace["records"]),
                    0,
                    "normal G CLI did not collect actual engine/SDK observations",
                )
                self.assertEqual(trace["operation_id"], sample["operation_id"])
                self.assertTrue(
                    all(
                        row["operation_id"] == sample["operation_id"]
                        for row in trace["records"]
                    )
                )
                api = [
                    row for row in trace["records"] if row["phase"] == f"api_{route}"
                ]
                self.assertEqual(len(api), 1)
                self.assertEqual(
                    api[0]["status"], "error" if route == "embed" else "ok"
                )
                if route != "embed":
                    self.assertEqual(sample["ids"], ["l:s30doc-0"])
                    self.assertEqual(
                        sum(
                            row["phase"] == "observer_snapshot_capture"
                            for row in trace["records"]
                        ),
                        1,
                    )
                else:
                    self.assertEqual(sample["error_kind"], "EmbedderNotConfiguredError")
                self.assertEqual(trace["dropped_records"], 0)
                self.assertEqual(trace["issues"], [])
            self.assertEqual(len(result["nested_controls"]), 2)
            for control in result["nested_controls"]:
                api = [row for row in control["records"] if row["phase"] == "api_text"]
                self.assertEqual(
                    [row["operation_id"] for row in api], [7001, 7002, 7001]
                )
                self.assertTrue(all(row["status"] == "ok" for row in api))
                self.assertEqual(control["dropped_records"], 0)
                self.assertEqual(control["issues"], [])
            self.assertTrue(
                all(
                    fixture["natural_records"] == 2
                    and fixture["format"] == 40
                    and fixture["qualified_dense_fixture"] is False
                    for fixture in result["fixtures"]
                )
            )

    def test_shared_seed_driver_declares_reports_and_reopens_without_false_dense_readiness(
        self,
    ):
        binary = Path(os.environ["FATHOMDB_SLICE30_G_BINARY"]).resolve(strict=True)
        for adapter in ["engine", "sdk"]:
            with (
                self.subTest(adapter=adapter),
                tempfile.TemporaryDirectory() as temporary,
            ):
                root = Path(temporary)
                corpus, queries = root / "corpus.jsonl", root / "queries.jsonl"
                corpus.write_text('"alpha needle"\n"beta"\n')
                queries.write_text('"needle"\n')
                config = root / "cell.json"
                config.write_text(
                    json.dumps(
                        {
                            "family": "G-seed",
                            "provider": "none",
                            "negative_control": True,
                            "adapter": adapter,
                            "n": 2,
                            "corpus": str(corpus),
                            "queries": str(queries),
                        }
                    )
                )
                child = subprocess.run(
                    [str(binary), str(config), str(root / "out")],
                    text=True,
                    capture_output=True,
                    timeout=30,
                    check=False,
                )
                self.assertEqual(child.returncode, 0, child.stdout + child.stderr)
                result = json.loads((root / "out" / "result.json").read_text())
                self.assertTrue(
                    result["projection_declared"],
                    "shared G seed driver did not declare the public doc vector projection",
                )
                self.assertTrue(result["complete"])
                self.assertEqual(result["requested_provider"], "none")
                self.assertEqual(result["natural_records"], 2)
                self.assertEqual(result["lexical_probe"]["ids"], ["l:s30doc-0"])
                self.assertFalse(result["qualified_dense_fixture"])
                for phase in [
                    "open_ns",
                    "configure_ns",
                    "write_ns",
                    "drain_ns",
                    "close_ns",
                    "reopen_ns",
                ]:
                    self.assertGreater(result[phase], 0)
                for fixture in [result["before_close"], result["after_reopen"]]:
                    self.assertEqual(fixture["natural_records"], 2)
                    self.assertEqual(fixture["vector_rows"], 0)
                    self.assertEqual(fixture["span_rows"], 0)
                    self.assertEqual(fixture["physical_vector_rows"], 0)
                    self.assertEqual(fixture["format"], 40)
                    self.assertFalse(fixture["usable_embedder"])
                    self.assertFalse(fixture["qualified_dense_fixture"])

    def test_shared_read_routes_emit_exact_first_warmup_sample_and_observer_populations(
        self,
    ):
        binary = Path(os.environ["FATHOMDB_SLICE30_G_BINARY"]).resolve(strict=True)
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            corpus, queries = root / "corpus.jsonl", root / "queries.jsonl"
            corpus.write_text('"alpha needle"\n"beta"\n')
            queries.write_text('"needle"\n"beta"\n')
            seed = root / "seed.json"
            seed.write_text(
                json.dumps(
                    {
                        "family": "G-seed",
                        "provider": "none",
                        "negative_control": True,
                        "adapter": "sdk",
                        "n": 2,
                        "corpus": str(corpus),
                        "queries": str(queries),
                    }
                )
            )
            prepared = subprocess.run(
                [str(binary), str(seed), str(root / "seed")],
                text=True,
                capture_output=True,
                timeout=30,
                check=False,
            )
            self.assertEqual(prepared.returncode, 0, prepared.stdout + prepared.stderr)
            for family, observed in [("G-R", False), ("G-O", True)]:
                config = root / f"{family}.json"
                config.write_text(
                    json.dumps(
                        {
                            "family": family,
                            "provider": "none",
                            "negative_control": True,
                            "store": str(root / "seed" / "store.sqlite"),
                            "queries": str(queries),
                            "adapters": ["engine", "sdk"],
                            "routes": ["text", "hybrid", "embed"],
                            "warmup": 1,
                            "samples": 2,
                            "repeat": 0,
                            "observe": observed,
                        }
                    )
                )
                out = root / family
                child = subprocess.run(
                    [str(binary), str(config), str(out)],
                    text=True,
                    capture_output=True,
                    timeout=30,
                    check=False,
                )
                self.assertEqual(child.returncode, 0, child.stdout + child.stderr)
                result = json.loads((out / "result.json").read_text())
                self.assertEqual(
                    result["sample_count"],
                    12,
                    "normal G driver omitted required natural route calls",
                )
                self.assertEqual(result["warmup_count"], 6)
                self.assertEqual(result["first_call_count"], 6)
                self.assertTrue(result["complete"])
                expected = [
                    (adapter, route, sample)
                    for adapter in ["engine", "sdk"]
                    for route in ["text", "hybrid", "embed"]
                    for sample in [0, 1]
                ]
                self.assertEqual(
                    [
                        (row["adapter"], row["route"], row["sample_index"])
                        for row in result["samples"]
                    ],
                    expected,
                )
                for row in result["samples"]:
                    self.assertEqual(row["query_index"], row["sample_index"])
                    self.assertGreater(row["elapsed_ns"], 0)
                    if row["route"] == "embed":
                        self.assertFalse(row["ok"])
                        self.assertEqual(
                            row["error_kind"], "EmbedderNotConfiguredError"
                        )
                    else:
                        self.assertTrue(row["ok"])
                        if row["route"] == "text":
                            self.assertEqual(
                                row["ids"], [f"l:s30doc-{row['sample_index']}"]
                            )
                self.assertEqual(len(result["passes"]), 6)
                self.assertTrue(all(row["wall_ns"] > 0 for row in result["passes"]))
                self.assertEqual(
                    len(result["observation_batches"]), 24 if observed else 0
                )
                for trace in result["observation_batches"]:
                    self.assertGreater(len(trace["records"]), 0)
                    self.assertEqual(trace["dropped_records"], 0)
                    self.assertEqual(trace["issues"], [])
                    self.assertTrue(
                        all(
                            row["operation_id"] == trace["operation_id"]
                            for row in trace["records"]
                        )
                    )
                self.assertEqual(
                    len((out / "samples.jsonl").read_text().splitlines()), 12
                )
                self.assertEqual(
                    len((out / "warmups.jsonl").read_text().splitlines()), 6
                )
                self.assertEqual(
                    len((out / "first-calls.jsonl").read_text().splitlines()), 6
                )
                self.assertTrue(
                    all(
                        fixture["natural_records"] == 2
                        and not fixture["qualified_dense_fixture"]
                        for fixture in result["fixtures"]
                    )
                )

    def test_g_seed_commits_exact_thousand_record_chunks_at_the_real_boundary(self):
        binary = Path(os.environ["FATHOMDB_SLICE30_G_BINARY"]).resolve(strict=True)
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            corpus, queries = root / "corpus.jsonl", root / "queries.jsonl"
            corpus.write_text(
                "".join(
                    json.dumps("gseedlasttoken" if index == 1000 else f"body{index}")
                    + "\n"
                    for index in range(1001)
                )
            )
            queries.write_text('"gseedlasttoken"\n')
            config = root / "cell.json"
            config.write_text(
                json.dumps(
                    {
                        "family": "G-seed",
                        "provider": "none",
                        "negative_control": True,
                        "adapter": "sdk",
                        "n": 1001,
                        "corpus": str(corpus),
                        "queries": str(queries),
                    }
                )
            )
            child = subprocess.run(
                [str(binary), str(config), str(root / "out")],
                text=True,
                capture_output=True,
                timeout=30,
                check=False,
            )
            self.assertEqual(child.returncode, 0, child.stdout + child.stderr)
            result = json.loads((root / "out" / "result.json").read_text())
            self.assertEqual(
                [batch["rows"] for batch in result["seed_batches"]],
                [1000, 1],
                "G must commit1000-row governed batches, retaining the final partial batch",
            )
            self.assertLess(
                result["seed_batches"][0]["after_write_cursor"],
                result["seed_batches"][1]["after_write_cursor"],
            )
            self.assertEqual(result["natural_records"], 1001)
            self.assertEqual(result["lexical_probe"]["ids"], ["l:s30doc-1000"])
            self.assertFalse(result["qualified_dense_fixture"])

    def test_exhausted_whole_cell_allowance_refuses_before_any_seed_store_creation(
        self,
    ):
        binary = Path(os.environ["FATHOMDB_SLICE30_G_BINARY"]).resolve(strict=True)
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            corpus, queries = root / "corpus.jsonl", root / "queries.jsonl"
            corpus.write_text('"alpha needle"\n"beta"\n')
            queries.write_text('"needle"\n')
            config = root / "cell.json"
            config.write_text(
                json.dumps(
                    {
                        "family": "G-seed",
                        "provider": "none",
                        "negative_control": True,
                        "adapter": "sdk",
                        "n": 2,
                        "corpus": str(corpus),
                        "queries": str(queries),
                        "remaining_cell_ms": 0,
                    }
                )
            )
            out = root / "out"
            child = subprocess.run(
                [str(binary), str(config), str(out)],
                text=True,
                capture_output=True,
                timeout=30,
                check=False,
            )
            self.assertFalse(
                (out / "store.sqlite").exists(),
                "zero remaining whole-cell budget must refuse before database preparation",
            )
            self.assertEqual(child.returncode, 1, child.stdout + child.stderr)
            result = json.loads((out / "result.json").read_text())
            self.assertFalse(result["complete"])
            self.assertEqual(result["status"], "NOT_RUN_CAP_TIME")
            self.assertEqual(result["remaining_cell_ms"], 0)
            self.assertFalse(result["qualified_dense_fixture"])

    def test_diagnostic_registered_calls_exclude_an_unrequested_extra_first_call(self):
        binary = Path(os.environ["FATHOMDB_SLICE30_G_BINARY"]).resolve(strict=True)
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            corpus, queries = root / "corpus.jsonl", root / "queries.jsonl"
            corpus.write_text('"alpha needle"\n"beta"\n')
            queries.write_text('"needle"\n"beta"\n')
            seed = root / "seed.json"
            seed.write_text(
                json.dumps(
                    {
                        "family": "G-seed",
                        "provider": "none",
                        "negative_control": True,
                        "adapter": "sdk",
                        "n": 2,
                        "corpus": str(corpus),
                        "queries": str(queries),
                    }
                )
            )
            prepared = subprocess.run(
                [str(binary), str(seed), str(root / "seed")],
                text=True,
                capture_output=True,
                timeout=30,
                check=False,
            )
            self.assertEqual(prepared.returncode, 0, prepared.stdout + prepared.stderr)
            config = root / "cell.json"
            config.write_text(
                json.dumps(
                    {
                        "family": "G-O",
                        "provider": "none",
                        "negative_control": True,
                        "store": str(root / "seed" / "store.sqlite"),
                        "queries": str(queries),
                        "adapters": ["sdk"],
                        "routes": ["text"],
                        "observe": True,
                        "warmup": 0,
                        "samples": 2,
                        "repeat": 0,
                        "record_first_call": False,
                    }
                )
            )
            out = root / "out"
            child = subprocess.run(
                [str(binary), str(config), str(out)],
                text=True,
                capture_output=True,
                timeout=30,
                check=False,
            )
            self.assertEqual(child.returncode, 0, child.stdout + child.stderr)
            result = json.loads((out / "result.json").read_text())
            calls = [
                row
                for trace in result["observation_batches"]
                for row in trace["records"]
                if row["phase"] == "api_text"
            ]
            self.assertEqual(
                len(calls),
                2,
                "diagnostic added an API call outside its registered population",
            )
            self.assertEqual(result["first_call_count"], 0)
            self.assertEqual(result["warmup_count"], 0)
            self.assertEqual(result["sample_count"], 2)
            self.assertEqual(
                [row["ids"] for row in result["samples"]],
                [["l:s30doc-0"], ["l:s30doc-1"]],
            )
            self.assertEqual(
                len((out / "first-calls.jsonl").read_text().splitlines()), 0
            )

    def test_normal_write_driver_replaces_natural_rows_in_two_real_cohorts(self):
        binary = Path(os.environ["FATHOMDB_SLICE30_G_BINARY"]).resolve(strict=True)
        for adapter in ["engine", "sdk"]:
            for route in ["text", "hybrid", "embed"]:
                for batch_size in [1, 10]:
                    with (
                        self.subTest(
                            adapter=adapter, route=route, batch_size=batch_size
                        ),
                        tempfile.TemporaryDirectory() as temporary,
                    ):
                        root = Path(temporary)
                        corpus, queries = root / "corpus.jsonl", root / "queries.jsonl"
                        corpus.write_text(
                            "".join(
                                json.dumps(f"needle body{index}") + "\n"
                                for index in range(10)
                            )
                        )
                        queries.write_text('"needle"\n')
                        seed = root / "seed.json"
                        seed.write_text(
                            json.dumps(
                                {
                                    "family": "G-seed",
                                    "provider": "none",
                                    "negative_control": True,
                                    "adapter": "sdk",
                                    "n": 10,
                                    "corpus": str(corpus),
                                    "queries": str(queries),
                                }
                            )
                        )
                        prepared = subprocess.run(
                            [str(binary), str(seed), str(root / "seed")],
                            text=True,
                            capture_output=True,
                            timeout=30,
                            check=False,
                        )
                        self.assertEqual(
                            prepared.returncode, 0, prepared.stdout + prepared.stderr
                        )
                        store = root / "seed" / "store.sqlite"
                        config = root / "cell.json"
                        config.write_text(
                            json.dumps(
                                {
                                    "family": "G-W",
                                    "provider": "none",
                                    "negative_control": True,
                                    "store": str(store),
                                    "corpus": str(corpus),
                                    "queries": str(queries),
                                    "adapters": [adapter],
                                    "routes": [route],
                                    "warmup": 1,
                                    "samples": 4,
                                    "batch_size": batch_size,
                                    "searches_per_batch": 2,
                                    "record_first_call": False,
                                    "repeat": 0,
                                    "observe": True,
                                }
                            )
                        )
                        out = root / "out"
                        child = subprocess.run(
                            [str(binary), str(config), str(out)],
                            text=True,
                            capture_output=True,
                            timeout=30,
                            check=False,
                        )
                        self.assertEqual(
                            child.returncode, 0, child.stdout + child.stderr
                        )
                        with closing(
                            sqlite3.connect(f"file:{store}?mode=ro", uri=True)
                        ) as connection:
                            history = connection.execute(
                                "SELECT COUNT(*) FROM canonical_nodes"
                            ).fetchone()[0]
                            active = connection.execute(
                                "SELECT COUNT(*) FROM canonical_nodes WHERE superseded_at IS NULL AND state='active'"
                            ).fetchone()[0]
                            notes = connection.execute(
                                "SELECT COUNT(*) FROM canonical_nodes WHERE kind='note'"
                            ).fetchone()[0]
                        self.assertEqual(
                            history,
                            10 + 2 * batch_size,
                            "normal G-W omitted actual natural replacement writes",
                        )
                        self.assertEqual(active, 10)
                        self.assertEqual(notes, 0)
                        result = json.loads((out / "result.json").read_text())
                        self.assertTrue(result["complete"])
                        self.assertEqual(result["batch_count"], 2)
                        self.assertEqual(
                            [row["before_sample"] for row in result["batches"]], [0, 2]
                        )
                        self.assertEqual(
                            [row["rows"] for row in result["batches"]],
                            [batch_size, batch_size],
                        )
                        self.assertEqual(result["sample_count"], 4)
                        self.assertEqual(result["warmup_count"], 1)
                        self.assertEqual(result["first_call_count"], 0)
                        self.assertTrue(
                            all(row["route"] == route for row in result["samples"])
                        )
                        self.assertEqual(len(result["probes"]), 2 * batch_size)
                        self.assertTrue(
                            all(
                                row["marker_current"] and row["point_probe"]["current"]
                                for row in result["probes"]
                            )
                        )
                        self.assertTrue(
                            all(
                                row["point_probe"]["elapsed_ns"] > 0
                                and row["text_probe"]["elapsed_ns"] > 0
                                for row in result["probes"]
                            )
                        )
                        self.assertEqual(
                            len(result["observation_batches"]), 5 + 2 * batch_size
                        )
                        self.assertTrue(
                            all(
                                row["dropped_records"] == 0 and not row["issues"]
                                for row in result["observation_batches"]
                            )
                        )
                        self.assertEqual(
                            len((out / "batches.jsonl").read_text().splitlines()), 2
                        )
                        self.assertEqual(
                            len(
                                (out / "g-marker-probes.jsonl").read_text().splitlines()
                            ),
                            2 * batch_size,
                        )

    def test_write_cohorts_report_adjacent_public_readiness_separately_from_query_authority(
        self,
    ):
        binary = Path(os.environ["FATHOMDB_SLICE30_G_BINARY"]).resolve(strict=True)
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            corpus, queries = root / "corpus.jsonl", root / "queries.jsonl"
            corpus.write_text(
                "".join(json.dumps(f"needle body{index}") + "\n" for index in range(10))
            )
            queries.write_text('"needle"\n')
            seed = root / "seed.json"
            seed.write_text(
                json.dumps(
                    {
                        "family": "G-seed",
                        "provider": "none",
                        "negative_control": True,
                        "adapter": "sdk",
                        "n": 10,
                        "corpus": str(corpus),
                        "queries": str(queries),
                    }
                )
            )
            prepared = subprocess.run(
                [str(binary), str(seed), str(root / "seed")],
                text=True,
                capture_output=True,
                timeout=30,
                check=False,
            )
            self.assertEqual(prepared.returncode, 0, prepared.stdout + prepared.stderr)
            config = root / "cell.json"
            config.write_text(
                json.dumps(
                    {
                        "family": "G-W",
                        "provider": "none",
                        "negative_control": True,
                        "store": str(root / "seed" / "store.sqlite"),
                        "corpus": str(corpus),
                        "queries": str(queries),
                        "adapters": ["sdk"],
                        "routes": ["text"],
                        "warmup": 0,
                        "samples": 4,
                        "batch_size": 1,
                        "searches_per_batch": 2,
                        "repeat": 0,
                        "observe": False,
                        "record_first_call": False,
                    }
                )
            )
            out = root / "out"
            child = subprocess.run(
                [str(binary), str(config), str(out)],
                text=True,
                capture_output=True,
                timeout=30,
                check=False,
            )
            self.assertEqual(child.returncode, 0, child.stdout + child.stderr)
            result = json.loads((out / "result.json").read_text())
            self.assertEqual(len(result["batches"]), 2)
            for batch in result["batches"]:
                ready = batch.get("adjacent_readiness", {})
                self.assertEqual(
                    ready.get("pending_count"),
                    0,
                    "actual inert no-provider readiness must be recorded, not missing",
                )
                self.assertTrue(ready["available"])
                self.assertFalse(ready["usable_embedder"])
                self.assertGreater(ready["elapsed_ns"], 0)
                self.assertEqual(
                    ready["observation_scope"],
                    "adjacent public readiness; not query snapshot",
                )
                self.assertGreater(batch["after_write_cursor"], 0)
            self.assertEqual(result["observation_batches"], [])

    def test_diagnostic_filter_is_forwarded_to_actual_core_and_sdk_search_routes(self):
        binary = Path(os.environ["FATHOMDB_SLICE30_G_BINARY"]).resolve(strict=True)
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            corpus, queries = root / "corpus.jsonl", root / "queries.jsonl"
            corpus.write_text('"alpha needle"\n"beta"\n')
            queries.write_text('"needle"\n')
            seed = root / "seed.json"
            seed.write_text(
                json.dumps(
                    {
                        "family": "G-seed",
                        "provider": "none",
                        "negative_control": True,
                        "adapter": "sdk",
                        "n": 2,
                        "corpus": str(corpus),
                        "queries": str(queries),
                    }
                )
            )
            prepared = subprocess.run(
                [str(binary), str(seed), str(root / "seed")],
                text=True,
                capture_output=True,
                timeout=30,
                check=False,
            )
            self.assertEqual(prepared.returncode, 0, prepared.stdout + prepared.stderr)
            config = root / "cell.json"
            config.write_text(
                json.dumps(
                    {
                        "family": "G-O",
                        "provider": "none",
                        "negative_control": True,
                        "store": str(root / "seed" / "store.sqlite"),
                        "queries": str(queries),
                        "adapters": ["engine", "sdk"],
                        "routes": ["text", "hybrid"],
                        "warmup": 0,
                        "samples": 1,
                        "repeat": 0,
                        "observe": True,
                        "record_first_call": False,
                        "diagnostic_filter_kind": "note",
                    }
                )
            )
            out = root / "out"
            child = subprocess.run(
                [str(binary), str(config), str(out)],
                text=True,
                capture_output=True,
                timeout=30,
                check=False,
            )
            self.assertEqual(child.returncode, 0, child.stdout + child.stderr)
            result = json.loads((out / "result.json").read_text())
            self.assertEqual(len(result["samples"]), 4)
            self.assertTrue(
                all(row["ids"] == [] for row in result["samples"]),
                "normal diagnostic silently discarded the kind filter",
            )
            self.assertTrue(
                all(
                    row["ok"] and row["returned_hits"] == 0 for row in result["samples"]
                )
            )
            self.assertEqual(len(result["observation_batches"]), 4)
            self.assertEqual(result["diagnostic_options"]["filter_kind"], "note")

    def test_normal_future_source_views_bind_membership_and_same_call_authority(self):
        binary = Path(os.environ["FATHOMDB_SLICE30_G_BINARY"]).resolve(strict=True)
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            fixture = root / "fixture.json"
            fixture.write_text(
                json.dumps(
                    {
                        "family": "G-source-fixture",
                        "provider": "none",
                        "negative_control": True,
                        "adapter": "sdk",
                    }
                )
            )
            prepared = subprocess.run(
                [str(binary), str(fixture), str(root / "fixture")],
                text=True,
                capture_output=True,
                timeout=30,
                check=False,
            )
            self.assertEqual(prepared.returncode, 0, prepared.stdout + prepared.stderr)
            subject = json.loads((root / "fixture" / "result.json").read_text())
            self.assertFalse(subject["natural_lme_fixture"])
            boundary = subject["boundary_epoch_s"]
            queries = root / "queries.jsonl"
            queries.write_text('"gderivedneedle"\n')
            config = root / "cell.json"
            config.write_text(
                json.dumps(
                    {
                        "family": "G-O",
                        "provider": "none",
                        "negative_control": True,
                        "store": str(root / "fixture" / "store.sqlite"),
                        "queries": str(queries),
                        "adapters": ["engine", "sdk"],
                        "routes": ["text", "hybrid"],
                        "warmup": 0,
                        "samples": 2,
                        "repeat": 0,
                        "observe": True,
                        "record_first_call": False,
                        "diagnostic_valid_as_of_sequence": [boundary - 1, boundary],
                    }
                )
            )
            out = root / "out"
            child = subprocess.run(
                [str(binary), str(config), str(out)],
                text=True,
                capture_output=True,
                timeout=30,
                check=False,
            )
            self.assertEqual(child.returncode, 0, child.stdout + child.stderr)
            result = json.loads((out / "result.json").read_text())
            self.assertEqual(len(result["samples"]), 8)
            for index in range(0, 8, 2):
                before, after = result["samples"][index : index + 2]
                self.assertEqual(
                    ["l:g-derived" in before["ids"], "l:g-derived" in after["ids"]],
                    [True, False],
                    "normal diagnostic discarded the explicit future view",
                )
                captures = []
                for row, trace, time in zip(
                    [before, after],
                    result["observation_batches"][index : index + 2],
                    [boundary - 1, boundary],
                ):
                    facts = [
                        event["facts"]
                        for event in trace["records"]
                        if event["phase"] == "observer_snapshot_capture"
                        and event["status"] == "ok"
                    ]
                    self.assertEqual(len(facts), 1)
                    self.assertEqual(facts[0]["effective_at_epoch_s"], time)
                    self.assertEqual(facts[0]["validity_binding_epoch_s"], time)
                    self.assertEqual(
                        facts[0]["projection_cursor"], row["projection_cursor"]
                    )
                    self.assertEqual(trace["dropped_records"], 0)
                    captures.append(facts[0])
                for key in [
                    "visibility_generation",
                    "visibility_nonce",
                    "dependency_generation",
                ]:
                    self.assertEqual(
                        captures[0][key],
                        captures[1][key],
                        "no intervening write in source views",
                    )

    def test_actual_open_report_device_absence_and_close_outcomes_are_retained(self):
        binary = Path(os.environ["FATHOMDB_SLICE30_G_BINARY"]).resolve(strict=True)
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            corpus, queries = root / "corpus.jsonl", root / "queries.jsonl"
            corpus.write_text('"alpha needle"\n"beta"\n')
            queries.write_text('"needle"\n')
            seed = root / "seed.json"
            seed.write_text(
                json.dumps(
                    {
                        "family": "G-seed",
                        "provider": "none",
                        "negative_control": True,
                        "adapter": "sdk",
                        "n": 2,
                        "corpus": str(corpus),
                        "queries": str(queries),
                    }
                )
            )
            prepared = subprocess.run(
                [str(binary), str(seed), str(root / "seed")],
                text=True,
                capture_output=True,
                timeout=30,
                check=False,
            )
            self.assertEqual(prepared.returncode, 0, prepared.stdout + prepared.stderr)
            config = root / "cell.json"
            config.write_text(
                json.dumps(
                    {
                        "family": "G-R",
                        "provider": "none",
                        "negative_control": True,
                        "store": str(root / "seed" / "store.sqlite"),
                        "queries": str(queries),
                        "adapters": ["engine", "sdk"],
                        "routes": ["text"],
                        "warmup": 0,
                        "samples": 1,
                        "repeat": 0,
                        "observe": False,
                        "record_first_call": False,
                    }
                )
            )
            out = root / "out"
            with subprocess.Popen(
                [str(binary), str(config), str(out)],
                text=True,
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
            ) as child:
                try:
                    stdout, stderr = child.communicate(timeout=30)
                except subprocess.TimeoutExpired:
                    child.kill()
                    child.communicate()
                    raise
                self.assertEqual(child.returncode, 0, stdout + stderr)
                actual_pid = child.pid
            result = json.loads((out / "result.json").read_text())
            self.assertEqual(
                len(result.get("open_reports", [])),
                2,
                "normal G driver discarded actual public open/device reports",
            )
            self.assertEqual(
                [row["adapter"] for row in result["open_reports"]], ["engine", "sdk"]
            )
            for report in result["open_reports"]:
                self.assertTrue(report["available"])
                self.assertEqual(report["pid"], actual_pid)
                self.assertEqual(Path(report["executable"]).resolve(), binary)
                self.assertEqual(report["schema_version_after"], 40)
                self.assertEqual(report["requested_provider"], "none")
                self.assertIsNone(report["embedder_device_resolution"])
                self.assertIsNone(report["embedder_download_ms"])
            self.assertEqual(len(result["close_outcomes"]), 2)
            self.assertTrue(
                all(
                    row["status"] == "ok" and row["elapsed_ns"] > 0
                    for row in result["close_outcomes"]
                )
            )
            prepared_result = json.loads((root / "seed" / "result.json").read_text())
            self.assertTrue(prepared_result["open_report"]["available"])
            self.assertTrue(prepared_result["reopen_report"]["available"])
            self.assertGreater(prepared_result["reopen_close_ns"], 0)


class GStoredSpanBindingTests(unittest.TestCase):
    def test_normal_seed_step_retains_readonly_stored_span_witness_after_close(self):
        from g_driver import run_program_step
        import time

        binary = Path(os.environ["FATHOMDB_SLICE30_G_BINARY"]).resolve(strict=True)
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            corpus, queries = root / "corpus.jsonl", root / "queries.jsonl"
            corpus.write_text('"alpha needle"\n"βeta雪"\n')
            queries.write_text('"needle"\n')
            config = {
                "family": "G-seed",
                "provider": "none",
                "negative_control": True,
                "adapter": "sdk",
                "n": 2,
                "corpus": str(corpus),
                "queries": str(queries),
            }
            step = run_program_step(
                [str(binary)], config, root / "native", time.monotonic_ns() + 30 * 10**9
            )
            self.assertTrue(step["complete"], step)
            self.assertFalse(step["result"]["qualified_dense_fixture"])
            self.assertEqual(step["result"]["natural_records"], 2)
            expected = {
                "span_count": 0,
                "spans": [],
                "full_body_spans": 0,
                "partial_body_spans": 0,
                "unknown_coverage_spans": 0,
                "body_bytes": 0,
                "known_covered_bytes": None,
            }
            self.assertEqual(
                step.get("span_coverage"),
                expected,
                "closed native seed's actual stored-span witness was not retained",
            )
            with closing(
                sqlite3.connect(
                    (root / "native" / "store.sqlite").as_uri() + "?mode=ro", uri=True
                )
            ) as connection:
                self.assertEqual(
                    connection.execute(
                        "SELECT COUNT(*) FROM _fathomdb_vector_spans"
                    ).fetchone()[0],
                    0,
                )


if __name__ == "__main__":
    unittest.main()
