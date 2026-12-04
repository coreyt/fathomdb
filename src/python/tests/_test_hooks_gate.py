"""Pure decision logic for the dev-only `test-hooks` binding gate (TC-27).

`pyproject.toml [tool.maturin] features` deliberately ships only the
release feature set, so an editable install built by the documented
`pip install -e 'src/python[dev]'` has NO `test-hooks` surface
(`Engine._write_vector_for_test`, `force_panic_for_test`, ...). A handful
of tests need it.

`conftest.py` may build a non-editable candidate wheel and install its native
module into the source package. That gate-only mutation is permitted only
when the active environment belongs to the same checkout; a foreign/shared
environment is not an authorized candidate gate — that is TC-27.

The policy is therefore a three-way decision, kept here as a **pure
function** so it is unit-testable without a binding, a venv, or a
subprocess (see `test_test_hooks_gate.py`):

* ``PROCEED``  — nothing to do (hooks present, or not a source checkout).
* ``REBUILD``  — a rebuild is both authorized and safe; run it.
* ``DEGRADED`` — hooks are missing and a rebuild is not authorized/not
  safe. The suite still runs; the tests that need the hook surface are
  SKIPPED with `reason`, never silently passed.
* ``CONTRADICTORY`` — the environment both requests and forbids a
  rebuild. A configuration error; raise.

`DEGRADED` is what keeps the default `pytest` path green-but-honest: a
clean editable checkout collects and runs, and the hook-dependent tests
report as real skips carrying `reason`.
"""

from __future__ import annotations

import hashlib
import json
import importlib.machinery
import os
import re
import shutil
import subprocess
import tempfile
import zipfile
from collections.abc import Sequence
from dataclasses import dataclass
from pathlib import Path
from pathlib import PurePosixPath

_DEFAULT_HOOK_CONTRACT = (
    Path(__file__).resolve().parents[3]
    / "scripts"
    / "release"
    / "smoke"
    / "python-test-hooks-v1.json"
)


def load_test_hook_symbols(
    path: Path = _DEFAULT_HOOK_CONTRACT,
) -> tuple[tuple[str | None, str], ...]:
    """Load and strictly validate the private Python hook inventory."""

    payload = json.loads(path.read_text(encoding="utf-8"))
    if set(payload) != {"schema_version", "symbols"}:
        raise ValueError("test-hook contract must contain only schema_version and symbols")
    if payload["schema_version"] != "fathomdb.python-test-hooks/v1":
        raise ValueError("unsupported test-hook contract schema")
    symbols: list[tuple[str | None, str]] = []
    for row in payload["symbols"]:
        if not isinstance(row, dict) or set(row) != {"owner", "attribute"}:
            raise ValueError("invalid test-hook symbol row")
        owner = row["owner"]
        attribute = row["attribute"]
        if owner is not None and not isinstance(owner, str):
            raise ValueError("test-hook owner must be a string or null")
        if not isinstance(attribute, str) or not attribute:
            raise ValueError("test-hook attribute must be a non-empty string")
        symbols.append((owner, attribute))
    if not symbols or len(symbols) != len(set(symbols)):
        raise ValueError("test-hook contract must be non-empty and unique")
    return tuple(symbols)


#: Every callable the `test-hooks` cfg exposes through the Python binding. The
#: JSON contract is also consumed by installed-wheel and CI controls, so those
#: consumers cannot silently disagree about a partial private binding.
TEST_HOOK_SYMBOLS = load_test_hook_symbols()


_ATTRIBUTE_FUNCTION = re.compile(
    r"(?ms)^(?P<attributes>(?:[ \t]*#\[[^\n]*\]\n)*)"
    r"[ \t]*(?:pub(?:\([^)]*\))?\s+)?fn\s+"
    r"(?P<name>[A-Za-z_][A-Za-z0-9_]*)(?:<[^>]*>)?\s*\("
)


def read_binding_source(binding_dir: Path) -> str:
    """Read registration and implementation owners in source order."""

    return "\n".join(
        (binding_dir / name).read_text(encoding="utf-8")
        for name in ("lib.rs", "engine.rs", "test_support.rs")
    )


def _has_test_hooks_cfg(attributes: str) -> bool:
    """Return whether a contiguous Rust attribute group gates `test-hooks`."""

    return 'feature = "test-hooks"' in attributes


def _python_name(attributes: str, rust_name: str) -> str:
    """Resolve a PyO3 `name =` override, otherwise retain the Rust name."""

    matched = re.search(r'\bname\s*=\s*"(?P<name>[^"]+)"', attributes)
    return matched.group("name") if matched else rust_name


def _cfg_registration_exists(source: str, registration: str) -> bool:
    """Return whether a module registration is itself behind `test-hooks`."""

    pattern = re.compile(
        r'(?ms)^[ \t]*#\[cfg\([^\n]*feature = "test-hooks"[^\n]*\)\]\n'
        + r"[ \t]*"
        + re.escape(registration)
    )
    return bool(pattern.search(source))


def _function_symbols(
    block: str, owner: str | None, *, require_cfg: bool
) -> set[tuple[str | None, str]]:
    """Derive exposed PyO3 function names from one Rust implementation block."""

    symbols: set[tuple[str | None, str]] = set()
    for matched in _ATTRIBUTE_FUNCTION.finditer(block):
        attributes = matched.group("attributes")
        if require_cfg and not _has_test_hooks_cfg(attributes):
            continue
        symbols.add((owner, _python_name(attributes, matched.group("name"))))
    return symbols


def _slice_between(source: str, start_marker: str, end_marker: str) -> str:
    """Return a stable named source region, refusing ambiguous Rust layouts."""

    start = source.find(start_marker)
    if start < 0:
        raise ValueError(f"missing Rust marker: {start_marker}")
    end = source.find(end_marker, start)
    if end < 0:
        raise ValueError(f"missing Rust marker after {start_marker}: {end_marker}")
    return source[start:end]


def rust_test_hook_symbols(source: str) -> set[tuple[str | None, str]]:
    """Derive the complete cfg-gated Python-callable test-hook surface.

    The parser is deliberately narrow and fail-closed to this binding's PyO3
    grammar: `Engine` methods require their own cfg attributes; a private
    pyclass requires both a cfg class declaration and cfg module registration;
    module functions require both cfg `#[pyfunction]` declaration and cfg
    `wrap_pyfunction!` registration.  This distinguishes the Python-exposed
    `_native_raw_wal_checkpoint_for_test` name from its Rust implementation.
    """

    symbols: set[tuple[str | None, str]] = set()
    if "m.add_class::<PyEngine>()?;" in source:
        engine = _slice_between(source, "#[pymethods]\nimpl PyEngine", "// ===== Test hooks")
        symbols.update(_function_symbols(engine, "Engine", require_cfg=True))

    pyclass = re.compile(
        r"(?ms)^(?P<attributes>(?:[ \t]*#\[[^\n]*\]\n)*)"
        r"[ \t]*(?:pub(?:\([^)]*\))?\s+)?struct\s+"
        r"(?P<rust_name>[A-Za-z_][A-Za-z0-9_]*)"
    )
    for matched in pyclass.finditer(source):
        attributes = matched.group("attributes")
        if not _has_test_hooks_cfg(attributes) or "#[pyclass" not in attributes:
            continue
        rust_name = matched.group("rust_name")
        python_name = _python_name(attributes, rust_name)
        registration = f"m.add_class::<{rust_name}>()?;"
        if not _cfg_registration_exists(source, registration):
            continue
        symbols.add((None, python_name))
        methods = _slice_between(
            source,
            f'#[cfg(feature = "test-hooks")]\n#[pymethods]\nimpl {rust_name}',
            "// ===== Test hooks",
        )
        symbols.update(_function_symbols(methods, python_name, require_cfg=False))

    for matched in _ATTRIBUTE_FUNCTION.finditer(source):
        attributes = matched.group("attributes")
        if not _has_test_hooks_cfg(attributes) or "#[pyfunction" not in attributes:
            continue
        rust_name = matched.group("name")
        registration = f"m.add_function(wrap_pyfunction!({rust_name}, &m)?)?;"
        if _cfg_registration_exists(source, registration):
            symbols.add((None, _python_name(attributes, rust_name)))
    return symbols


def hook_surface_drift(
    source: str,
) -> tuple[tuple[tuple[str | None, str], ...], tuple[tuple[str | None, str], ...]]:
    """Return `(missing_from_inventory, unexpected_in_inventory)` for Rust source."""

    actual = rust_test_hook_symbols(source)
    inventory = set(TEST_HOOK_SYMBOLS)
    return (
        tuple(sorted(actual - inventory, key=lambda symbol: hook_symbol_name(*symbol))),
        tuple(sorted(inventory - actual, key=lambda symbol: hook_symbol_name(*symbol))),
    )


#: Opt in to letting conftest build and install a candidate test-hooks wheel.
REBUILD_OPT_IN = "FATHOMDB_TESTS_ALLOW_REBUILD"

#: Legacy opt-out. Predates `REBUILD_OPT_IN`; now merely reasserts the default.
REBUILD_OPT_OUT = "FATHOMDB_TESTS_NO_REBUILD"

#: Gate-owned output path for the current-candidate native artifact receipt.
REBUILD_RECEIPT_PATH = "FATHOMDB_TESTS_RECEIPT"

#: Per-gate value that prevents an earlier receipt from satisfying a later run.
REBUILD_RECEIPT_NONCE = "FATHOMDB_TESTS_RECEIPT_NONCE"

#: Opt in to installing a prebuilt candidate test-hooks wheel from `$RUNNER_TEMP`.
PREBUILT_WHEEL_ENV = "FATHOMDB_TESTS_PREBUILT_WHEEL"

#: Optional override for the artifact manifest certifying `PREBUILT_WHEEL_ENV`.
PREBUILT_MANIFEST_ENV = "FATHOMDB_TESTS_PREBUILT_MANIFEST"

#: Schema identifier for the prebuilt Linux test artifact manifest.
LINUX_TEST_ARTIFACTS_SCHEMA = "fathomdb.linux-test-artifacts/v1"

PROCEED = "proceed"
REBUILD = "rebuild"
PREBUILT = "prebuilt"
DEGRADED = "degraded"
CONTRADICTORY = "contradictory"

#: Marker applied to tests that need the `test-hooks` surface. Registered in
#: `pyproject.toml [tool.pytest.ini_options] markers`.
REQUIRES_HOOKS_MARKER = "requires_test_hooks"

_MANUAL_BUILD_HINT = (
    "run ./scripts/agent-test.sh --tier=heavy from the repository root with "
    "a checkout-owned .venv"
)


def clean_candidate_sha(repo_root: Path) -> str:
    """Return exact HEAD only when tracked and visible untracked state is clean."""

    candidate_sha = subprocess.check_output(
        ["git", "rev-parse", "HEAD"], cwd=repo_root, text=True
    ).strip()
    if re.fullmatch(r"[0-9a-f]{40}", candidate_sha) is None:
        raise RuntimeError(f"candidate HEAD is not a full Git SHA: {candidate_sha!r}")
    status = subprocess.check_output(
        ["git", "status", "--porcelain", "--untracked-files=all"],
        cwd=repo_root,
        text=True,
    )
    if status:
        raise RuntimeError(f"candidate artifact build requires a clean worktree:\n{status}")
    return candidate_sha


def candidate_wheel_command(python: str, output: Path) -> tuple[str, ...]:
    """Return the locked, non-editable candidate-wheel build command."""

    return (
        python,
        "-m",
        "maturin",
        "build",
        "--locked",
        "--release",
        "--out",
        str(output),
        "--features",
        "pyo3/extension-module,test-hooks,default-embedder,default-reranker",
    )


def _is_native_module_name(name: str) -> bool:
    return name.startswith("_fathomdb") and any(
        name.endswith(suffix) for suffix in importlib.machinery.EXTENSION_SUFFIXES
    )


def replace_native_module_from_wheel(wheel: Path, package_dir: Path) -> Path:
    """Install exactly one native module from a non-editable candidate wheel.

    Existing ignored source-tree modules are removed so none can shadow the
    wheel artifact. The replacement itself is written beside the destination
    and atomically renamed into place.
    """

    with zipfile.ZipFile(wheel) as archive:
        members = [
            name
            for name in archive.namelist()
            if PurePosixPath(name).parent == PurePosixPath("fathomdb")
            and _is_native_module_name(PurePosixPath(name).name)
        ]
        if len(members) != 1:
            raise ValueError(
                f"candidate wheel must contain exactly one fathomdb native module; got {members}"
            )
        member = members[0]
        for stale in package_dir.glob("_fathomdb*"):
            if _is_native_module_name(stale.name):
                if stale.is_dir() and not stale.is_symlink():
                    raise ValueError(f"native module path is unexpectedly a directory: {stale}")
                stale.unlink()
        destination = package_dir / PurePosixPath(member).name
        temporary_name: str | None = None
        try:
            with archive.open(member) as source, tempfile.NamedTemporaryFile(
                dir=package_dir,
                prefix=f".{destination.name}.",
                delete=False,
            ) as temporary:
                temporary_name = temporary.name
                shutil.copyfileobj(source, temporary)
                temporary.flush()
                os.fsync(temporary.fileno())
            os.replace(temporary_name, destination)
            temporary_name = None
        finally:
            if temporary_name is not None:
                Path(temporary_name).unlink(missing_ok=True)
    return destination


def verify_prebuilt_wheel_manifest(
    wheel_path: Path,
    repo_root: Path,
    manifest_path: Path | None = None,
) -> tuple[str, Path]:
    """Verify that a prebuilt candidate wheel matches clean HEAD and its manifest."""

    if not wheel_path.is_absolute():
        raise ValueError(f"{PREBUILT_WHEEL_ENV} must be an absolute path: {wheel_path}")
    if wheel_path.is_symlink() or not wheel_path.is_file():
        raise FileNotFoundError(
            f"{PREBUILT_WHEEL_ENV} must point to an existing regular wheel file: {wheel_path}"
        )
    resolved_repo = repo_root.resolve()
    resolved_wheel = wheel_path.resolve()
    if resolved_wheel.is_relative_to(resolved_repo):
        raise RuntimeError(
            f"{PREBUILT_WHEEL_ENV} must be staged outside the repository checkout: {resolved_wheel}"
        )

    resolved_manifest = (
        manifest_path
        if manifest_path is not None
        else resolved_wheel.parent / "manifest.json"
    )
    if resolved_manifest.is_symlink() or not resolved_manifest.is_file():
        raise FileNotFoundError(
            f"prebuilt test-artifact manifest missing or symlinked: {resolved_manifest}"
        )
    payload = json.loads(resolved_manifest.read_text(encoding="utf-8"))
    if not isinstance(payload, dict) or payload.get("schema") != LINUX_TEST_ARTIFACTS_SCHEMA:
        raise RuntimeError(
            f"unsupported prebuilt test-artifact manifest schema in {resolved_manifest}"
        )
    candidate_sha = clean_candidate_sha(repo_root)
    manifest_sha = payload.get("candidate_sha")
    if manifest_sha != candidate_sha:
        raise RuntimeError(
            f"prebuilt artifact manifest candidate_sha {manifest_sha!r} != HEAD {candidate_sha!r}"
        )
    wheel_entry = payload.get("wheel")
    if not isinstance(wheel_entry, dict):
        raise RuntimeError(f"prebuilt artifact manifest missing wheel entry: {resolved_manifest}")
    expected_filename = wheel_entry.get("filename")
    expected_sha256 = wheel_entry.get("sha256")
    if not isinstance(expected_filename, str) or expected_filename != resolved_wheel.name:
        raise RuntimeError(
            f"prebuilt wheel filename {resolved_wheel.name!r} != manifest {expected_filename!r}"
        )
    if (
        not isinstance(expected_sha256, str)
        or re.fullmatch(r"[0-9a-f]{64}", expected_sha256) is None
    ):
        raise RuntimeError(f"prebuilt wheel manifest digest is invalid: {expected_sha256!r}")
    actual_sha256 = hashlib.sha256(resolved_wheel.read_bytes()).hexdigest()
    if actual_sha256 != expected_sha256:
        raise RuntimeError(
            f"prebuilt wheel SHA-256 mismatch: {actual_sha256} != {expected_sha256}"
        )
    return candidate_sha, resolved_wheel


def write_candidate_receipt_atomic(
    receipt: Path,
    *,
    candidate_sha: str,
    module_path: Path,
    module_sha256: str,
    nonce: str,
) -> None:
    """Atomically persist the candidate-bound native-module receipt."""

    if re.fullmatch(r"[0-9a-f]{40}", candidate_sha) is None:
        raise ValueError("candidate SHA must be a full lowercase Git SHA")
    if re.fullmatch(r"[0-9a-f]{64}", module_sha256) is None:
        raise ValueError("module SHA-256 must be 64 lowercase hexadecimal characters")
    if not nonce:
        raise ValueError("receipt nonce must be non-empty")
    payload = {
        "schema": "fathomdb.python-test-hooks-receipt/v1",
        "candidate_sha": candidate_sha,
        "module_path": str(module_path.resolve()),
        "module_sha256": module_sha256,
        "nonce": nonce,
    }
    receipt.parent.mkdir(parents=True, exist_ok=True)
    temporary_name: str | None = None
    try:
        with tempfile.NamedTemporaryFile(
            mode="w",
            encoding="utf-8",
            dir=receipt.parent,
            prefix=f".{receipt.name}.",
            delete=False,
        ) as temporary:
            temporary_name = temporary.name
            json.dump(payload, temporary, sort_keys=True)
            temporary.write("\n")
            temporary.flush()
            os.fsync(temporary.fileno())
        os.replace(temporary_name, receipt)
        temporary_name = None
    finally:
        if temporary_name is not None:
            Path(temporary_name).unlink(missing_ok=True)


@dataclass(frozen=True)
class Decision:
    """What `conftest.py` should do about a missing `test-hooks` surface."""

    action: str
    reason: str

    @property
    def is_degraded(self) -> bool:
        return self.action == DEGRADED


def hook_symbol_name(owner: str | None, attribute: str) -> str:
    """Render one `TEST_HOOK_SYMBOLS` entry for humans (`Engine.foo` / `foo`)."""

    return f"{owner}.{attribute}" if owner else attribute


#: Every hook symbol, rendered. Also the fail-safe "assume nothing is there" answer.
ALL_HOOK_SYMBOL_NAMES: tuple[str, ...] = tuple(
    hook_symbol_name(owner, attribute) for owner, attribute in TEST_HOOK_SYMBOLS
)


def probe_source() -> str:
    """Source for the CHILD-process probe that reports which hook symbols are absent.

    Kept here, next to `TEST_HOOK_SYMBOLS`, so the probed set and the gated set
    cannot drift apart. It must run in a child: importing the hook-less
    extension into the pytest process dlopen()s it, and a later `maturin
    develop` that overwrites the `.so` can never be re-imported in the same
    process (see `conftest._probe_missing_test_hook_symbols`).

    Contract: prints one JSON object `{"missing": [...]}` on stdout and exits 0
    only when NOTHING is missing.
    """

    symbols = repr([[owner, attribute] for owner, attribute in TEST_HOOK_SYMBOLS])
    return (
        "import json, sys\n"
        f"SYMBOLS = {symbols}\n"
        f"ALL = {list(ALL_HOOK_SYMBOL_NAMES)!r}\n"
        "try:\n"
        "    from fathomdb import _fathomdb\n"
        "except Exception as exc:\n"
        "    print(json.dumps({'missing': ALL, 'error': repr(exc)}))\n"
        "    sys.exit(1)\n"
        "missing = []\n"
        "for owner, attribute in SYMBOLS:\n"
        "    target = _fathomdb if owner is None else getattr(_fathomdb, owner, None)\n"
        "    if target is None or not hasattr(target, attribute):\n"
        "        missing.append(attribute if owner is None else owner + '.' + attribute)\n"
        "print(json.dumps({'missing': missing}))\n"
        "sys.exit(1 if missing else 0)\n"
    )


def missing_symbols_from_probe(returncode: int, stdout: str) -> tuple[str, ...]:
    """Pure reader for `probe_source()`'s output. Returns the absent symbols.

    Fail-safe: a probe that crashed, or whose output we cannot parse, is
    reported as the WHOLE surface being missing. The consequence of that is
    DEGRADED — visible skips — never a PROCEED that would let the marked tests
    run against a surface that is not there.
    """

    if returncode == 0:
        return ()
    for line in reversed(stdout.strip().splitlines()):
        try:
            payload = json.loads(line)
        except ValueError:
            continue
        missing = payload.get("missing") if isinstance(payload, dict) else None
        if isinstance(missing, list) and missing:
            return tuple(str(name) for name in missing)
        break
    return ALL_HOOK_SYMBOL_NAMES


def partial_binding_note(missing: Sequence[str]) -> str | None:
    """Extra reason line when SOME hook symbols are present and others are not.

    A partial binding is the case the single-symbol probe used to mis-read as
    "hooks present"; say so explicitly, because "built WITHOUT test-hooks" would
    be a misleading diagnosis for it.
    """

    if not missing or len(missing) >= len(TEST_HOOK_SYMBOLS):
        return None
    return (
        "PARTIAL `test-hooks` binding: the installed extension exposes part of the hook "
        f"surface but is MISSING {', '.join(missing)} — usually a stale or interrupted "
        "build. Treating the surface as UNAVAILABLE."
    )


def venv_belongs_to_source_tree(venv_prefix: str | Path, python_src_dir: str | Path) -> bool:
    """True if the running interpreter's environment lives INSIDE the repo that
    owns `python_src_dir` (i.e. `src/python`).

    This is the TC-27 test, stated positively: a gate that mutates the source
    package's ignored native artifact is only intended when the environment
    and checkout already belong together. A venv rooted anywhere else — the canonical
    example being the primary checkout's `/…/fathomdb/.venv` while
    `python_src_dir` is `/…/fathomdb-worktrees/<slice>/src/python` — is a
    SHARED environment we must not silently repoint.

    A system interpreter (`sys.prefix == /usr`) is likewise "not ours" and
    correctly returns False.
    """

    repo_root = Path(python_src_dir).resolve().parents[1]
    try:
        Path(venv_prefix).resolve().relative_to(repo_root)
    except ValueError:
        return False
    return True


def decide(
    *,
    is_source_tree: bool,
    hooks_present: bool,
    allow_rebuild: bool,
    forbid_rebuild: bool,
    venv_owned_by_source_tree: bool,
    prebuilt_wheel: bool = False,
) -> Decision:
    """Pure `test-hooks` policy. No I/O, no environment access, no subprocess.

    Callers supply the six observations; `conftest.py` gathers them.
    """

    if not is_source_tree:
        return Decision(
            PROCEED,
            "not an editable-install checkout (release-surface tests run against a "
            "pip-installed wheel); nothing to build",
        )
    if allow_rebuild and forbid_rebuild:
        return Decision(
            CONTRADICTORY,
            f"contradictory configuration: {REBUILD_OPT_IN}=1 asks for a rebuild while "
            f"{REBUILD_OPT_OUT}=1 forbids one. Unset one of them.",
        )
    if allow_rebuild and prebuilt_wheel:
        return Decision(
            CONTRADICTORY,
            f"contradictory configuration: {REBUILD_OPT_IN}=1 asks for a rebuild while "
            f"{PREBUILT_WHEEL_ENV} supplies a prebuilt candidate wheel. Unset one of them.",
        )
    if prebuilt_wheel and forbid_rebuild:
        return Decision(
            CONTRADICTORY,
            f"contradictory configuration: {PREBUILT_WHEEL_ENV} requests installing a prebuilt "
            f"candidate wheel while {REBUILD_OPT_OUT}=1 forbids candidate mutation. Unset one of them.",
        )
    # An explicitly authorized gate run is a provenance check, not merely a
    # symbol-presence check. A warm source-tree extension may have been built
    # from an older commit, so it must not short-circuit the current candidate.
    if allow_rebuild:
        if not venv_owned_by_source_tree:
            return Decision(
                DEGRADED,
                f"{REBUILD_OPT_IN}=1 authorized a rebuild, but the active Python environment "
                "does NOT live inside this source tree, so it is a SHARED or system "
                "environment rather than this checkout's candidate gate (TC-27). Refusing.\n"
                "  * run the tests from a venv created inside this checkout, or\n"
                f"  * build it yourself from the tree that owns that venv:  {_MANUAL_BUILD_HINT}",
            )
        return Decision(
            REBUILD,
            "authorized candidate-fresh rebuild in an environment owned by this source tree",
        )
    if prebuilt_wheel:
        if not venv_owned_by_source_tree:
            return Decision(
                DEGRADED,
                f"{PREBUILT_WHEEL_ENV} supplied a prebuilt candidate wheel, but the active Python "
                "environment does NOT live inside this source tree, so it is a SHARED or system "
                "environment rather than this checkout's candidate gate (TC-27). Refusing.\n"
                "  * run the tests from a venv created inside this checkout, or\n"
                f"  * build it yourself from the tree that owns that venv:  {_MANUAL_BUILD_HINT}",
            )
        return Decision(
            PREBUILT,
            "authorized prebuilt candidate wheel installation in an environment owned by this source tree",
        )
    if hooks_present:
        return Decision(PROCEED, "the installed binding already exposes the test-hooks surface")
    if forbid_rebuild:
        return Decision(
            DEGRADED,
            f"the installed `fathomdb` binding was built WITHOUT `test-hooks`, and "
            f"{REBUILD_OPT_OUT}=1 forbids rebuilding it. "
            f"Build it yourself to run these: {_MANUAL_BUILD_HINT}",
        )
    if not allow_rebuild:
        return Decision(
            DEGRADED,
            "the installed `fathomdb` binding was built WITHOUT `test-hooks`, and this "
            "conftest will not rebuild it unattended because candidate native generation "
            "mutates an ignored artifact in this source package (TC-27).\n"
            f"  * authorize it here, from a private environment owned by this checkout:  "
            f"{REBUILD_OPT_IN}=1 pytest ...\n"
            f"  * or build it yourself:  {_MANUAL_BUILD_HINT}\n"
            "  * `scripts/agent-test.sh` authorizes this automatically when it runs the "
            "in-tree `.venv`.",
        )
    raise AssertionError("unreachable test-hooks gate state")


def skip_reason(reason: str) -> str:
    """Render `Decision.reason` as the skip message attached to hook-dependent tests."""

    return f"test-hooks surface unavailable — {reason}"
