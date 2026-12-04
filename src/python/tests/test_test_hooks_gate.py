"""Unit tests for the `test-hooks` gate policy (TC-27, 0.8.20 Slice 5 fix-6).

These pin the decision table that `conftest.py` acts on. They are pure: no
binding, no venv, no subprocess — so they run identically on a hook-less
editable install, which is precisely the configuration the policy exists to
handle.

Two regressions are locked here:

* fix-4 made a hook-less editable checkout raise at conftest import time, so the
  documented `pip install -e 'src/python[dev]'` + `scripts/agent-test.sh` loop
  was always red. `test_default_editable_checkout_degrades_never_raises` forbids
  any verdict other than DEGRADED on that path.
* The original defect fix-4 was closing: an unattended `maturin develop` firing
  from an agent worktree into the primary checkout's shared `.venv`.
  `test_authorized_rebuild_still_refused_when_venv_is_foreign` and
  `test_worktree_against_shared_primary_venv_is_not_owned` forbid REBUILD there.
"""

from __future__ import annotations

import hashlib
import json
import os
import subprocess
import sys
import tempfile
import zipfile
from pathlib import Path

import pytest

from _test_hooks_gate import (
    ALL_HOOK_SYMBOL_NAMES,
    CONTRADICTORY,
    DEGRADED,
    LINUX_TEST_ARTIFACTS_SCHEMA,
    PREBUILT,
    PREBUILT_WHEEL_ENV,
    PROCEED,
    REBUILD,
    REBUILD_OPT_IN,
    REBUILD_OPT_OUT,
    TEST_HOOK_SYMBOLS,
    candidate_wheel_command,
    clean_candidate_sha,
    decide,
    hook_symbol_name,
    missing_symbols_from_probe,
    partial_binding_note,
    probe_source,
    replace_native_module_from_wheel,
    hook_surface_drift,
    read_binding_source,
    venv_belongs_to_source_tree,
    verify_prebuilt_wheel_manifest,
    write_candidate_receipt_atomic,
)

# The "everything is fine, rebuild is safe" baseline; each test overrides the
# one or two observations it is about.
_SAFE = {
    "is_source_tree": True,
    "hooks_present": False,
    "allow_rebuild": True,
    "forbid_rebuild": False,
    "venv_owned_by_source_tree": True,
}


def _decide(**overrides: bool):
    return decide(**{**_SAFE, **overrides})


def test_authorized_rebuild_in_owned_venv_proceeds_to_rebuild() -> None:
    assert _decide().action == REBUILD


def test_hooks_already_present_only_short_circuit_without_gate_authorization() -> None:
    """A manual warm run may proceed, but the candidate gate must rebuild."""

    assert _decide(hooks_present=True, allow_rebuild=False).action == PROCEED
    assert _decide(hooks_present=True, allow_rebuild=True).action == REBUILD


def test_authorized_freshness_rebuild_is_still_refused_for_a_foreign_venv() -> None:
    decision = _decide(
        hooks_present=True,
        allow_rebuild=True,
        venv_owned_by_source_tree=False,
    )
    assert decision.action == DEGRADED


def test_noneditable_wheel_replaces_every_stale_source_module() -> None:
    with tempfile.TemporaryDirectory() as directory:
        root = Path(directory)
        package = root / "fathomdb"
        package.mkdir()
        (package / "_fathomdb.abi3.so").write_bytes(b"stale")
        (package / "_fathomdb.cpython-312-x86_64-linux-gnu.so").write_bytes(b"older")
        wheel = root / "candidate.whl"
        with zipfile.ZipFile(wheel, "w") as archive:
            archive.writestr("fathomdb/_fathomdb.abi3.so", b"candidate")

        installed = replace_native_module_from_wheel(wheel, package)

        assert installed == package / "_fathomdb.abi3.so"
        assert installed.read_bytes() == b"candidate"
        assert sorted(path.name for path in package.glob("_fathomdb*.so")) == [installed.name]


def test_candidate_receipt_is_atomic_and_binds_commit_path_digest_and_nonce() -> None:
    with tempfile.TemporaryDirectory() as directory:
        root = Path(directory)
        module = root / "_fathomdb.abi3.so"
        module.write_bytes(b"candidate")
        receipt = root / "receipt.json"
        write_candidate_receipt_atomic(
            receipt,
            candidate_sha="a" * 40,
            module_path=module,
            module_sha256=hashlib.sha256(b"candidate").hexdigest(),
            nonce="gate-123",
        )
        assert json.loads(receipt.read_text()) == {
            "schema": "fathomdb.python-test-hooks-receipt/v1",
            "candidate_sha": "a" * 40,
            "module_path": str(module.resolve()),
            "module_sha256": hashlib.sha256(b"candidate").hexdigest(),
            "nonce": "gate-123",
        }
        assert not list(root.glob(".receipt.json.*"))


def test_candidate_sha_refuses_tracked_and_untracked_dirt() -> None:
    with tempfile.TemporaryDirectory() as directory:
        repo = Path(directory)
        subprocess.run(["git", "init", "-q", str(repo)], check=True)
        source = repo / "source.txt"
        source.write_text("clean\n")
        subprocess.run(["git", "-C", str(repo), "add", "source.txt"], check=True)
        subprocess.run(
            [
                "git",
                "-C",
                str(repo),
                "-c",
                "user.name=Gate Test",
                "-c",
                "user.email=gate@example.invalid",
                "-c",
                "commit.gpgsign=false",
                "commit",
                "-qm",
                "fixture",
            ],
            check=True,
        )
        assert len(clean_candidate_sha(repo)) == 40
        source.write_text("dirty\n")
        try:
            clean_candidate_sha(repo)
        except RuntimeError as exc:
            assert "clean worktree" in str(exc)
        else:
            raise AssertionError("tracked dirt was accepted")
        subprocess.run(["git", "-C", str(repo), "restore", "source.txt"], check=True)
        (repo / "untracked.txt").write_text("dirty\n")
        try:
            clean_candidate_sha(repo)
        except RuntimeError as exc:
            assert "clean worktree" in str(exc)
        else:
            raise AssertionError("untracked dirt was accepted")


def test_candidate_wheel_build_is_locked_and_noneditable() -> None:
    command = candidate_wheel_command("python", Path("/tmp/wheels"))
    assert command[:4] == ("python", "-m", "maturin", "build")
    assert "--locked" in command
    assert "develop" not in command


def test_wheel_context_proceeds_without_a_source_tree() -> None:
    """Release-surface tests run the test files against a pip-installed wheel."""

    assert _decide(is_source_tree=False, allow_rebuild=False).action == PROCEED


def test_default_editable_checkout_degrades_never_raises() -> None:
    """codex §9 [P2] regression: the DOCUMENTED default path must stay runnable.

    A clean `pip install -e 'src/python[dev]'` has no hooks and sets no env
    vars. That must degrade (suite runs, marked tests skip), NOT raise.
    """

    decision = _decide(allow_rebuild=False)
    assert decision.action == DEGRADED
    assert decision.is_degraded
    # The message has to tell the reader how to fix it.
    assert REBUILD_OPT_IN in decision.reason
    assert "agent-test.sh --tier=heavy" in decision.reason
    assert "maturin develop" not in decision.reason


def test_authorized_rebuild_still_refused_when_venv_is_foreign() -> None:
    """TC-27: authorization alone does not make a rebuild safe.

    `scripts/agent-test.sh` sets the opt-in automatically, so the ownership
    check — not the env var — is what stops a shared venv being rebound.
    """

    decision = _decide(venv_owned_by_source_tree=False)
    assert decision.action == DEGRADED
    assert "TC-27" in decision.reason


def test_opt_out_degrades_and_is_not_an_error() -> None:
    decision = _decide(allow_rebuild=False, forbid_rebuild=True)
    assert decision.action == DEGRADED


def test_contradictory_opt_in_and_opt_out_is_an_error() -> None:
    assert _decide(allow_rebuild=True, forbid_rebuild=True).action == CONTRADICTORY


def test_no_input_combination_yields_an_unsafe_rebuild() -> None:
    """Exhaustive sweep of the 64-cell decision table: REBUILD and PREBUILT require
    a source tree, explicit non-contradictory authorization, AND an owned venv."""

    for bits in range(64):
        obs = {
            "is_source_tree": bool(bits & 1),
            "hooks_present": bool(bits & 2),
            "allow_rebuild": bool(bits & 4),
            "forbid_rebuild": bool(bits & 8),
            "venv_owned_by_source_tree": bool(bits & 16),
            "prebuilt_wheel": bool(bits & 32),
        }
        decision = decide(**obs)
        assert decision.reason, f"every verdict must carry a reason: {obs}"
        if decision.action == REBUILD:
            assert obs["is_source_tree"]
            assert obs["allow_rebuild"]
            assert not obs["forbid_rebuild"]
            assert not obs["prebuilt_wheel"]
            assert obs["venv_owned_by_source_tree"]
        elif decision.action == PREBUILT:
            assert obs["is_source_tree"]
            assert obs["prebuilt_wheel"]
            assert not obs["allow_rebuild"]
            assert not obs["forbid_rebuild"]
            assert obs["venv_owned_by_source_tree"]


def test_prebuilt_wheel_contradictions_and_ownership() -> None:
    assert _decide(allow_rebuild=True, prebuilt_wheel=True).action == CONTRADICTORY
    assert _decide(allow_rebuild=False, forbid_rebuild=True, prebuilt_wheel=True).action == CONTRADICTORY
    foreign = _decide(allow_rebuild=False, prebuilt_wheel=True, venv_owned_by_source_tree=False)
    assert foreign.action == DEGRADED
    assert PREBUILT_WHEEL_ENV in foreign.reason
    owned = _decide(allow_rebuild=False, prebuilt_wheel=True)
    assert owned.action == PREBUILT


def test_prebuilt_wheel_manifest_verification_fails_closed(tmp_path: Path) -> None:
    repo = tmp_path / "repo"
    repo.mkdir()
    subprocess.run(["git", "init", "-q", str(repo)], check=True)
    (repo / "src.txt").write_text("clean\n")
    subprocess.run(["git", "-C", str(repo), "add", "src.txt"], check=True)
    subprocess.run(
        [
            "git",
            "-C",
            str(repo),
            "-c",
            "user.name=Gate Test",
            "-c",
            "user.email=gate@example.invalid",
            "-c",
            "commit.gpgsign=false",
            "commit",
            "-qm",
            "fixture",
        ],
        check=True,
    )
    head = clean_candidate_sha(repo)

    staging = tmp_path / "runner-temp"
    staging.mkdir()
    wheel = staging / "fathomdb-0.8.34-cp310-abi3-manylinux.whl"
    wheel_bytes = b"wheel-payload"
    wheel.write_bytes(wheel_bytes)
    manifest = staging / "manifest.json"
    manifest.write_text(
        json.dumps(
            {
                "schema": LINUX_TEST_ARTIFACTS_SCHEMA,
                "candidate_sha": head,
                "wheel": {
                    "filename": wheel.name,
                    "sha256": hashlib.sha256(wheel_bytes).hexdigest(),
                },
            }
        )
    )
    assert verify_prebuilt_wheel_manifest(wheel, repo) == (head, wheel.resolve())

    # Tampered wheel digest must fail closed.
    wheel.write_bytes(b"tampered")
    try:
        verify_prebuilt_wheel_manifest(wheel, repo)
    except RuntimeError as exc:
        assert "SHA-256 mismatch" in str(exc)
    else:
        raise AssertionError("tampered wheel passed manifest verification")
    wheel.write_bytes(wheel_bytes)

    # Wrong candidate SHA must fail closed.
    manifest.write_text(
        json.dumps(
            {
                "schema": LINUX_TEST_ARTIFACTS_SCHEMA,
                "candidate_sha": "0" * 40,
                "wheel": {
                    "filename": wheel.name,
                    "sha256": hashlib.sha256(wheel_bytes).hexdigest(),
                },
            }
        )
    )
    try:
        verify_prebuilt_wheel_manifest(wheel, repo)
    except RuntimeError as exc:
        assert "candidate_sha" in str(exc)
    else:
        raise AssertionError("stale candidate_sha passed manifest verification")


def test_xdist_worker_skips_mutation_and_receipt_write(
    monkeypatch: pytest.MonkeyPatch, tmp_path: Path
) -> None:
    import conftest

    monkeypatch.setenv("PYTEST_XDIST_WORKER", "gw0")
    monkeypatch.setenv(REBUILD_OPT_IN, "1")
    monkeypatch.setenv(PREBUILT_WHEEL_ENV, str(tmp_path / "missing.whl"))
    monkeypatch.delenv(REBUILD_OPT_OUT, raising=False)
    monkeypatch.setattr(conftest, "_probe_missing_test_hook_symbols", lambda: ())
    decision = conftest._ensure_test_hooks_binding(is_worker=conftest._is_xdist_worker())
    assert decision.action == PROCEED

    monkeypatch.setattr(conftest, "_probe_missing_test_hook_symbols", lambda: ("force_panic_for_test",))
    degraded = conftest._ensure_test_hooks_binding(is_worker=conftest._is_xdist_worker())
    assert degraded.action == DEGRADED
    assert "force_panic_for_test" in degraded.reason


def test_in_tree_venv_is_owned() -> None:
    repo = Path("/repo")
    assert venv_belongs_to_source_tree(repo / ".venv", repo / "src" / "python")


def test_worktree_against_shared_primary_venv_is_not_owned() -> None:
    """The exact TC-27 shape: pytest launched from a worktree while the
    interpreter is the primary checkout's shared `.venv`."""

    assert not venv_belongs_to_source_tree(
        "/home/u/projects/fathomdb/.venv",
        "/home/u/projects/fathomdb-worktrees/slice-5/src/python",
    )


def test_system_interpreter_is_not_owned() -> None:
    assert not venv_belongs_to_source_tree("/usr", "/repo/src/python")


def test_real_repo_layout_resolves() -> None:
    """Guards the `parents[1]` hop: `src/python` -> repo root, not `src`."""

    python_src_dir = Path(__file__).resolve().parent.parent
    repo_root = python_src_dir.parents[1]
    assert (repo_root / "src" / "python").resolve() == python_src_dir
    assert venv_belongs_to_source_tree(repo_root / ".venv", python_src_dir)


# --------------------------------------------------------------------------
# The probe surface (0.8.20 Slice 5 fix-7).
#
# The probe used to check ONLY `Engine._write_vector_for_test`, while the gate
# it drives protects all three `test-hooks` symbols. A binding with the two
# `Engine` methods but no module-level `force_panic_for_test` therefore read as
# "hooks present" -> PROCEED, the `requires_test_hooks` skips did not apply, and
# `test_panic_surfaces_as_python_exception` failed on a missing import instead
# of skipping cleanly. These tests run the probe against SYNTHETIC bindings, so
# they need no compiled extension.
# --------------------------------------------------------------------------


def _fake_binding(
    root: Path,
    *,
    engine_attrs: tuple[str, ...],
    module_attrs: tuple[str, ...],
    snapshot_pause_attrs: tuple[str, ...] = (),
    import_raises: bool = False,
) -> Path:
    """Materialize a stand-in `fathomdb._fathomdb` exposing exactly these names."""

    pkg = root / "fathomdb"
    pkg.mkdir(parents=True, exist_ok=True)
    (pkg / "__init__.py").write_text("")
    if import_raises:
        (pkg / "_fathomdb.py").write_text("raise ImportError('no compiled extension')\n")
        return root
    body = ["class Engine:", "    pass"]
    body += [f"Engine.{name} = lambda self, *a, **k: None" for name in engine_attrs]
    body += ["class _WalSnapshotPause:", "    pass"]
    body += [
        f"_WalSnapshotPause.{name} = lambda self, *a, **k: None"
        for name in snapshot_pause_attrs
    ]
    body += [
        f"def {name}():\n    return None"
        for name in module_attrs
        if name != "_WalSnapshotPause"
    ]
    (pkg / "_fathomdb.py").write_text("\n".join(body) + "\n")
    return root


def _run_probe(root: Path) -> tuple[str, ...]:
    env = dict(os.environ)
    env["PYTHONPATH"] = str(root)
    proc = subprocess.run(
        [sys.executable, "-c", probe_source()],
        cwd=str(root), env=env, capture_output=True, text=True,
    )
    return missing_symbols_from_probe(proc.returncode, proc.stdout)


def test_probe_accepts_a_complete_binding(tmp_path: Path) -> None:
    root = _fake_binding(
        tmp_path,
        engine_attrs=tuple(a for owner, a in TEST_HOOK_SYMBOLS if owner == "Engine"),
        module_attrs=tuple(a for owner, a in TEST_HOOK_SYMBOLS if owner is None),
        snapshot_pause_attrs=tuple(
            a for owner, a in TEST_HOOK_SYMBOLS if owner == "_WalSnapshotPause"
        ),
    )
    assert _run_probe(root) == ()


def test_probe_detects_a_partial_binding(tmp_path: Path) -> None:
    """The observed failure mode: both `Engine` hooks present, module-level
    `force_panic_for_test` absent. Must NOT read as "hooks present"."""

    root = _complete_binding_without(tmp_path, (None, "force_panic_for_test"))
    assert _run_probe(root) == ("force_panic_for_test",)


def _complete_binding_without(root: Path, missing: tuple[str | None, str]) -> Path:
    """Materialize the complete synthetic surface except one requested symbol."""

    return _fake_binding(
        root,
        engine_attrs=tuple(
            attribute
            for owner, attribute in TEST_HOOK_SYMBOLS
            if owner == "Engine" and (owner, attribute) != missing
        ),
        module_attrs=tuple(
            attribute
            for owner, attribute in TEST_HOOK_SYMBOLS
            if owner is None and (owner, attribute) != missing
        ),
        snapshot_pause_attrs=tuple(
            attribute
            for owner, attribute in TEST_HOOK_SYMBOLS
            if owner == "_WalSnapshotPause" and (owner, attribute) != missing
        ),
    )


def test_a_partial_binding_degrades_rather_than_proceeds(tmp_path: Path) -> None:
    """End-to-end over the seam conftest uses: probe -> `hooks_present` -> decide."""

    root = _fake_binding(
        tmp_path,
        engine_attrs=("_configure_vector_kind_for_test", "_write_vector_for_test"),
        module_attrs=(),
    )
    missing = _run_probe(root)
    decision = _decide(hooks_present=not missing, allow_rebuild=False)
    assert missing
    assert decision.action == DEGRADED, "a partial binding must never PROCEED"


def test_probe_reports_the_whole_surface_when_the_import_fails(tmp_path: Path) -> None:
    root = _fake_binding(tmp_path, engine_attrs=(), module_attrs=(), import_raises=True)
    assert _run_probe(root) == ALL_HOOK_SYMBOL_NAMES


def test_probe_output_that_cannot_be_parsed_fails_safe() -> None:
    """A crashed or garbled probe means DEGRADED, never PROCEED."""

    for stdout in ("", "Traceback (most recent call last):", "{not json", "[]", "null"):
        assert missing_symbols_from_probe(1, stdout) == ALL_HOOK_SYMBOL_NAMES
    assert missing_symbols_from_probe(0, "") == ()


def test_probe_reader_round_trips_the_json_contract() -> None:
    payload = json.dumps({"missing": ["force_panic_for_test"]})
    assert missing_symbols_from_probe(1, payload) == ("force_panic_for_test",)


def test_partial_note_only_fires_for_a_genuinely_partial_surface() -> None:
    assert partial_binding_note(()) is None
    assert partial_binding_note(ALL_HOOK_SYMBOL_NAMES) is None, (
        "a wholly absent surface is 'built WITHOUT test-hooks', not a partial build"
    )
    note = partial_binding_note(("force_panic_for_test",))
    assert note is not None and "force_panic_for_test" in note


def test_probed_symbols_match_the_rust_cfg_gates() -> None:
    """The probe inventory must exactly match the exposed Rust cfg surface."""

    lib_rs = (
        Path(__file__).resolve().parents[2]
        / "rust" / "crates" / "fathomdb-py" / "src" / "lib.rs"
    )
    missing, unexpected = hook_surface_drift(read_binding_source(lib_rs.parent))
    assert not missing, f"Rust cfg exposes unprobed hooks: {[hook_symbol_name(*symbol) for symbol in missing]}"
    assert not unexpected, (
        "probe inventory names hooks not exposed by Rust cfg: "
        f"{[hook_symbol_name(*symbol) for symbol in unexpected]}"
    )


def test_cfg_gated_python_callable_missing_from_inventory_is_rejected() -> None:
    """An unlisted cfg-gated `Engine` method must fail the inventory gate."""

    lib_rs = (
        Path(__file__).resolve().parents[2]
        / "rust" / "crates" / "fathomdb-py" / "src" / "lib.rs"
    )
    source = read_binding_source(lib_rs.parent)
    needle = """    #[cfg(feature = \"test-hooks\")]
    fn _checkpoint_at_rest_for_test"""
    mutation = """    #[cfg(feature = \"test-hooks\")]
    fn _unlisted_cfg_test_hook_for_test(&self) {}

"""
    assert needle in source
    mutated = source.replace(needle, mutation + needle, 1)

    missing, unexpected = hook_surface_drift(mutated)
    assert missing == (("Engine", "_unlisted_cfg_test_hook_for_test"),)
    assert not unexpected
