"""Characterize the installed Python-facing boundary before SDK decomposition."""

from __future__ import annotations

import hashlib
import importlib.util
import inspect
import json
from pathlib import Path

import fathomdb
from fathomdb import admin, errors, graph, read
from fathomdb import engine as engine_module

BASELINE = (
    Path(__file__).resolve().parents[3]
    / "src/python/tests/fixtures/pre-move-python-surface.json"
)
# Deliberate public additions after the frozen Slice 130 baseline. The
# baseline never changes; each later addition is declared and reviewed here.
ADDITIONS = Path(__file__).resolve().parent / "python_surface_additions.json"

# Approved later public surface (agent-access Block 1, 2026-10-18): EP-03
# `embedder_overloaded` degradations and EP-17 match-centred snippets.
EP03_EP17_EXPORTS = {
    "ArmDegradation",
    "DegradationReason",
    "SnippetAnchor",
    "SnippetOptions",
    "SnippetV1",
    "snippet_for",
}
# Declared in `fathomdb.types` and re-exported at the package root.
EP03_EP17_TYPE_DECLARATIONS = (
    ("ArmDegradation", "python-class", "@dataclass(frozen=True) class ArmDegradation"),
    ("ArmDegradation.arm", "python-attribute", "arm: SoftFallbackBranch"),
    ("ArmDegradation.reason", "python-attribute", "reason: DegradationReason"),
    (
        "DegradationReason",
        "python-value",
        "DegradationReason = Literal['embedder_overloaded']",
    ),
    (
        "SearchExpandResult.degradations",
        "python-attribute",
        "degradations: list[ArmDegradation] | None = None",
    ),
    (
        "SearchResult.degradations",
        "python-attribute",
        "degradations: list[ArmDegradation] | None = None",
    ),
    ("SearchResult.snippets", "python-attribute", "snippets: list[SnippetV1] | None = None"),
    ("SnippetAnchor", "python-value", "SnippetAnchor = Literal['whole', 'match', 'start']"),
    ("SnippetOptions", "python-class", "@dataclass(frozen=True) class SnippetOptions"),
    ("SnippetOptions.__post_init__", "python-method", "def __post_init__(self) -> None"),
    ("SnippetOptions.head_bytes", "python-attribute", "head_bytes: int = 0"),
    ("SnippetOptions.highlights", "python-attribute", "highlights: bool = False"),
    ("SnippetOptions.max_bytes", "python-attribute", "max_bytes: int = 300"),
    ("SnippetOptions.max_point_queries", "python-attribute", "max_point_queries: int = 20"),
    ("SnippetOptions.max_windows", "python-attribute", "max_windows: int = 1"),
    ("SnippetV1", "python-class", "@dataclass(frozen=True) class SnippetV1"),
    ("SnippetV1.anchor", "python-attribute", "anchor: SnippetAnchor"),
    ("SnippetV1.cut", "python-attribute", "cut: bool = False"),
    (
        "SnippetV1.highlights",
        "python-attribute",
        "highlights: list[tuple[int, int]] = field(default_factory=list)",
    ),
    (
        "SnippetV1.spans",
        "python-attribute",
        "spans: list[tuple[int, int]] = field(default_factory=list)",
    ),
    ("SnippetV1.text", "python-attribute", "text: str"),
    (
        "SnippetV1.windows",
        "python-attribute",
        "windows: list[tuple[int, int]] = field(default_factory=list)",
    ),
)
EP17_SNIPPET_FOR = (
    "def snippet_for(body: str, spans: Sequence[tuple[int, int]], "
    "options: SnippetOptions | None=None) -> SnippetV1"
)
EP17_SNIPPET_METHODS = ("search", "search_frozen", "search_text_only")
EP17_SNIPPET_PARAMETER = ", snippet: SnippetOptions | None=None) -> SearchResult"
# Each (current, historical) pair is an exact Block 1 edit to the native stub.
EP03_EP17_STUB_EDITS = (
    (
        "class ArmDegradation:\n    arm: str\n    reason: str\n\n",
        "",
    ),
    (
        "    explanation: Explanation | None\n"
        "    # None when no bounded degradation cause is reported.\n"
        "    degradations: list[ArmDegradation] | None\n"
        "    # EP-17: one per hit when the search passed `snippet`; None otherwise.\n"
        "    snippets: list[SnippetV1] | None\n"
        "\n"
        "class SnippetV1:\n"
        "    # UTF-8 byte offsets: windows/spans into the body, highlights into text.\n"
        "    text: str\n"
        '    # "whole" | "match" | "start"\n'
        "    anchor: str\n"
        "    windows: list[tuple[int, int]]\n"
        "    spans: list[tuple[int, int]]\n"
        "    highlights: list[tuple[int, int]]\n"
        "    cut: bool\n",
        "    explanation: Explanation | None\n",
    ),
    (
        "        limit: int = ...,\n"
        "        snippet: object | None = ...,\n"
        "    ) -> SearchResult: ...\n"
        "    def search_with_evidence(\n",
        "        limit: int = ...,\n    ) -> SearchResult: ...\n    def search_with_evidence(\n",
    ),
    (
        "        limit: int = ...,\n"
        "        # EP-17: a `fathomdb.SnippetOptions` (read by attribute).\n"
        "        snippet: object | None = ...,\n",
        "        limit: int = ...,\n",
    ),
    (
        "    # EP-17: `snippet` is a `fathomdb.SnippetOptions` (read by attribute).\n"
        "    def search_text_only(\n"
        "        self, query: str, view: ReadView | None = ..., limit: int = ..., *,\n"
        "        source_type: str | None = ..., kind: str | None = ...,\n"
        "        created_after: int | None = ..., status: str | None = ...,\n"
        "        attributes: list[tuple[str, str]] | None = ...,\n"
        "        snippet: object | None = ...,\n"
        "    ) -> SearchResult: ...\n",
        "    def search_text_only(\n"
        "        self, query: str, view: ReadView | None = ..., limit: int = ...\n"
        "    ) -> SearchResult: ...\n",
    ),
    (
        "    all_logical_ids: list[str]\n"
        "    # None when no bounded search degradation cause is reported.\n"
        "    degradations: list[ArmDegradation] | None\n",
        "    all_logical_ids: list[str]\n",
    ),
    (
        "def snippet_for(\n"
        "    body: str,\n"
        "    spans: list[tuple[int, int]],\n"
        "    options: object,\n"
        ") -> SnippetV1:\n"
        '    """EP-17 pure selector; `options` is a `fathomdb.SnippetOptions`.\n'
        "\n"
        "    Spans that do not fit u32 are ignored; option values are saturated into\n"
        "    their field types and clamped into range. Never raises for valid types.\n"
        '    """\n'
        "    ...\n"
        "\n",
        "",
    ),
)


def test_package_boundary_matches_pre_move_baseline() -> None:
    baseline = json.loads(BASELINE.read_text())
    baseline_exports = {row["path"] for row in baseline["python_package_exports"]}
    assert len(baseline_exports) == 119
    # Top-level additions since the frozen baseline come from the same
    # reviewed registry the declaration test uses: paths exactly `fathomdb.<name>`.
    additions = json.loads(ADDITIONS.read_text())
    added_exports = {
        path.removeprefix("fathomdb.")
        for path in (entry["declaration"]["path"] for entry in additions["additions"])
        if path.count(".") == 1 and path.startswith("fathomdb.")
    }
    assert not added_exports & baseline_exports
    assert not (baseline_exports | added_exports) & EP03_EP17_EXPORTS
    expected_exports = baseline_exports | added_exports | EP03_EP17_EXPORTS
    assert len(fathomdb.__all__) == len(expected_exports) == (
        119 + len(added_exports) + len(EP03_EP17_EXPORTS)
    )
    assert set(fathomdb.__all__) == expected_exports
    for name in expected_exports:
        assert getattr(fathomdb, name) is not None

    assert fathomdb.Engine is engine_module.Engine
    assert fathomdb.read is read
    assert fathomdb.graph is graph
    assert fathomdb.admin is admin
    assert fathomdb.errors is errors
    assert fathomdb.FrozenReadError is errors.FrozenReadError
    assert fathomdb.EvidenceError is errors.EvidenceError
    assert fathomdb.GraphExpansionError is errors.GraphExpansionError
    assert fathomdb.DependencyTraceError is errors.DependencyTraceError
    assert str(inspect.signature(fathomdb.Engine.search)) == (
        "(self, query: 'str', filter: 'SearchFilter | Filter | None' = None, *, "
        "rerank_depth: 'int' = 0, use_graph_arm: 'bool' = False, "
        "alpha: 'float | None' = None, pool_n: 'int | None' = None, "
        "explain: 'bool' = False, view: 'ReadView | None' = None, "
        "limit: 'int' = 10, snippet: 'SnippetOptions | None' = None, "
        "graph_seed: 'GraphSeedMode' = 'graph_fts', graph_seed_k: 'int' = 10, "
        "graph_edge_kinds: 'Sequence[str] | None' = None, "
        "graph_edge_predicates: 'Sequence[PropertyPredicate] | None' = None, "
        "hints: 'bool' = False) -> 'SearchResult'"
    )


def test_candidate_sources_are_from_this_checkout() -> None:
    checkout = Path(__file__).resolve().parents[3]
    assert Path(fathomdb.__file__).resolve().is_relative_to(checkout)
    assert Path(inspect.getfile(fathomdb.Engine)).resolve().is_relative_to(checkout)


def test_python_declarations_match_pre_move_baseline_with_approved_deltas() -> None:
    checkout = Path(__file__).resolve().parents[3]
    package = checkout / "src/python/fathomdb"
    spec = importlib.util.spec_from_file_location(
        "slice130_surface_comparator", checkout / "dev/tools/surface_comparator.py"
    )
    assert spec is not None and spec.loader is not None
    comparator = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(comparator)

    sources = {
        path.relative_to(package).as_posix(): path.read_text() for path in package.rglob("*.py")
    }
    baseline = json.loads(BASELINE.read_text())
    additions = json.loads(ADDITIONS.read_text())
    declared = [entry["declaration"] for entry in additions["additions"]]
    declarations = comparator.parse_python_wrappers(sources)
    baseline_declarations = baseline["python_wrapper_declarations"]
    expected = {row["path"]: row for row in baseline_declarations}
    assert len(baseline_declarations) == len(expected) == 1131

    # The frozen baseline is historical; each release delta stays explicit.
    for path_name in ("fathomdb.Engine.search_frozen", "fathomdb.engine.Engine.search_frozen"):
        old = expected[path_name]
        assert "pool_n: int=0" in old["signature"]
        expected[path_name] = {
            **old,
            "signature": old["signature"].replace("pool_n: int=0", "pool_n: int | None=None"),
        }
    # D28-14 extends only the direct-body filter keyword; preserve both aliases.
    text_signature = (
        "def search_text_only(self, query: str, view: ReadView | None=None, *, "
        "limit: int=10) -> SearchResult"
    )
    filtered_text_signature = (
        "def search_text_only(self, query: str, view: ReadView | None=None, *, "
        "limit: int=10, filter: SearchFilter | None=None) -> SearchResult"
    )
    for namespace in ("fathomdb", "fathomdb.engine"):
        path_name = f"{namespace}.Engine.search_text_only"
        old = expected[path_name]
        assert old["signature"] == text_signature
        expected[path_name] = {**old, "signature": filtered_text_signature}
    expected["fathomdb.errors.DependencyTraceError"] = {
        "kind": "python-value",
        "path": "fathomdb.errors.DependencyTraceError",
        "signature": "DependencyTraceError = _DependencyTraceError",
    }
    search_expand_row = expected["fathomdb.graph.search_expand"]
    assert "search_limit: int=10)" in search_expand_row["signature"]
    expected["fathomdb.graph.search_expand"] = {
        **search_expand_row,
        "signature": search_expand_row["signature"].replace(
            "search_limit: int=10)",
            "search_limit: int=10, view: ReadView | None=None)",
        ),
    }
    version_row = expected["fathomdb.__version__"]
    assert version_row["signature"] == "__version__ = '0.8.26'"
    release_version = json.loads((checkout / "src/ts/package.json").read_text())["version"]
    expected["fathomdb.__version__"] = {
        **version_row,
        "signature": f"__version__ = {release_version!r}",
    }
    for declaration in declared:
        assert declaration["path"] not in expected
        expected[declaration["path"]] = declaration
    for prefix in ("fathomdb.Engine.", "fathomdb.engine.Engine."):
        for method in EP17_SNIPPET_METHODS:
            old = expected[prefix + method]
            assert old["signature"].count(") -> SearchResult") == 1
            expected[prefix + method] = {
                **old,
                "signature": old["signature"].replace(") -> SearchResult", EP17_SNIPPET_PARAMETER),
            }
        # 0.8.31 Slice 30 + Slice 50: opt-in graph-arm seeding & edge filtering kwargs
        # plus opt-in agent search hints kwarg on search and search_frozen
        # (never on search_text_only).
        graph_arm_params = (
            ", graph_seed: GraphSeedMode='graph_fts', graph_seed_k: int=10, "
            "graph_edge_kinds: Sequence[str] | None=None, "
            "graph_edge_predicates: Sequence[PropertyPredicate] | None=None, "
            "hints: bool=False) -> SearchResult"
        )
        for method in ("search", "search_frozen"):
            old = expected[prefix + method]
            assert old["signature"].count(") -> SearchResult") == 1
            expected[prefix + method] = {
                **old,
                "signature": old["signature"].replace(") -> SearchResult", graph_arm_params),
            }
    for suffix, kind, signature in EP03_EP17_TYPE_DECLARATIONS:
        for path in (f"fathomdb.{suffix}", f"fathomdb.types.{suffix}"):
            assert path not in expected
            expected[path] = {"kind": kind, "path": path, "signature": signature}
    # Slice70 extends only the two public reason aliases; preserve the frozen inputs.
    for path_name in ("fathomdb.DegradationReason", "fathomdb.types.DegradationReason"):
        old_row = {
            "kind": "python-value",
            "path": path_name,
            "signature": "DegradationReason = Literal['embedder_overloaded']",
        }
        assert expected[path_name] == old_row
        expected[path_name] = {
            **old_row,
            "signature": (
                "DegradationReason = Literal['embedder_absent', 'embedder_timeout', "
                "'embedder_overloaded']"
            ),
        }
    assert "fathomdb.snippet_for" not in expected
    expected["fathomdb.snippet_for"] = {
        "kind": "python-function",
        "path": "fathomdb.snippet_for",
        "signature": EP17_SNIPPET_FOR,
    }

    # Owner seq-359 replaces attached-but-refused engines with typed failed opens.
    provider_removals = {
        f"{namespace}.Engine.{name}": {
            "kind": "python-method",
            "path": f"{namespace}.Engine.{name}",
            "signature": signature,
        }
        for namespace in ("fathomdb", "fathomdb.engine")
        for name, signature in (
            ("dense_disabled", "def dense_disabled(self) -> bool"),
            ("dense_disabled_reason", "def dense_disabled_reason(self) -> str | None"),
            ("vector_equivalence_refusal_count", "def vector_equivalence_refusal_count(self) -> int"),
        )
    }
    for name, signature in (
        ("dense_disabled", "dense_disabled: bool = False"),
        ("dense_disabled_reason", "dense_disabled_reason: str | None = None"),
    ):
        path_name = f"fathomdb.types.OpenReport.{name}"
        provider_removals[path_name] = {
            "kind": "python-attribute", "path": path_name, "signature": signature,
        }
    assert len(provider_removals) == 8
    for path_name, old_row in provider_removals.items():
        assert expected.pop(path_name) == old_row

    # CI23 replaces only the six old flat witness fields with the tagged union.
    witness_removals = {
        f"{namespace}.GpuAllocationWitness.{name}": {
            "kind": "python-attribute",
            "path": f"{namespace}.GpuAllocationWitness.{name}",
            "signature": f"{name}: {annotation}",
        }
        for namespace in ("fathomdb", "fathomdb.types")
        for name, annotation in (
            ("sole_gpu_consumer_precondition", "str"),
            ("control_allocation_request_bytes", "int"),
            ("control_block_count", "int"),
            ("control_free_before_bytes", "int"),
            ("control_free_after_bytes", "int"),
            ("control_delta_bytes", "int"),
        )
    }
    assert len(witness_removals) == 12
    for path_name, old_row in witness_removals.items():
        assert expected.pop(path_name) == old_row

    provider_literals = {
        "EmbeddingReadinessState": (
            "Literal['ready', 'processing', 'deferred', 'blocked']",
            "Literal['ready', 'processing', 'blocked']",
        ),
        "ProjectionReadinessV1": (
            "Literal['ready', 'processing', 'blocked', 'deferred', 'degraded']",
            "Literal['ready', 'processing', 'blocked', 'degraded']",
        ),
        "ProjectionRuntimeStateV1": (
            "Literal['absent', 'usable', 'refused']", "Literal['absent', 'usable']",
        ),
        "ProjectionRuntimeUnavailabilityReason": (
            "Literal['none', 'no_runtime', 'vector_equivalence_disabled']",
            "Literal['none', 'no_runtime']",
        ),
    }
    assert len(provider_literals) == 4
    for name, (old_literal, new_literal) in provider_literals.items():
        path_name = f"fathomdb.{name}"
        old_row = {
            "kind": "python-value", "path": path_name, "signature": f"{name} = {old_literal}",
        }
        assert expected[path_name] == old_row
        expected[path_name] = {**old_row, "signature": f"{name} = {new_literal}"}
    verification_error = {
        "kind": "python-value",
        "path": "fathomdb.errors.VectorVerificationError",
        "signature": "VectorVerificationError = _VectorVerificationError",
    }
    assert verification_error["path"] not in expected
    expected[verification_error["path"]] = verification_error
    # 0.8.32 Slice 40 WP-40A1 (Gate1-D9 Option B2-strict): strictly typed ProjectionTarget
    # on Engine.configure_projections drop and ProjectionDelta.{built,dropped,deferred}.
    for namespace in ("fathomdb", "fathomdb.engine"):
        path_name = f"{namespace}.Engine.configure_projections"
        old = expected[path_name]
        assert old["signature"] == (
            "def configure_projections(self, specs: list[ProjectionSpec], "
            "drop: list[str] | None=None) -> ProjectionDelta"
        )
        expected[path_name] = {
            **old,
            "signature": (
                "def configure_projections(self, specs: list[ProjectionSpec], "
                "drop: list[ProjectionTarget] | None=None) -> ProjectionDelta"
            ),
        }
    for attr_name in ("built", "dropped", "deferred"):
        path_name = f"fathomdb.ProjectionDelta.{attr_name}"
        old = expected[path_name]
        assert old["signature"] == f"{attr_name}: list[str]"
        expected[path_name] = {**old, "signature": f"{attr_name}: list[ProjectionTarget]"}
    # 0.8.32 Slice 40 WP-40A2 (Pin C): EP-07 create_if_missing on Engine.open and
    # PutLatestStateActuationV1 in ActuationOperationV1.
    for namespace in ("fathomdb", "fathomdb.engine"):
        path_name = f"{namespace}.Engine.open"
        old = expected[path_name]
        assert old["signature"] == (
            "@classmethod def open(cls, path: str, *, config: EngineConfig | None=None, "
            "use_default_embedder: bool=False, **engine_config: Any) -> 'Engine'"
        )
        expected[path_name] = {
            **old,
            "signature": (
                "@classmethod def open(cls, path: str, *, config: EngineConfig | None=None, "
                "use_default_embedder: bool=False, create_if_missing: bool=True, "
                "migrate: bool=False, migrate_backup_dir: str | os.PathLike[str] | None=None, "
                "**engine_config: Any) -> 'Engine'"
            ),
        }
    actuation_op_row = expected["fathomdb.ActuationOperationV1"]
    assert actuation_op_row["signature"] == (
        "ActuationOperationV1 = Union[PutCanonicalNodeActuationV1, PutDerivedNodeActuationV1, "
        "PutDerivedEdgeActuationV1, RegisterSourceDependencyActuationV1, "
        "TransitionLifecycleActuationV1]"
    )
    expected["fathomdb.ActuationOperationV1"] = {
        **actuation_op_row,
        "signature": (
            "ActuationOperationV1 = Union[PutCanonicalNodeActuationV1, PutDerivedNodeActuationV1, "
            "PutDerivedEdgeActuationV1, RegisterSourceDependencyActuationV1, "
            "TransitionLifecycleActuationV1, PutLatestStateActuationV1]"
        ),
    }
    observed = {row["path"]: row for row in declarations}
    assert len(declarations) == len(observed) == len(expected) == (
        1132 + len(declared) - 8 + 1 - 12 + 2 * len(EP03_EP17_TYPE_DECLARATIONS) + 1
    )
    assert observed == expected

    stub = (package / "_fathomdb.pyi").read_text()
    # Reverse the approved 0.8.34 Slice 20 (HITL-1) Engine.open & MigrationError stub deltas.
    slice20_migrate_stub = (
        "        create_if_missing: bool = ...,\n"
        "        migrate: bool = ...,\n"
        "        migrate_backup_dir: str | None = ...,\n"
    )
    assert stub.count(slice20_migrate_stub) == 1
    stub = stub.replace(slice20_migrate_stub, "        create_if_missing: bool = ...,\n", 1)
    slice20_migration_err_stub = (
        "class MigrationError(EngineError):\n"
        "    schema_version_before: int\n"
        "    schema_version_current: int\n"
        "    step_id: int\n"
        "    def __init__(\n"
        "        self,\n"
        "        *args: Any,\n"
        "        schema_version_before: int = ...,\n"
        "        schema_version_current: int = ...,\n"
        "        step_id: int = ...,\n"
        "    ) -> None: ...\n"
    )
    assert stub.count(slice20_migration_err_stub) == 1
    stub = stub.replace(slice20_migration_err_stub, "class MigrationError(EngineError): ...\n", 1)
    # Reverse the approved 0.8.32 Slice 40 WP-40A2 (Pin C) native stub edits before WP-40A1.
    slice40_wp40a2_stub_edits = (
        (
            "\nclass VisibilityStateV1:\n"
            "    schema_version: int\n"
            "    database_id: str\n"
            "    generation: int\n"
            "    nonce: str\n"
            "    canonical_write_boundary: int\n"
            "    projection_cursor: int\n",
            "",
        ),
        (
            "    @staticmethod\n"
            "    def open(\n"
            "        path: str,\n"
            "        use_default_embedder: bool = ...,\n"
            "        config: dict[str, Any] | None = ...,\n"
            "        create_if_missing: bool = ...,\n"
            '    ) -> "Engine": ...\n',
            "    @staticmethod\n"
            "    def open(\n"
            "        path: str,\n"
            "        use_default_embedder: bool = ...,\n"
            "        config: dict[str, Any] | None = ...,\n"
            '    ) -> "Engine": ...\n',
        ),
        (
            "def read_visibility_state(engine: Engine) -> VisibilityStateV1: ...\n",
            "",
        ),
        (
            "\nclass DatabaseNotFoundError(EngineError):\n"
            "    path: str | None\n"
            "    def __init__(self, *args: Any, path: str | None = ...) -> None: ...\n",
            "",
        ),
    )
    for current, previous in slice40_wp40a2_stub_edits:
        assert stub.count(current) == 1
        stub = stub.replace(current, previous, 1)
    # Reverse the approved 0.8.32 Slice 40 WP-40A1 (Gate1-D9) native stub edits before Slice 50.
    slice40_wp40a1_stub_edits = (
        (
            "class ProjectionTarget:\n"
            "    name: str\n"
            '    entity_class: Literal["node", "edge"]\n'
            "    def __init__(\n"
            "        self,\n"
            "        name: str,\n"
            "        entity_class: str = ...,\n"
            "    ) -> None: ...\n\n"
            "class ProjectionDelta:\n"
            "    built: list[ProjectionTarget]\n"
            "    dropped: list[ProjectionTarget]\n"
            "    deferred: list[ProjectionTarget]\n"
            "    unchanged: bool\n"
            "    # 0.8.20 Slice 22 (R-20-VC / TC-67) — node KINDS (not attribute names) the\n"
            "    # vector writer can never commit. Empty, never absent.\n"
            "    vector_unsupported_kinds: list[str]\n\n"
            "class ProjectionRuntimeStatusEntry:\n"
            "    name: str\n"
            '    entity_class: Literal["node", "edge"]\n'
            "    dense_readiness: ProjectionStatusDenseReadiness\n",
            "class ProjectionDelta:\n"
            "    built: list[str]\n"
            "    dropped: list[str]\n"
            "    deferred: list[str]\n"
            "    unchanged: bool\n"
            "    # 0.8.20 Slice 22 (R-20-VC / TC-67) — node KINDS (not attribute names) the\n"
            "    # vector writer can never commit. Empty, never absent.\n"
            "    vector_unsupported_kinds: list[str]\n\n"
            "class ProjectionRuntimeStatusEntry:\n"
            "    name: str\n"
            "    dense_readiness: ProjectionStatusDenseReadiness\n",
        ),
        (
            "def configure_projections(\n"
            "    engine: Engine,\n"
            "    specs: list[ProjectionSpec],\n"
            "    drop: list[ProjectionTarget] | None = ...,\n"
            ") -> ProjectionDelta: ...\n",
            "def configure_projections(\n"
            "    engine: Engine, specs: list[ProjectionSpec], drop: list[str] | None = ...\n"
            ") -> ProjectionDelta: ...\n",
        ),
    )
    for new_text, old_text in slice40_wp40a1_stub_edits:
        assert stub.count(new_text) == 1, f"missing Slice 40 WP-40A1 stub edit: {new_text!r}"
        stub = stub.replace(new_text, old_text, 1)
    # Reverse the approved 0.8.31 Slice 50 native stub additions before Slice 30.
    slice50_stub_edits = (
        (
            "class Hint:\n"
            "    action: str\n"
            "    reason: str\n"
            "    mode: str | None\n"
            "    limit: int | None\n"
            "    arm: str | None\n"
            "    cause: str | None\n\n"
            "class SearchResult:\n",
            "class SearchResult:\n",
        ),
        (
            "    # EP-17: one per hit when the search passed `snippet`; None otherwise.\n"
            "    snippets: list[SnippetV1] | None\n"
            "    # Opt-in agent search hints sidecar when `hints=True`; None otherwise.\n"
            "    hints: list[Hint] | None\n",
            "    # EP-17: one per hit when the search passed `snippet`; None otherwise.\n"
            "    snippets: list[SnippetV1] | None\n",
        ),
        (
            "    dependency: SourceDependencyV1 | None\n"
            "    properties: PropertyMap | None\n\n"
            "class EvidenceResolveManyItemV1:\n"
            "    status: str\n"
            "    resolved: ResolvedEvidenceV1 | None\n"
            "    reason: str | None\n"
            "    field_path: str | None\n",
            "    dependency: SourceDependencyV1 | None\n"
            "    properties: PropertyMap | None\n",
        ),
        (
            "    embedder_gpu_allocation_witness: GpuAllocationWitness | None\n"
            "    stop_words_sha256: str\n"
            "    reranker_compiled: bool\n"
            "    cuda_compiled: bool\n"
            "    rerank_available: bool\n",
            "    embedder_gpu_allocation_witness: GpuAllocationWitness | None\n"
            "    stop_words_sha256: str\n",
        ),
        (
            "        graph_edge_predicates: list[tuple[str, str, Any]] | None = ...,\n"
            "        hints: bool = ...,\n"
            "    ) -> SearchResult: ...\n"
            "    def search_with_evidence(\n",
            "        graph_edge_predicates: list[tuple[str, str, Any]] | None = ...,\n"
            "    ) -> SearchResult: ...\n"
            "    def search_with_evidence(\n",
        ),
        (
            "        graph_edge_predicates: list[tuple[str, str, Any]] | None = ...,\n"
            "        hints: bool = ...,\n"
            "    ) -> EvidenceSearchResultV1: ...\n",
            "        graph_edge_predicates: list[tuple[str, str, Any]] | None = ...,\n"
            "    ) -> EvidenceSearchResultV1: ...\n",
        ),
        (
            "    def resolve_evidence(\n"
            "        self,\n"
            "        evidence_ref: str,\n"
            "        context: FrozenReadContextV1,\n"
            "    ) -> ResolvedEvidenceV1: ...\n"
            "    def resolve_evidence_many(\n"
            "        self,\n"
            "        schema_version: int,\n"
            "        evidence_refs: list[str],\n"
            "        context: FrozenReadContextV1,\n"
            "    ) -> list[EvidenceResolveManyItemV1]: ...\n",
            "    def resolve_evidence(\n"
            "        self,\n"
            "        evidence_ref: str,\n"
            "        context: FrozenReadContextV1,\n"
            "    ) -> ResolvedEvidenceV1: ...\n",
        ),
        (
            "        graph_edge_predicates: list[tuple[str, str, Any]] | None = ...,\n"
            "        hints: bool = ...,\n"
            "    ) -> SearchResult: ...\n"
            "    def search_projected_text(\n",
            "        graph_edge_predicates: list[tuple[str, str, Any]] | None = ...,\n"
            "    ) -> SearchResult: ...\n"
            "    def search_projected_text(\n",
        ),
    )
    for new_text, old_text in slice50_stub_edits:
        assert stub.count(new_text) == 1, f"missing Slice 50 stub edit: {new_text!r}"
        stub = stub.replace(new_text, old_text, 1)
    # Reverse the approved 0.8.32 Slice 40 WP-40D native stub addition before Slice 30.
    slice40_wp40d_stub_edits = (
        (
            "    graph_hop_depth: int | None\n"
            "    vector_cosine: float | None\n"
            "    structural: StructuralInclusionV1\n",
            "    graph_hop_depth: int | None\n"
            "    structural: StructuralInclusionV1\n",
        ),
    )
    for current, historical in slice40_wp40d_stub_edits:
        assert stub.count(current) == 1, current
        stub = stub.replace(current, historical, 1)
    # Reverse the approved 0.8.31 Slice 30 native stub additions before Slice 20.
    slice30_stub_edits = (
        (
            "    confidence: float | None\n"
            "    graph_seed_source: str | None\n"
            "    graph_hop_depth: int | None\n"
            "    structural: StructuralInclusionV1\n",
            "    confidence: float | None\n"
            "    structural: StructuralInclusionV1\n",
        ),
        (
            "    graph_hop_count: int | None\n"
            "    graph_seed_source: str | None\n",
            "    graph_hop_count: int | None\n",
        ),
        (
            "        limit: int = ...,\n"
            "        snippet: object | None = ...,\n"
            "        graph_seed: str = ...,\n"
            "        graph_seed_k: int = ...,\n"
            "        graph_edge_kinds: list[str] | None = ...,\n"
            "        graph_edge_predicates: list[tuple[str, str, Any]] | None = ...,\n"
            "    ) -> SearchResult: ...\n"
            "    def search_with_evidence(\n",
            "        limit: int = ...,\n"
            "        snippet: object | None = ...,\n"
            "    ) -> SearchResult: ...\n"
            "    def search_with_evidence(\n",
        ),
        (
            "        include_explanation: bool = ...,\n"
            "        limit: int = ...,\n"
            "        graph_seed: str = ...,\n"
            "        graph_seed_k: int = ...,\n"
            "        graph_edge_kinds: list[str] | None = ...,\n"
            "        graph_edge_predicates: list[tuple[str, str, Any]] | None = ...,\n"
            "    ) -> EvidenceSearchResultV1: ...\n",
            "        include_explanation: bool = ...,\n"
            "        limit: int = ...,\n"
            "    ) -> EvidenceSearchResultV1: ...\n",
        ),
        (
            "        property_predicates: list[tuple[str, str, Any]] | None = ...,\n"
            "        graph_seed: str = ...,\n"
            "        graph_seed_k: int = ...,\n"
            "        graph_edge_kinds: list[str] | None = ...,\n"
            "        graph_edge_predicates: list[tuple[str, str, Any]] | None = ...,\n"
            "    ) -> SearchResult: ...\n"
            "    def search_projected_text(\n",
            "        property_predicates: list[tuple[str, str, Any]] | None = ...,\n"
            "    ) -> SearchResult: ...\n"
            "    def search_projected_text(\n",
        ),
    )
    for current, historical in slice30_stub_edits:
        assert stub.count(current) == 1, current
        stub = stub.replace(current, historical, 1)
    # Reverse the approved 0.8.31 Slice 20 native stub additions before the
    # earlier reversals and frozen checksum.
    slice20_stub_edits = (
        ("    ProjectionStatusDenseReadiness,\n    PropertyMap,\n)",
         "    ProjectionStatusDenseReadiness,\n)"),
        ("    ce_score: float | None\n    properties: PropertyMap | None\n",
         "    ce_score: float | None\n"),
        ("    dependency: SourceDependencyV1 | None\n    properties: PropertyMap | None\n",
         "    dependency: SourceDependencyV1 | None\n"),
        ("    write_cursor: int\n    properties: PropertyMap | None\n",
         "    write_cursor: int\n"),
        ("        schema_version: int = ...,\n"
         "        property_predicates: list[tuple[str, str, Any]] | None = ...,\n",
         "        schema_version: int = ...,\n"),
        (
            "class OperationalCollectionInfo:\n"
            "    name: str\n"
            "    kind: str\n"
            "    schema_json: str\n"
            "    retention_json: str\n"
            "    format_version: int\n"
            "    created_at: int\n\n",
            "",
        ),
        (
            "        # EP-17: a `fathomdb.SnippetOptions` (read by attribute).\n"
            "        snippet: object | None = ...,\n"
            "        property_predicates: list[tuple[str, str, Any]] | None = ...,\n",
            "        # EP-17: a `fathomdb.SnippetOptions` (read by attribute).\n"
            "        snippet: object | None = ...,\n",
        ),
        (
            "        view: ReadView | None = ...,\n"
            "        limit: int = ...,\n"
            "        property_predicates: list[tuple[str, str, Any]] | None = ...,\n",
            "        view: ReadView | None = ...,\n"
            "        limit: int = ...,\n",
        ),
        (
            "        attributes: list[tuple[str, str]] | None = ...,\n"
            "        snippet: object | None = ...,\n"
            "        property_predicates: list[tuple[str, str, Any]] | None = ...,\n",
            "        attributes: list[tuple[str, str]] | None = ...,\n"
            "        snippet: object | None = ...,\n",
        ),
        (
            "    projections_invalidated: int\n"
            "    completed_pending_erasure: bool\n",
            "    projections_invalidated: int\n",
        ),
        (
            "    source: list[str] | None\n"
            "    entity_class: str\n"
            "    vector_kinds: list[str] | None\n",
            "    source: list[str] | None\n",
        ),
        (
            "        source: list[str] | None = ...,\n"
            "        entity_class: str = ...,\n"
            "        vector_kinds: list[str] | None = ...,\n",
            "        source: list[str] | None = ...,\n",
        ),
        (
            "def read_operational_collections(engine: Engine) -> list[OperationalCollectionInfo]: ...\n"
            "def read_operational_collection_info(\n"
            "    engine: Engine, name: str\n"
            ") -> OperationalCollectionInfo | None: ...\n",
            "",
        ),
    )
    for current, historical in slice20_stub_edits:
        assert stub.count(current) == 1, current
        stub = stub.replace(current, historical, 1)
    # Reverse only the two approved native carrier fields before the frozen hash.
    for current, historical in (
        ("class SnippetV1:\n    scored_bytes: int | None\n", "class SnippetV1:\n"),
        ("class ProjectionRuntimeStatus:\n    vector_coverage: Any\n",
         "class ProjectionRuntimeStatus:\n"),
    ):
        assert stub.count(current) == 1
        stub = stub.replace(current, historical, 1)
    for current, historical in EP03_EP17_STUB_EDITS:
        assert stub.count(current) == 1, current
        stub = stub.replace(current, historical)
    # Reverse the exact approved v2 native block, not a prefix or observed set.
    current_witness_stub = '''class GpuGlobalFreeMeasurement:
    """Native discrete global counter and raw control."""
    kind: Literal["global_free"]
    control_allocation_request_bytes: int
    control_block_count: int
    control_free_before_bytes: int
    control_free_after_bytes: int
    control_delta_bytes: int
    sole_gpu_consumer_precondition: str

class GpuPrivatePoolUsedMeasurement:
    """Native integrated private USED model/control proof."""
    kind: Literal["private_pool_used"]
    context_id: str
    pool_identity: str
    used_before_bytes: int
    used_after_bytes: int
    delta_bytes: int
    control_request_bytes: int
    control_before_bytes: int
    control_live_bytes: int
    control_released_bytes: int
    pool_exclusivity_precondition: str

class GpuAllocationWitness:
    schema: str
    process_id: int
    device_integrated: bool
    device_ordinal_requested: int
    device_ordinal_actual: int
    device_uuid: str
    device_name: str
    compute_capability: str
    free_before_bytes: int
    free_after_bytes: int
    total_bytes: int
    delta_bytes: int
    delta_floor_bytes: int
    embedded_vector_dim: int
    measurement: GpuGlobalFreeMeasurement | GpuPrivatePoolUsedMeasurement

'''
    historical_witness_stub = '''class GpuAllocationWitness:
    # 0.8.23 Slice 80.6 (D-80.6-6, R80-13) — the retained
    # `fathomdb.tegra-gpu-allocation-witness/v1` record. Every number the
    # verdict used is present so a reader re-derives it rather than trusting it.
    schema: str
    sole_gpu_consumer_precondition: str
    device_ordinal_requested: int
    device_ordinal_actual: int
    device_uuid: str
    device_name: str
    compute_capability: str
    free_before_bytes: int
    free_after_bytes: int
    total_bytes: int
    delta_bytes: int
    delta_floor_bytes: int
    control_allocation_request_bytes: int
    control_block_count: int
    control_free_before_bytes: int
    control_free_after_bytes: int
    control_delta_bytes: int
    embedded_vector_dim: int

'''
    assert stub.count(current_witness_stub) == 1
    stub = stub.replace(current_witness_stub, historical_witness_stub, 1)
    verification_error_stub = (
        "class VectorVerificationError(EngineError):\n"
        '    """Open failed because vector verification could not complete; no engine exists."""\n'
        "    probe_ordinal: int | None\n"
        "    cause_code: str | None\n"
        "    cause_message: str | None\n"
        "    provider_kind: str | None\n"
        "    provider_error: EmbedderError | None\n"
        "    def __init__(self, *args: Any, probe_ordinal: int | None = ..., "
        "cause_code: str | None = ..., cause_message: str | None = ..., "
        "provider_kind: str | None = ..., provider_error: EmbedderError | None = ...) -> None: ...\n\n"
    )
    lifecycle_comment = (
        "# OPP-12 Phase-1 (0.8.19 Slice 10) — lifecycle-verb typed errors. Parity-safe\n"
    )
    provider_stub_deltas = (
        (
            "    embedder_mean_vec_pinned: bool\n"
            "    dense_disabled: bool\n"
            "    dense_disabled_reason: str | None\n"
            "    embedder_device_resolution: DeviceResolution | None\n",
            "    embedder_mean_vec_pinned: bool\n"
            "    embedder_device_resolution: DeviceResolution | None\n",
        ),
        (
            "    def dense_disabled(self) -> bool: ...\n"
            "    def dense_disabled_reason(self) -> str | None: ...\n"
            "    def vector_equivalence_refusal_count(self) -> int: ...\n"
            "    # 0.8.8 Slice 15 (OPP-9) — opt-in local telemetry capture.\n",
            "    # 0.8.8 Slice 15 (OPP-9) — opt-in local telemetry capture.\n",
        ),
        (
            "# 0.8.18 Slice 5 (#5 vector-equivalence probe) — query-time dense-refusal leaf.\n",
            "# Actual numeric verification refusal fails open with its original reason.\n",
        ),
        (lifecycle_comment, verification_error_stub + lifecycle_comment),
    )
    for old_stub, approved_stub in provider_stub_deltas:
        assert stub.count(approved_stub) == 1
        stub = stub.replace(approved_stub, old_stub, 1)
    # Exact owner-approved maintenance additions leave every other frozen byte
    # under the existing checksum; no historical baseline is regenerated.
    maintenance_class = (
        "class ErasureMaintenance:\n"
        "    def reattach_original_erasure_sink(self, ticket: str, path: str) -> None: ...\n"
        "    def complete_physical_erasure(self, ticket: str) -> str: ...\n"
        "    def queue_physical_erasure(self, selector_json: str, key: str) -> str: ...\n"
        "    def close(self) -> str: ...\n\n"
    )
    maintenance_engine_methods = (
        "    def queue_physical_erasure(self, selector_json: str, key: str) -> str: ...\n"
        "    def physical_erasure_status(self, ticket: str) -> str: ...\n"
        "    def withdraw_queued_erasure(self, ticket: str) -> str: ...\n"
        "    def physical_erasure_policy(self) -> str: ...\n"
        "    def begin_erasure_maintenance(self, acquisition_wait_ms: int) -> ErasureMaintenance: ...\n"
    )
    maintenance_error = (
        "\nclass MaintenanceError(EngineError):\n"
        "    reason: str\n"
        "    def __init__(self, *args: Any, reason: str = ...) -> None: ...\n"
    )
    for approved_stub in (
        maintenance_class + "class Engine:\n",
        "class Engine:\n" + maintenance_engine_methods,
        maintenance_error,
    ):
        assert stub.count(approved_stub) == 1
        replacement = "class Engine:\n" if "class Engine:\n" in approved_stub else ""
        stub = stub.replace(approved_stub, replacement, 1)
    # Slice 80 changes only this view-contract comment; preserve the declaration
    # checksum and every unapproved byte in the frozen baseline comparison.
    historical_view_comment = (
        "        # Optional lifecycle and validity view. Defaults to active,\n"
        "        # non-superseded rows valid at query time. The existence flags compose\n"
        "        # independently; unavailable dense history reports vector soft fallback.\n"
        "        # See `fathomdb.engine.Engine.search`.\n"
    )
    original_view_comment = (
        "        # 0.8.20 Slice 15b fix-2 (R-20-NV / R-20-RV) — optional VALIDITY view.\n"
        "        # `None` (default) is the strict view: active-only, non-superseded, and\n"
        "        # valid AT QUERY TIME. The EXISTENCE flags (`include_superseded` /\n"
        "        # `include_inactive`) raise `InvalidArgumentError` on this path rather\n"
        "        # than being silently ignored. See `fathomdb.engine.Engine.search`.\n"
    )
    assert stub.count(historical_view_comment) == 1
    stub = stub.replace(historical_view_comment, original_view_comment, 1)
    prefix, marker, tail = stub.partition("    def search_frozen(\n")
    assert marker and "    def search_frozen(\n" not in tail
    frozen, suffix = tail.split("    ) -> SearchResult: ...\n", 1)
    approved = "pool_n: int | None = ..."
    assert frozen.count(approved) == 1
    pre_027_delta_stub = (
        prefix
        + marker
        + frozen.replace(approved, "pool_n: int = ...", 1)
        + "    ) -> SearchResult: ...\n"
        + suffix
    )
    # 0.8.32 Slice 20 (WP-20D) — ScopeViolationError, search_expand(view=...), and Engine.open config stub.
    wp20d_deltas = (
        (
            "    search_limit: int = ...,\n    view: ReadView | None = ...,\n"
            ") -> SearchExpandResult:",
            "    search_limit: int = ...,\n) -> SearchExpandResult:",
        ),
        (
            "class ScopeViolationError(EngineError): ...\n\n\n",
            "",
        ),
        (
            "        use_default_embedder: bool = ...,\n"
            "        config: dict[str, Any] | None = ...,\n"
            '    ) -> "Engine": ...',
            "        use_default_embedder: bool = ...,\n"
            "        config: dict[str, int | str | None] | None = ...,\n"
            '    ) -> "Engine": ...',
        ),
    )
    for approved_stub, old_stub in wp20d_deltas:
        assert pre_027_delta_stub.count(approved_stub) == 1
        pre_027_delta_stub = pre_027_delta_stub.replace(approved_stub, old_stub, 1)
    # 0.8.32 Slice 30 (WP-30B) — Engine.write_with_options native stub.
    wp30b_deltas = (
        (
            "    def write(self, batch: Iterable[Any]) -> WriteReceipt: ...\n"
            "    def write_with_options(\n"
            "        self, batch: Iterable[Any], endpoint_validation: str = ...\n"
            "    ) -> WriteReceipt: ...\n",
            "    def write(self, batch: Iterable[Any]) -> WriteReceipt: ...\n",
        ),
    )
    for approved_stub, old_stub in wp30b_deltas:
        assert pre_027_delta_stub.count(approved_stub) == 1
        pre_027_delta_stub = pre_027_delta_stub.replace(approved_stub, old_stub, 1)
    # 0.8.34 Slice 40 (DAY2-OPS / HITL-5) — BackupReport, CompactReport, Engine.backup & Engine.compact native stub.
    slice40_day2_deltas = (
        (
            "class BackupReport:\n"
            "    path: str\n"
            "    sha256: str\n"
            "    bytes: int\n"
            "    schema_version: int\n\n"
            "class CompactReport:\n"
            "    auto_vacuum_mode: str\n"
            "    page_count_before: int\n"
            "    page_count_after: int\n"
            "    freelist_before: int\n"
            "    freelist_after: int\n"
            "    pages_reclaimed: int\n"
            "    wal_busy: int\n"
            "    wal_log: int\n"
            "    wal_checkpointed: int\n\n",
            "",
        ),
        (
            "    def embed(self, text: str) -> list[float]: ...\n"
            "    def backup(self, out_path: str) -> BackupReport: ...\n"
            "    def compact(self, max_pages: int = ...) -> CompactReport: ...\n",
            "    def embed(self, text: str) -> list[float]: ...\n",
        ),
    )
    for approved_stub, old_stub in slice40_day2_deltas:
        assert pre_027_delta_stub.count(approved_stub) == 1
        pre_027_delta_stub = pre_027_delta_stub.replace(approved_stub, old_stub, 1)
    assert (
        hashlib.sha256(pre_027_delta_stub.encode()).hexdigest() == additions["native_stub_sha256"]
    )


def test_python_cli_package_boundary_and_zero_sdk_scripts() -> None:
    try:
        import tomllib  # pyright: ignore[reportMissingImports]
    except ModuleNotFoundError:  # pragma: no cover - Python 3.10 fallback
        import tomli as tomllib  # pyright: ignore[reportMissingImports]

    checkout = Path(__file__).resolve().parents[3]
    sdk_pyproject = tomllib.loads((checkout / "src/python/pyproject.toml").read_text(encoding="utf-8"))
    sdk_project = sdk_pyproject["project"]
    assert "scripts" not in sdk_project, "AC-041: base fathomdb must ship zero [project.scripts]"
    sdk_version = sdk_project["version"]
    assert sdk_project["optional-dependencies"]["cli"] == [f"fathomdb-cli=={sdk_version}"]

    cli_dir = checkout / "src/python-cli"
    cli_pyproject = tomllib.loads((cli_dir / "pyproject.toml").read_text(encoding="utf-8"))
    assert cli_pyproject["build-system"]["requires"] == ["maturin>=1.9,<2"]
    assert cli_pyproject["build-system"]["build-backend"] == "maturin"
    assert cli_pyproject["project"]["name"] == "fathomdb-cli"
    assert cli_pyproject["project"]["version"] == sdk_version
    assert cli_pyproject["project"]["license"] == "MIT"
    assert cli_pyproject["project"]["license-files"] == ["LICENSE"]
    assert cli_pyproject["tool"]["maturin"]["bindings"] == "bin"
    assert cli_pyproject["tool"]["maturin"]["manifest-path"] == "../rust/crates/fathomdb-cli/Cargo.toml"
    assert cli_pyproject["tool"]["maturin"]["targets"] == [{"name": "fathomdb", "kind": "bin"}]

    cli_license = cli_dir / "LICENSE"
    assert cli_license.is_file() and not cli_license.is_symlink()
    assert cli_license.read_bytes() == (checkout / "LICENSE").read_bytes()

