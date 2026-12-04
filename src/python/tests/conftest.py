"""Shared pytest fixtures for the FathomDB Python SDK test suite.

Phase 11a wires the PyO3 binding to a real `fathomdb-engine`; each
test now needs a unique database path (the engine acquires an
exclusive file lock, so reusing one path across tests in the same
process would surface as `DatabaseLockedError`). `db_path` yields a
fresh per-test `Path` under pytest's `tmp_path` fixture.

EU-6 FIX-1 / 0.8.9.2: build a non-editable wheel with the dev-only `test-hooks`
Cargo feature and install its native module before any test module is imported —
`pyproject.toml [tool.maturin] features` ships only `default-embedder`
(parity with the released wheel), so without this `Engine._write_vector_for_test`
and friends are missing and tests like `test_use_default_embedder.py`,
`test_ffi_safety.py`, the AC-067 force-panic probe, etc. break.

That rebuild is gated: see `_test_hooks_gate.py` for the policy (TC-27) and
`_ensure_test_hooks_binding` below for how the observations are gathered. When
the gate returns DEGRADED the suite still collects and runs; only the tests
marked `@pytest.mark.requires_test_hooks` are skipped, with the gate's reason
attached, plus a banner in the pytest report header.

When a rebuild or prebuilt-wheel staging IS authorized it runs inside
`pytest_configure` below on the controller process (never inside `pytest-xdist`
workers, and NOT as a session-scoped fixture). A fixture runs during test
*setup*, which is too late: a test module that imports the extension during
*collection* dlopen()s the stale `.so`, and a later `maturin develop` cannot be
re-imported in the same process. `pytest_configure` runs before sibling test
modules are collected and before `pytest-xdist` spawns workers; workers perform
only a read-only symbol probe (no builds, no native replacements, no receipt
writes). An ordinary developer run may short-circuit when the hooks are already
present. An explicitly authorized gate run never does: it installs `_fathomdb*`
from a freshly built scratch wheel or verified prebuilt candidate wheel and
atomically records a candidate/module/digest receipt.
"""

from __future__ import annotations

import hashlib
import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

import pytest

from _test_hooks_gate import (
    CONTRADICTORY,
    DEGRADED,
    PREBUILT,
    PREBUILT_MANIFEST_ENV,
    PREBUILT_WHEEL_ENV,
    REBUILD,
    REBUILD_OPT_IN,
    REBUILD_OPT_OUT,
    REBUILD_RECEIPT_NONCE,
    REBUILD_RECEIPT_PATH,
    REQUIRES_HOOKS_MARKER,
    Decision,
    candidate_wheel_command,
    clean_candidate_sha,
    decide,
    missing_symbols_from_probe,
    partial_binding_note,
    probe_source,
    replace_native_module_from_wheel,
    skip_reason,
    venv_belongs_to_source_tree,
    verify_prebuilt_wheel_manifest,
    write_candidate_receipt_atomic,
)


@pytest.fixture
def db_path(tmp_path: Path) -> str:
    return str(tmp_path / "rewrite.sqlite")


_PYTHON_SRC_DIR = Path(__file__).resolve().parent.parent  # src/python
_REPO_ROOT = _PYTHON_SRC_DIR.parents[1]


def _native_module_receipt() -> tuple[Path, str]:
    """Validate and return the extension path and SHA-256 loaded by a child."""

    probe = (
        "import hashlib,json,pathlib; import fathomdb._fathomdb as native; "
        "path=pathlib.Path(native.__file__).resolve(); "
        "print(json.dumps({'path':str(path),'sha256':hashlib.sha256(path.read_bytes()).hexdigest()}))"
    )
    completed = subprocess.run(
        [sys.executable, "-c", probe],
        cwd=str(_PYTHON_SRC_DIR),
        check=True,
        capture_output=True,
        text=True,
    )
    payload = json.loads(completed.stdout.strip().splitlines()[-1])
    path = Path(payload["path"]).resolve()
    expected_parent = (_PYTHON_SRC_DIR / "fathomdb").resolve()
    if path.parent != expected_parent:
        raise RuntimeError(
            f"rebuilt extension resolved outside this checkout: {path} (expected {expected_parent})"
        )
    digest = str(payload["sha256"])
    if digest != hashlib.sha256(path.read_bytes()).hexdigest():
        raise RuntimeError(f"rebuilt extension changed while its receipt was captured: {path}")
    return path, digest


def _probe_missing_test_hook_symbols() -> tuple[str, ...]:
    """Return the `test-hooks` symbols the installed binding does NOT expose.

    Empty tuple == the full surface is present. ALL THREE symbols in
    `_test_hooks_gate.TEST_HOOK_SYMBOLS` are checked, not just one: a binding
    with `Engine._write_vector_for_test` but without module-level
    `force_panic_for_test` is a real (stale-build) state, and a single-symbol
    probe called it "present" — so the marked tests were not skipped and failed
    on a missing import instead.

    The probe runs in a CHILD process and must NOT import
    `fathomdb._fathomdb` into this (the pytest) process. Importing the
    hook-less extension here dlopen()s it; a subsequent `maturin develop`
    that overwrites the `.so` on disk cannot be re-imported in the same
    process — the dynamic loader returns the already-mapped library, so the
    rebuilt symbols never become visible and collection still fails on the
    missing `force_panic_for_test`. Probing out-of-process keeps this
    interpreter pristine so pytest's first import sees the FRESH `.so`."""

    proc = subprocess.run(
        [sys.executable, "-c", probe_source()],
        cwd=str(_PYTHON_SRC_DIR),
        capture_output=True,
        text=True,
    )
    return missing_symbols_from_probe(proc.returncode, proc.stdout)


def _annotate_partial(decision: Decision, missing: tuple[str, ...]) -> Decision:
    """Lead a DEGRADED reason with the partial-binding diagnosis, when it applies.

    "Built WITHOUT test-hooks" is the wrong story for a binding that has two of
    the three symbols; say what is actually missing so the fix is obvious.
    """

    note = partial_binding_note(missing) if decision.is_degraded else None
    if note is None:
        return decision
    return Decision(decision.action, f"{note}\n{decision.reason}")


class TestHooksBindingMisconfigured(RuntimeError):
    """The environment both requests and forbids a `test-hooks` rebuild."""


def _is_xdist_worker(config: pytest.Config | None = None) -> bool:
    if config is not None and hasattr(config, "workerinput"):
        return True
    return bool(os.environ.get("PYTEST_XDIST_WORKER"))


def _ensure_test_hooks_binding(*, is_worker: bool = False) -> Decision:
    """Gather the observations `_test_hooks_gate.decide` needs, then act on its
    verdict — before sibling test modules are collected.

    **TC-27 (0.8.20 Slice 5 fix-4/fix-6) — the rebuild is OPT-IN and
    ownership-checked; a missing binding DEGRADES the run, it does not abort it.**

    This function used to shell out to `maturin develop` autonomously, and did
    so during an agent session that never issued a build command. It failed
    only benignly, and only by luck: the interpreter was not an activated
    virtualenv. Had it been, the rebuild would have rebound the SHARED `.venv`
    to whatever source tree pytest happened to be launched from — including an
    agent worktree, silently repointing every other consumer of that venv at
    unreviewed code.

    fix-4 closed that by raising at import time when the rebuild was not
    authorized — which made the *documented* default path
    (`pip install -e 'src/python[dev]'` then `scripts/agent-test.sh`) fail
    before collection, i.e. permanently red. fix-6 keeps the hazard closed but
    returns DEGRADED instead: the suite runs, and only the tests carrying
    ``@pytest.mark.requires_test_hooks`` skip (visibly, with the reason). The
    sanctioned dev loop authorizes the rebuild explicitly from
    ``scripts/agent-test.sh``.

    :raises TestHooksBindingMisconfigured: only for a contradictory
        opt-in/opt-out pair — a configuration error the caller must fix.
    """

    # Not an editable-install context when `pyproject.toml` is absent (the
    # release-surface tests run against a pip-installed wheel under a throwaway
    # venv). Probing the binding there would be a pointless subprocess, so keep
    # the short-circuit here rather than inside the pure policy.
    is_source_tree = (_PYTHON_SRC_DIR / "pyproject.toml").exists()
    missing = _probe_missing_test_hook_symbols() if is_source_tree else ()
    hooks_present = is_source_tree and not missing
    venv_owned = venv_belongs_to_source_tree(sys.prefix, _PYTHON_SRC_DIR)

    if is_worker:
        # `pytest-xdist` workers never build wheels, replace native modules, or
        # write receipts — the controller already materialized and verified the
        # binding before spawning workers. Workers perform a read-only probe so
        # `pytest_collection_modifyitems` keeps identical skip semantics.
        decision = decide(
            is_source_tree=is_source_tree,
            hooks_present=hooks_present,
            allow_rebuild=False,
            forbid_rebuild=os.environ.get(REBUILD_OPT_OUT) == "1",
            venv_owned_by_source_tree=venv_owned,
            prebuilt_wheel=False,
        )
        return _annotate_partial(decision, missing)

    prebuilt_wheel_raw = os.environ.get(PREBUILT_WHEEL_ENV, "").strip()
    decision = decide(
        is_source_tree=is_source_tree,
        # A warm developer run may use the complete hook surface. The pure
        # policy overrides this observation when the gate explicitly opts in.
        hooks_present=hooks_present,
        allow_rebuild=os.environ.get(REBUILD_OPT_IN) == "1",
        forbid_rebuild=os.environ.get(REBUILD_OPT_OUT) == "1",
        # `sys.prefix` is the environment root for a venv interpreter.
        venv_owned_by_source_tree=venv_owned,
        prebuilt_wheel=bool(prebuilt_wheel_raw),
    )

    if decision.action == CONTRADICTORY:
        raise TestHooksBindingMisconfigured(decision.reason)
    if decision.action not in (REBUILD, PREBUILT):
        return _annotate_partial(decision, missing)

    receipt_value = os.environ.get(REBUILD_RECEIPT_PATH)
    receipt_nonce = os.environ.get(REBUILD_RECEIPT_NONCE)
    if not receipt_value or not receipt_nonce:
        active_flag = (
            f"{REBUILD_OPT_IN}=1" if decision.action == REBUILD else PREBUILT_WHEEL_ENV
        )
        raise TestHooksBindingMisconfigured(
            f"{active_flag} requires {REBUILD_RECEIPT_PATH} and "
            f"{REBUILD_RECEIPT_NONCE} so candidate provenance cannot be lost"
        )
    if decision.action == REBUILD:
        candidate_sha = clean_candidate_sha(_REPO_ROOT)
        print(
            "\n[conftest] building a non-editable test-hooks wheel from this candidate "
            "in disposable scratch (~5-60s) ...",
            flush=True,
        )
        with tempfile.TemporaryDirectory(prefix="fathomdb-python-test-hooks-") as directory:
            wheel_directory = Path(directory)
            subprocess.check_call(
                candidate_wheel_command(sys.executable, wheel_directory),
                cwd=str(_PYTHON_SRC_DIR),
            )
            wheels = sorted(wheel_directory.glob("*.whl"))
            if len(wheels) != 1:
                raise RuntimeError(f"expected one candidate wheel, got {wheels}")
            replace_native_module_from_wheel(wheels[0], _PYTHON_SRC_DIR / "fathomdb")
    else:
        manifest_raw = os.environ.get(PREBUILT_MANIFEST_ENV, "").strip()
        manifest_path = Path(manifest_raw) if manifest_raw else None
        candidate_sha, verified_wheel = verify_prebuilt_wheel_manifest(
            Path(prebuilt_wheel_raw),
            _REPO_ROOT,
            manifest_path,
        )
        print(
            f"\n[conftest] installing verified prebuilt test-hooks wheel {verified_wheel.name} ...",
            flush=True,
        )
        replace_native_module_from_wheel(verified_wheel, _PYTHON_SRC_DIR / "fathomdb")
    # Belt-and-suspenders: drop any cached `fathomdb*` modules so the first
    # post-install import re-reads from disk. (The out-of-process probe above
    # means this interpreter has NOT yet dlopen()ed the extension, so the fresh
    # `.so` is what pytest collection loads.)
    for mod_name in list(sys.modules):
        if mod_name == "fathomdb" or mod_name.startswith("fathomdb."):
            del sys.modules[mod_name]

    # Re-probe rather than trusting a zero exit code. If the wheel artifact
    # somehow lands a binding that still lacks the hooks, DEGRADED (visible
    # skips) is the honest outcome — never let the marked tests run and
    # "pass" against a surface that is not there.
    still_missing = _probe_missing_test_hook_symbols()
    if still_missing:
        return _annotate_partial(
            Decision(
                DEGRADED,
                "candidate wheel installation completed but the installed binding still does not expose "
                f"the full test-hooks surface (missing {', '.join(still_missing)}). Check "
                "that the `test-hooks` Cargo feature still gates the expected symbols.",
            ),
            still_missing,
        )
    module_path, module_sha256 = _native_module_receipt()
    verified_sha = clean_candidate_sha(_REPO_ROOT)
    if verified_sha != candidate_sha:
        raise RuntimeError(
            f"candidate HEAD changed during native install: {candidate_sha} -> {verified_sha}"
        )
    write_candidate_receipt_atomic(
        Path(receipt_value),
        candidate_sha=candidate_sha,
        module_path=module_path,
        module_sha256=module_sha256,
        nonce=receipt_nonce,
    )
    print(
        f"[conftest] candidate={candidate_sha} native={module_path} sha256={module_sha256}",
        flush=True,
    )
    return decision


# Resolved once in pytest_configure on the controller (never at import time and
# never in pytest-xdist workers, so workers never race on native module writes
# or receipt emission).
_TEST_HOOKS_DECISION: Decision | None = None


def pytest_configure(config: pytest.Config) -> None:
    """Resolve and enforce the `test-hooks` binding policy before collection."""

    global _TEST_HOOKS_DECISION
    _TEST_HOOKS_DECISION = _ensure_test_hooks_binding(is_worker=_is_xdist_worker(config))


def pytest_report_header() -> list[str] | None:
    """Announce a degraded run in the pytest header, at ANY verbosity.

    Requirement: never a silent green. If the hook surface is missing, the
    reason is on screen before the first test runs, not buried in `-rs`.
    """

    if _TEST_HOOKS_DECISION is None or not _TEST_HOOKS_DECISION.is_degraded:
        return None
    return [
        "test-hooks: UNAVAILABLE — tests marked "
        f"`{REQUIRES_HOOKS_MARKER}` will be SKIPPED (not run).",
        *(f"  {line}" for line in _TEST_HOOKS_DECISION.reason.splitlines()),
    ]


def pytest_collection_modifyitems(items: list[pytest.Item]) -> None:
    """Skip — visibly, with the gate's reason — every test that needs the
    `test-hooks` surface when the gate came back DEGRADED.

    A real `pytest.mark.skip`, so the run reports `s` and `-rs` prints the
    reason. Tests that do not carry the marker are untouched: a missing dev-only
    feature must not silently shrink the rest of the suite either.
    """

    if _TEST_HOOKS_DECISION is None or not _TEST_HOOKS_DECISION.is_degraded:
        return
    mark = pytest.mark.skip(reason=skip_reason(_TEST_HOOKS_DECISION.reason))
    for item in items:
        if item.get_closest_marker(REQUIRES_HOOKS_MARKER) is not None:
            item.add_marker(mark)
