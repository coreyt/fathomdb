"""EU-6 FIX-1 — workflow + manifest YAML/JSON content assertions (RED).

These tests assert the FIX-1 packaging invariants directly against the
checked-in workflow + manifest files (no build required). They are NOT
gated on any env var; they run on every ``pytest`` invocation. See
``dev/design/0.7.1-EU-6-FIX-1-design.md`` §6 for the design.

Covers:
- 0.8.20 Linux-first scope: ``ci.yml`` wheel-size-gate runs only the shipped
  Linux x86_64 artifact path; macOS/Windows native work is deferred to 0.8.22.
- AC-FIX1-6: ``pyproject.toml [tool.maturin] features`` does NOT list
  ``test-hooks``.
- AC-FIX1-7: ``package.json`` ``scripts.build:native`` names the canonical
  wrapper, whose plan carries ``--features default-embedder``.
- AC-FIX1-8: ``release.yml`` build-python's maturin-action ``args:``
  carries an explicit ``--features pyo3/extension-module,default-embedder``
  list (not pyproject discovery), and does NOT carry ``test-hooks``.
- AC-FIX1-9: collapsed transitively with AC-FIX1-7 per design §3.1 —
  asserted by the ``build:native`` script check above.

The assertions are content-only sanity checks; ``actionlint`` (run by
the ``verify-release`` job) covers workflow schema validity.
"""

from __future__ import annotations

import json
import re
import sys
from pathlib import Path

# `tomllib` is stdlib only on Python 3.11+. The repo targets `>=3.10`
# (and pyright is pinned to 3.10), where the bare `import tomllib` would
# raise `ModuleNotFoundError` at collection time. Guard on the version and
# fall back to the third-party `tomli` (same API). The `else` branch's
# `tomli` is not a declared dependency, so the targeted ignore is honest:
# on a 3.11+ runtime this branch is never taken; under pyright (pinned to
# 3.10) it is the live branch and resolves the import soundly at runtime
# only where `tomli` is present, while keeping the type surface identical.
if sys.version_info >= (3, 11):
    import tomllib
else:  # pragma: no cover
    import tomli as tomllib  # pyright: ignore[reportMissingImports]

import pytest
import yaml

REPO_ROOT = Path(__file__).resolve().parents[3]
RELEASE_YML = REPO_ROOT / ".github" / "workflows" / "release.yml"
CI_YML = REPO_ROOT / ".github" / "workflows" / "ci.yml"
PYPROJECT_TOML = REPO_ROOT / "src" / "python" / "pyproject.toml"
PACKAGE_JSON = REPO_ROOT / "src" / "ts" / "package.json"


def _load_yaml(path: Path) -> dict:
    with path.open("r", encoding="utf-8") as fh:
        return yaml.safe_load(fh)


def test_pyproject_excludes_test_hooks() -> None:
    """AC-FIX1-6: pyproject.toml [tool.maturin] features must not list
    ``test-hooks``. Test-hooks is dev-only and must be reintroduced via
    pytest fixture, not via pyproject discovery."""

    with PYPROJECT_TOML.open("rb") as fh:
        data = tomllib.load(fh)
    features = data.get("tool", {}).get("maturin", {}).get("features", [])
    assert "test-hooks" not in features, (
        f"pyproject.toml still lists 'test-hooks' in [tool.maturin] features "
        f"({features!r}); release wheels will leak _write_vector_for_test "
        f"and friends to PyPI consumers."
    )


def test_package_json_build_native_has_default_embedder_feature() -> None:
    """AC-FIX1-7 (and transitively AC-FIX1-9): ``scripts.build:native``
    must resolve to ``--features default-embedder`` so the shipped .node
    honours ``useDefaultEmbedder: true``."""

    data = json.loads(PACKAGE_JSON.read_text(encoding="utf-8"))
    build_native = data.get("scripts", {}).get("build:native", "")
    assert build_native == "node scripts/build-native.mjs"
    wrapper = (PACKAGE_JSON.parent / "scripts/build-native.mjs").read_text(encoding="utf-8")
    assert re.search(r'"--features"\s*,\s*"default-embedder"', wrapper), (
        "canonical build:native wrapper is missing the default-embedder feature; "
        "the published .node would raise EmbedderNotConfigured on useDefaultEmbedder: true"
    )


def test_release_workflow_build_python_has_explicit_features() -> None:
    """AC-FIX1-8: release.yml's build-python job must pass an explicit
    ``--features pyo3/extension-module,default-embedder`` list in the
    maturin-action ``args:`` — NOT rely on pyproject feature discovery,
    and must NOT carry ``test-hooks``."""

    data = _load_yaml(RELEASE_YML)
    build_python = data["jobs"]["build-python"]
    steps = build_python["steps"]
    maturin_step = next(
        (s for s in steps if isinstance(s.get("uses"), str) and "PyO3/maturin-action" in s["uses"]),
        None,
    )
    assert maturin_step is not None, "build-python has no PyO3/maturin-action step"
    args = maturin_step.get("with", {}).get("args", "")
    assert "--features" in args, (
        f"build-python maturin-action args ({args!r}) has no explicit --features; "
        f"relying on pyproject discovery is dev/prod skew."
    )
    assert "default-embedder" in args, (
        f"build-python maturin-action args ({args!r}) does not name "
        f"'default-embedder' — shipped wheel will not compile the BGE loader."
    )
    assert "pyo3/extension-module" in args, (
        f"build-python maturin-action args ({args!r}) does not name "
        f"'pyo3/extension-module' — required for the extension build."
    )
    assert "test-hooks" not in args, (
        f"build-python maturin-action args ({args!r}) contains 'test-hooks'; "
        f"dev-only hooks must never appear on the release-build feature axis."
    )


def test_ci_wheel_size_matrix_covers_the_stable_platforms() -> None:
    """The inline wheel-size gate in native-artifact-runtime-validation covers
    every 0.8.22 shipped wheel platform (standalone wheel-size-gate removed)."""

    data = _load_yaml(CI_YML)
    assert "wheel-size-gate" not in data["jobs"], (
        "standalone wheel-size-gate job must remain folded into native-artifact-runtime-validation"
    )
    job = data["jobs"]["native-artifact-runtime-validation"]
    matrix_include = job["strategy"]["matrix"]["include"]

    actual_targets = {entry.get("target") for entry in matrix_include}
    assert actual_targets == {
        "x86_64-unknown-linux-gnu",
        "aarch64-unknown-linux-gnu",
        "x86_64-apple-darwin",
        "aarch64-apple-darwin",
        "x86_64-pc-windows-msvc",
    }, (
        "native-artifact-runtime-validation must cover the 0.8.22 stable platform matrix; "
        f"current entries cover {actual_targets!r}."
    )

    for entry in matrix_include:
        baseline = entry.get("baseline_bytes")
        assert isinstance(baseline, int) and baseline > 0, (
            f"native-artifact-runtime-validation matrix entry {entry!r} is missing a positive "
            f"integer baseline_bytes."
        )

    runs = [step.get("run", "") for step in job["steps"] if isinstance(step.get("run"), str)]
    assert any("BUDGET=$((20 * 1024 * 1024))" in r for r in runs), (
        "native-artifact-runtime-validation must run the 20 MB inline wheel-size gate"
    )


def test_ci_default_embedder_typescript_suite_is_pinned_and_serial() -> None:
    """The heavyweight native TypeScript suite reuses the verified prebuilt
    debug N-API addon from build-linux-test-artifacts, runs the 7 BGE-cache
    Node suites bounded at -P 2, and executes release-surface.test.js
    sequentially afterwards."""

    data = _load_yaml(CI_YML)
    steps = data["jobs"]["default-embedder-tests"]["steps"]
    node_step = next(
        (step for step in steps if "actions/setup-node" in str(step.get("uses", ""))),
        None,
    )
    assert node_step is not None, "default-embedder-tests must pin Node explicitly"
    assert node_step.get("with", {}).get("node-version") == "26.13.1"

    runs = [step.get("run", "") for step in steps if isinstance(step.get("run"), str)]
    assert "cd src/ts && npm ci" in runs, (
        "default-embedder-tests must install the package-lock before emitting tests"
    )
    assert any("fathomdb.linux-test-artifacts/v1" in r and "napi" in r for r in runs), (
        "default-embedder-tests must verify and stage the prebuilt debug N-API artifact"
    )
    assert not any("npm run build:native:debug" in r for r in runs), (
        "default-embedder-tests must reuse the prebuilt debug N-API artifact rather than rebuilding"
    )
    test_run = next(
        (run for run in runs if "xargs -r -n1 -P 2 env RELEASE_SURFACE_TESTS=1 node --test" in run),
        "",
    )
    assert test_run, "default-embedder-tests must run the 7 BGE Node tests bounded at -P 2"
    assert "RELEASE_SURFACE_TESTS=1 node --test dist/tests/release-surface.test.js" in test_run, (
        "default-embedder-tests must run release-surface.test.js sequentially afterwards"
    )
    bge_chunk = "\n".join(
        line
        for line in test_run.split("xargs -r -n1 -P 2", 1)[0].splitlines()
        if not line.lstrip().startswith("#")
    )
    assert "release-surface.test.js" not in bge_chunk, (
        "release-surface.test.js must stay isolated after the bounded -P 2 BGE tests"
    )


@pytest.mark.parametrize(
    "release_napi_step_match",
    ["build:native"],
)
def test_release_workflow_build_napi_uses_build_native(release_napi_step_match: str) -> None:
    """AC-FIX1-9 (companion to AC-FIX1-7): release.yml's build-napi job
    must invoke ``npm run build:native`` (relying on the package.json
    script edited under AC-FIX1-7 to carry ``--features
    default-embedder``). This passes on current main already; the FIX-1
    invariant is the package.json script content (see
    ``test_package_json_build_native_has_default_embedder_feature``)."""

    data = _load_yaml(RELEASE_YML)
    build_napi = data["jobs"]["build-napi"]
    steps = build_napi["steps"]
    run_strings = [s.get("run", "") for s in steps if isinstance(s.get("run"), str)]
    assert any(release_napi_step_match in r for r in run_strings), (
        f"build-napi has no step running 'npm run build:native'; current run "
        f"steps: {run_strings!r}"
    )
