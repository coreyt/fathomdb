#!/usr/bin/env python3
"""Fast-tier self-tests for the permanent test-target coverage pieces.

Covers `scripts/lib/test_targets.py` (the shared requirement reader),
`scripts/check-test-target-coverage.py` (RH-15), and the skip contract and
CUDA preflight of `scripts/test-feature-complete.sh` (RH-14). No build, no
network, no GPU.
"""

from __future__ import annotations

import importlib.util
import json
from pathlib import Path
import shutil
import tempfile
from types import ModuleType
from typing import Any, Callable


ROOT = Path(__file__).resolve().parents[2]
FIXTURE_CRATE = ROOT / "scripts" / "tests" / "fixtures" / "test-targets" / "crate"
HOST = "x86_64-unknown-linux-gnu"


def load(name: str, path: Path) -> ModuleType:
    spec = importlib.util.spec_from_file_location(name, path)
    if spec is None or spec.loader is None:
        raise AssertionError(f"cannot load {path}")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def expect_error(error: type, call: Callable[[], Any], fragment: str) -> None:
    try:
        call()
    except error as exc:
        assert fragment in str(exc), (fragment, str(exc))
        return
    raise AssertionError(f"expected {error.__name__} containing {fragment!r}")


def copy_fixture(directory: Path) -> Path:
    root = directory / "crate"
    shutil.copytree(FIXTURE_CRATE, root)
    return root


def test_cfg_parsing(tt: ModuleType) -> None:
    ast = tt.parse_cfg(
        'all(feature = "hooks", not(any(windows, target_os = "macos")), test)'
    )
    assert tt.canonical_cfg(ast) == (
        'all(feature = "hooks", not(target_os = "macos"), not(windows), test)'
    )
    assert tt.canonical_cfg(tt.parse_cfg("any(unix, not(unix))")) is None
    for bad in ("feature = hooks", "all(unix", "all(unix) trailing", "any(,)"):
        expect_error(tt.TestTargetsError, lambda bad=bad: tt.parse_cfg(bad), "cfg")
    linux = tt.host_assignment(HOST)
    assert linux(("atom", "unix", None)) is True
    assert linux(("atom", "target_os", "linux")) is True
    assert linux(("atom", "target_arch", "aarch64")) is False
    assert linux(("atom", "windows", None)) is False
    expect_error(
        tt.TestTargetsError, lambda: linux(("atom", "sanitize", "address")), "sanitize"
    )


def test_read_fixture_workspace(tt: ModuleType) -> None:
    (crate,) = tt.read_workspace(FIXTURE_CRATE)
    assert crate.name == "hs_fixture"
    summary = {t.name: (t.source, t.required_features, t.cfg) for t in crate.targets}
    assert summary == {
        "broken": ("tests/broken.rs", (), None),
        "extra": ("tests/extra.rs", (), 'all(feature = "extra", feature = "hooks")'),
        "hooked": ("tests/hooked.rs", (), 'feature = "hooks"'),
        "platform": ("tests/platform.rs", (), "unix"),
        "plain": ("tests/plain.rs", (), None),
        "required": ("tests/required.rs", ("hooks",), None),
    }, summary
    assert tt.feature_closure(crate, ("extra",)) == frozenset({"extra", "hooks"})
    requirements = {t.name: tt.requirement(crate, t) for t in crate.targets}
    assert requirements == {
        "broken": (),
        "extra": ("extra",),
        "hooked": ("hooks",),
        "platform": (),
        "plain": (),
        "required": ("hooks",),
    }
    assert tt.derive_matrix([crate]) == [
        ("hs_fixture", ()),
        ("hs_fixture", ("extra",)),
        ("hs_fixture", ("hooks",)),
    ]


def test_matrix_round_trip(tt: ModuleType) -> None:
    entries = [("b", ("x", "y")), ("a", ())]
    text = tt.render_matrix(entries)
    assert "do not edit" in text and "--write-matrix" in text
    with tempfile.TemporaryDirectory() as directory:
        path = Path(directory) / "matrix.toml"
        path.write_text(text)
        assert tt.load_matrix(path) == [("a", ()), ("b", ("x", "y"))]
    assert tt.render_matrix(entries) == tt.render_matrix(list(reversed(entries)))


def test_coverage_check(tt: ModuleType) -> None:
    crates = tt.read_workspace(FIXTURE_CRATE)
    complete = tt.derive_matrix(crates)
    workspace = {"hs_fixture": frozenset()}
    failures, gate_only = tt.check_coverage(crates, workspace, complete, [], HOST)
    assert failures == [], failures
    assert gate_only == [
        "hs_fixture::extra",
        "hs_fixture::hooked",
        "hs_fixture::required",
    ]

    # An uncovered required-features target and an uncovered file-level cfg
    # target are named; the missing matrix entry is also drift.
    without_hooks = [entry for entry in complete if entry[1] != ("hooks",)]
    failures, _ = tt.check_coverage(crates, workspace, without_hooks, [], HOST)
    text = "\n".join(failures)
    assert "hs_fixture::required" in text and "hs_fixture::hooked" in text, text
    assert "drift" in text, text
    without_extra = [entry for entry in complete if entry[1] != ("extra",)]
    failures, _ = tt.check_coverage(crates, workspace, without_extra, [], HOST)
    assert any("hs_fixture::extra" in f and "not covered" in f for f in failures), (
        failures
    )

    # Matrix drift alone.
    failures, _ = tt.check_coverage(
        crates, workspace, complete + [("hs_fixture", ("bogus",))], [], HOST
    )
    assert len(failures) == 1 and "drift" in failures[0], failures

    # Stale allowlist entries: a target that does not exist, and one the
    # feature-complete gate does not run. (A single test in a workspace-run
    # target may be item-gated and run by the gate, so only the runtime skip
    # contract can call it stale.)
    for entry in (
        {"id": "hs_fixture::gone", "class": "ignored-by-design", "reason": "r"},
        {"id": "hs_fixture::plain", "class": "ignored-by-design", "reason": "r"},
    ):
        failures, _ = tt.check_coverage(crates, workspace, complete, [entry], HOST)
        assert len(failures) == 1 and "stale" in failures[0], (entry, failures)
    single = {
        "id": "hs_fixture::plain::runs",
        "class": "ignored-by-design",
        "reason": "r",
    }
    assert tt.check_coverage(crates, workspace, complete, [single], HOST)[0] == []
    ok_entry = {
        "id": "hs_fixture::hooked::hooked",
        "class": "opt-in-experiment",
        "exclude": True,
        "reason": "r",
    }
    assert tt.check_coverage(crates, workspace, complete, [ok_entry], HOST)[0] == []
    # An opt-in experiment is never run by the gate: its entry must exclude it,
    # and only a single test can be excluded.
    not_excluded = {k: v for k, v in ok_entry.items() if k != "exclude"}
    failures, _ = tt.check_coverage(crates, workspace, complete, [not_excluded], HOST)
    assert len(failures) == 1 and "exclude" in failures[0], failures
    whole_target = dict(ok_entry, id="hs_fixture::hooked")
    failures, _ = tt.check_coverage(crates, workspace, complete, [whole_target], HOST)
    assert len(failures) == 1 and "exclude" in failures[0], failures
    for malformed in (
        {"id": "hs_fixture::hooked", "class": "because", "reason": "r"},
        {"id": "hs_fixture::hooked", "class": "opt-in-experiment", "reason": ""},
    ):
        failures, _ = tt.check_coverage(crates, workspace, complete, [malformed], HOST)
        assert failures, malformed

    # A target no gate can run on a host needs a platform-excluded entry whose
    # `excluded_on` predicate names the hosts it applies to; elsewhere the entry
    # is inert, and it is stale only on a matching host that covers the target.
    windows = "x86_64-pc-windows-msvc"
    failures, _ = tt.check_coverage(crates, workspace, complete, [], windows)
    assert any("hs_fixture::platform" in f for f in failures), failures
    excluded = {
        "id": "hs_fixture::platform",
        "class": "platform-excluded",
        "excluded_on": "not(unix)",
        "reason": "unix only",
    }
    for host in (HOST, windows, "aarch64-unknown-linux-gnu", "aarch64-apple-darwin"):
        assert (
            tt.check_coverage(crates, workspace, complete, [excluded], host)[0] == []
        ), host
    wrong_host = dict(excluded, excluded_on="unix")
    failures, _ = tt.check_coverage(crates, workspace, complete, [wrong_host], HOST)
    assert len(failures) == 1 and "stale" in failures[0], failures
    missing = {k: v for k, v in excluded.items() if k != "excluded_on"}
    failures, _ = tt.check_coverage(crates, workspace, complete, [missing], windows)
    assert any("excluded_on" in f for f in failures), failures

    # Unknown cfg atoms in a target's file cfg fail closed.
    with tempfile.TemporaryDirectory() as directory:
        root = copy_fixture(Path(directory))
        (root / "tests" / "odd.rs").write_text('#![cfg(sanitize = "address")]\n')
        expect_error(
            tt.TestTargetsError,
            lambda: tt.derive_matrix(tt.read_workspace(root)),
            "sanitize",
        )

    with tempfile.TemporaryDirectory() as directory:
        root = copy_fixture(Path(directory))
        (root / "tests" / "new_gated.rs").write_text(
            '#![cfg(feature = "extra")]\n\n#[test]\nfn new_gated() {}\n'
        )
        grown = tt.read_workspace(root)
        failures, _ = tt.check_coverage(grown, workspace, complete, [], HOST)
        assert failures == [], failures
        (root / "tests" / "needs_other.rs").write_text(
            '#![cfg(all(feature = "hooks", not(feature = "extra")))]\n\n#[test]\nfn x() {}\n'
        )
        failures, _ = tt.check_coverage(
            tt.read_workspace(root), workspace, complete, [], HOST
        )
        assert failures == [], failures


def test_run_pairs(fc: ModuleType) -> None:
    """Tests present under a matrix set but not under the workspace features
    (whole targets or item-level `#[cfg(feature = ...)]` tests) are run once,
    under the smallest set that has them; excluded tests are not run."""

    recorded = json.loads(
        (
            ROOT
            / "scripts/tests/fixtures/test-targets/json/inventory-base-hooks.json"
        ).read_text()
    )
    messages = "".join(json.dumps(m) + "\n" for m in recorded["messages"])

    def lister(executable: str) -> tuple[str, str]:
        listing = recorded["listings"][executable]
        return listing["list"], listing["ignored"]

    hooks = fc.parse_listing(messages, lister)
    assert hooks == {
        "lib": {"tests::unit_in_lib"},
        "extra": set(),
        "hooked": {"hooked"},
        "plain": {"ignored_by_design", "runs", "second"},
        "platform": {"on_unix"},
        "required": {"required"},
    }, hooks
    workspace = {
        "lib": {"tests::unit_in_lib"},
        "plain": {"ignored_by_design", "runs"},
        "platform": {"on_unix"},
    }
    both = {label: set(tests) for label, tests in hooks.items()}
    both["plain"] = both["plain"] | {"only_with_both"}
    pairs = fc.run_pairs(
        workspace,
        {("hooks",): hooks, ("extra", "hooks"): both},
        excluded={"required::required"},
    )
    assert pairs == [
        (("hooks",), {"hooked": ["hooked"], "plain": ["second"]}),
        (("extra", "hooks"), {"plain": ["only_with_both"]}),
    ], pairs
    assert fc.selector("lib") == ["--lib"]
    assert fc.selector("bin:fathomdb") == ["--bin", "fathomdb"]
    assert fc.selector("plain") == ["--test", "plain"]


def feature_complete_output() -> str:
    return (
        "warning: skipping an unused dependency during the build\n"
        "     Running unittests src/lib.rs (target/debug/deps/hs_fixture-89ab)\n"
        "\n"
        "running 1 test\n"
        "test tests::unit_in_lib ... ok\n"
        "\n"
        "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out\n"
        "\n"
        "     Running tests/plain.rs (target/debug/deps/plain-0123)\n"
        "\n"
        "running 3 tests\n"
        "test ignored_by_design ... ignored, ignored by design\n"
        "test runs ... [SKIP] no GPU visible\n"
        "ok\n"
        "test second ... ok\n"
        "\n"
        "test result: ok. 2 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out\n"
        "\n"
        "     Running tests/hooked.rs (target/debug/deps/hooked-4567)\n"
        "\n"
        "running 1 test\n"
        "test hooked ... \n"
        "note: skipping IR measurements JSON write\n"
        "ok\n"
        "\n"
        "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out\n"
    )


def test_library_test_allowlist(tt: ModuleType) -> None:
    with tempfile.TemporaryDirectory() as directory:
        root = copy_fixture(Path(directory))
        crates = tt.read_workspace(root)
        matrix = tt.derive_matrix(crates)
        entry = {
            "id": "hs_fixture::lib::manual_cuda_child",
            "class": "ignored-by-design",
            "reason": "A separately selected manual CUDA child.",
        }

        def failures(candidate: dict[str, str]) -> list[str]:
            return tt.check_coverage(
                crates, {"hs_fixture": frozenset()}, matrix, [candidate], HOST
            )[0]

        assert failures(entry) == []
        assert failures(dict(entry, id="hs_fixture::lib"))
        assert failures(dict(entry, id="absent::lib::manual_cuda_child"))
        manifest = root / "Cargo.toml"
        manifest.write_text(manifest.read_text() + "\n[lib]\ntest = false\n")
        assert failures(entry)


def test_library_allowlist_target_boundary(tt: ModuleType) -> None:
    with tempfile.TemporaryDirectory() as directory:
        root = copy_fixture(Path(directory))
        crates = tt.read_workspace(root)
        matrix = tt.derive_matrix(crates)
        entry = {
            "id": "hs_fixture::lib::manual_cuda_child",
            "class": "platform-excluded",
            "excluded_on": "unix",
            "reason": "A library test cannot exclude a platform target.",
        }
        assert tt.check_coverage(crates, {}, matrix, [entry], HOST)[0]
        entry["class"] = "ignored-by-design"
        manifest = root / "Cargo.toml"
        manifest.write_text(manifest.read_text() + '\n[lib]\npath = "absent.rs"\n')
        assert tt.check_coverage(crates, {}, matrix, [entry], HOST)[0]


def test_skip_contract(fc: ModuleType, tt: ModuleType) -> None:
    (crate,) = tt.read_workspace(FIXTURE_CRATE)
    result = fc.scan_output(feature_complete_output(), crate)
    assert result.markers == [
        ("hs_fixture::plain::runs", "SKIP"),
        ("hs_fixture::hooked::hooked", "skipping"),
    ], result.markers
    assert result.ignored == ["hs_fixture::plain::ignored_by_design"]
    assert result.ran_targets == [
        "hs_fixture::lib",
        "hs_fixture::plain",
        "hs_fixture::hooked",
    ]
    allowlist = [
        {
            "id": "hs_fixture::plain::ignored_by_design",
            "class": "ignored-by-design",
            "reason": "r",
        },
        {"id": "hs_fixture::plain::runs", "class": "benign-message", "reason": "r"},
        {"id": "hs_fixture::hooked::hooked", "class": "benign-message", "reason": "r"},
    ]
    assert fc.contract_failures([result], allowlist) == []
    # Each missing entry fails the gate.
    for dropped in range(3):
        partial = [entry for n, entry in enumerate(allowlist) if n != dropped]
        failures = fc.contract_failures([result], partial)
        assert len(failures) == 1, (dropped, failures)
    # A stale entry fails the gate.
    stale = allowlist + [
        {"id": "hs_fixture::plain::second", "class": "ignored-by-design", "reason": "r"}
    ]
    failures = fc.contract_failures([result], stale)
    assert len(failures) == 1 and "stale" in failures[0], failures
    # A target-level entry covers every test of that target, within its class.
    target_level = [
        {"id": "hs_fixture::plain", "class": "benign-message", "reason": "r"},
        {"id": "hs_fixture::plain", "class": "ignored-by-design", "reason": "r"},
        {"id": "hs_fixture::hooked::hooked", "class": "benign-message", "reason": "r"},
    ]
    assert fc.contract_failures([result], target_level) == []
    # An ignored test is only excused by ignored-by-design.
    wrong_class = [dict(allowlist[0], **{"class": "benign-message"})] + allowlist[1:]
    assert len(fc.contract_failures([result], wrong_class)) == 1
    # A skip marker is only excused by benign-message: an opt-in experiment is
    # excluded from the gate, so a marker from a test that ran is never its own.
    for other in ("ignored-by-design", "opt-in-experiment"):
        reclassed = (
            allowlist[:1] + [dict(allowlist[1], **{"class": other})] + allowlist[2:]
        )
        failures = fc.contract_failures([result], reclassed)
        assert len(failures) == 1 and "hs_fixture::plain::runs" in failures[0], (
            other,
            failures,
        )
    failures = fc.contract_failures(
        [result],
        allowlist[:1] + [dict(allowlist[1], **{"class": "opt-in-experiment", "exclude": True})] + allowlist[2:],
        listed={"hs_fixture::plain::runs"},
    )
    assert len(failures) == 1 and "hs_fixture::plain::runs" in failures[0], failures
    # A target-level opt-in entry excuses neither a marker nor an ignored test.
    opt_in_target = [
        {"id": "hs_fixture::plain", "class": "opt-in-experiment", "reason": "r"},
        {"id": "hs_fixture::hooked::hooked", "class": "benign-message", "reason": "r"},
    ]
    assert len(fc.contract_failures([result], opt_in_target)) == 2
    # An excluded test is used when it is listed, and stale when it is not.
    excluded = {
        "id": "hs_fixture::plain::gone_measurement",
        "class": "opt-in-experiment",
        "exclude": True,
        "reason": "r",
    }
    failures = fc.contract_failures([result], allowlist + [excluded])
    assert len(failures) == 1 and "stale" in failures[0], failures
    failures = fc.contract_failures(
        [result], allowlist + [excluded], listed={"hs_fixture::plain::gone_measurement"}
    )
    assert failures == [], failures
    # A failing test run is reported.
    failed = fc.scan_output(
        feature_complete_output().replace(
            "test second ... ok", "test second ... FAILED"
        ),
        crate,
    )
    assert any(
        "FAILED" in f or "failed" in f
        for f in fc.contract_failures([failed], allowlist)
    )


def test_skip_markers(fc: ModuleType, tt: ModuleType) -> None:
    """Every self-skip phrasing found in gate-run targets is detected: word
    boundary, case-insensitive `skip` forms and the `PENDING` markers."""

    (crate,) = tt.read_workspace(FIXTURE_CRATE)
    phrasings = [
        "SKIP candle_onnx_equivalence_measurement: set ORT_DYLIB_PATH + FATHOMDB_ONNX_MODEL_PATH",
        "SKIP cpu_legs_reproduce_0816_baseline: ONNX asset env unset — set ORT_DYLIB_PATH",
        "SKIP calibration_reports_p1_flips_and_p2_l2: ONNX asset env unset",
        "R-CAL-4 candle-CUDA leg gated-to-skip (effective=cpu) — recorded PENDING (run on MAIN)",
        "EU_DUMP not set; skipping candle dump diagnostic",
        "[skip] AGENT_LONG not set; PR-9 micro-benchmark is opt-in",
        "[SKIP] CE model unavailable — pool_n bound needs the cached reranker",
        "PENDING_EXTERNAL Slice 72 requires immutable FATHOMDB_SLICE72_ASSET_ROOT caches",
        "Skipped: nothing to measure",
    ]
    for phrase in phrasings:
        text = (
            "     Running tests/plain.rs (target/debug/deps/plain-0123)\n"
            f"test runs ... {phrase}\nok\n"
        )
        markers = fc.scan_output(text, crate).markers
        assert [owner for owner, _ in markers] == ["hs_fixture::plain::runs"], (
            phrase,
            markers,
        )
    for benign in (
        "test harness_skips_unavailable_backends_cleanly ... ok",
        "note: skipjack and pendingly are not markers",
        "pending writes flushed",
    ):
        text = (
            "     Running tests/plain.rs (target/debug/deps/plain-0123)\n"
            + benign
            + "\n"
        )
        assert fc.scan_output(text, crate).markers == [], benign


def test_onnx_provisioning(fc: ModuleType) -> None:
    import hashlib
    import zipfile

    with tempfile.TemporaryDirectory() as directory:
        base = Path(directory)
        wheel = base / "ort.whl"
        with zipfile.ZipFile(wheel, "w") as archive:
            archive.writestr("onnxruntime/capi/libonnxruntime.so.9", b"native")
        member = hashlib.sha256(b"native").hexdigest()
        spec = {
            "url": "u/ort.whl",
            "sha256": hashlib.sha256(wheel.read_bytes()).hexdigest(),
            "member": "onnxruntime/capi/libonnxruntime.so.9",
            "member_sha256": member,
        }

        def fetch(url: str, destination: Path) -> None:
            assert url == "u/ort.whl"
            destination.write_bytes(wheel.read_bytes())

        library = fc.provision_wheel_member(base / "cache", spec, fetch)
        assert (
            library.read_bytes() == b"native" and library.name == "libonnxruntime.so.9"
        )
        # Present and valid: no second fetch.
        assert (
            fc.provision_wheel_member(base / "cache", spec, lambda *_: 1 / 0) == library
        )
        bad = dict(spec, member_sha256="0" * 64)
        library.unlink()
        expect_error(
            fc.FeatureCompleteError,
            lambda: fc.provision_wheel_member(base / "cache", bad, fetch),
            "sha256",
        )
        # A wheel that is not the pinned wheel is rejected before extraction,
        # and neither the download nor a partial member is left behind.
        wrong_wheel = dict(spec, sha256="0" * 64)
        expect_error(
            fc.FeatureCompleteError,
            lambda: fc.provision_wheel_member(base / "cache", wrong_wheel, fetch),
            "wheel sha256",
        )
        assert sorted(p.name for p in (base / "cache").iterdir()) == []

        model = base / "onnx" / "model.onnx"
        exported: list[Path] = []

        def exporter(destination: Path) -> None:
            exported.append(destination)
            destination.write_bytes(b"graph")

        digest = hashlib.sha256(b"graph").hexdigest()
        assert fc.provision_generated(model, digest, exporter) is True
        assert fc.provision_generated(model, digest, exporter) is False
        assert len(exported) == 1
        model.unlink()
        expect_error(
            fc.FeatureCompleteError,
            lambda: fc.provision_generated(model, "0" * 64, exporter),
            "sha256",
        )
        assert not model.exists()
        assert sorted(p.name for p in model.parent.iterdir()) == []

        def failing(destination: Path) -> None:
            destination.write_bytes(b"half")
            raise RuntimeError("export died")

        try:
            fc.provision_generated(model, digest, failing)
        except RuntimeError:
            pass
        else:
            raise AssertionError("a failing generator must propagate")
        assert sorted(p.name for p in model.parent.iterdir()) == []

        # The export venv installs only the hash-pinned lock, and the
        # exporter's own `.onnx` output never outlives the generator.
        commands: list[list[str]] = []
        fail_export = [False]

        def run(command: list[str], **_: object) -> None:
            commands.append([str(part) for part in command])
            if "--out" in command:
                out = Path(command[command.index("--out") + 1])
                out.write_bytes(b"graph")
                if fail_export[0]:
                    raise fc.subprocess.CalledProcessError(1, command)

        venv = base / "venv"
        (venv / "bin").mkdir(parents=True)
        (venv / "bin" / "python").write_text("")
        destination = base / "gen" / "model.onnx.partial"
        destination.parent.mkdir()
        fc._export_onnx_model(venv, run)(destination)
        assert destination.read_bytes() == b"graph"
        assert sorted(p.name for p in destination.parent.iterdir()) == [
            destination.name
        ]
        (install,) = [c for c in commands if "install" in c]
        assert "--require-hashes" in install and "--no-deps" in install, install
        assert install[install.index("-r") + 1] == str(fc.ONNX_EXPORT_LOCK)
        destination.unlink()
        fail_export[0] = True
        try:
            fc._export_onnx_model(venv, run)(destination)
        except fc.subprocess.CalledProcessError:
            pass
        else:
            raise AssertionError("a failing export must propagate")
        assert sorted(p.name for p in destination.parent.iterdir()) == []

        env = fc.onnx_environment({"A": "1"}, library, model, base / "tok.json")
        assert env["ORT_DYLIB_PATH"] == str(library)
        assert env["FATHOMDB_ONNX_MODEL_PATH"] == str(model)
        assert env["FATHOMDB_ONNX_TOKENIZER_PATH"] == str(base / "tok.json")
    assert fc.ONNXRUNTIME_WHEEL["sha256"] and fc.ONNX_MODEL_SHA256

    # Every export requirement is an exact, hash-pinned version.
    import re

    lock = fc.ONNX_EXPORT_LOCK.read_text().splitlines()
    pins = [line for line in lock if line and not line.startswith(("#", "--"))]
    assert pins, lock
    for line in pins:
        assert re.fullmatch(
            r"[A-Za-z0-9_.-]+==[A-Za-z0-9_.+-]+ --hash=sha256:[0-9a-f]{64}", line
        ), line
    names = {line.split("==")[0].lower() for line in pins}
    assert {"torch", "transformers", "numpy", "onnx"} <= names, names


def test_canonical_properties(tt: ModuleType) -> None:
    """canonical_cfg is equivalent, idempotent, and the minimal sum of products
    (fewest terms, then literals, then lexicographic) over all implicants."""

    from itertools import combinations, product

    from hypothesis import given, settings, strategies as st

    names = ["a", "b", "c"]
    leaves = st.sampled_from(names)
    exprs = st.recursive(
        leaves,
        lambda inner: st.one_of(
            inner.map(lambda e: f"not({e})"),
            st.lists(inner, min_size=1, max_size=3).map(
                lambda xs: f"any({', '.join(xs)})"
            ),
            st.lists(inner, min_size=1, max_size=3).map(
                lambda xs: f"all({', '.join(xs)})"
            ),
        ),
        max_leaves=6,
    )

    def table(text: str) -> tuple[bool, ...]:
        node = tt.parse_cfg(text)
        return tuple(
            tt.evaluate(node, lambda atom, row=row: row[names.index(atom[1])])
            for row in product([False, True], repeat=3)
        )

    terms = [
        term
        for term in product([None, True, False], repeat=3)
        if any(value is not None for value in term)
    ]

    def render(term: tuple) -> str:
        parts = sorted(
            names[i] if value else f"not({names[i]})"
            for i, value in enumerate(term)
            if value is not None
        )
        return parts[0] if len(parts) == 1 else f"all({', '.join(parts)})"

    def brute_force(truth: tuple[bool, ...]) -> str:
        rows = list(product([False, True], repeat=3))
        want = {row for row, value in zip(rows, truth) if value}
        for size in range(1, 5):
            best = None
            for chosen in combinations(terms, size):
                covered = {
                    row
                    for row in rows
                    for term in chosen
                    if all(v is None or row[i] == v for i, v in enumerate(term))
                }
                if covered == want:
                    rendered = sorted(render(term) for term in chosen)
                    text = rendered[0] if size == 1 else f"any({', '.join(rendered)})"
                    literals = sum(sum(v is not None for v in term) for term in chosen)
                    key = (literals, text)
                    best = key if best is None or key < best else best
            if best is not None:
                return best[1]
        raise AssertionError("no cover of four terms")

    @settings(max_examples=150, deadline=None, derandomize=True)
    @given(exprs)
    def check(expr: str) -> None:
        canonical = tt.canonical_cfg_text(expr)
        truth = table(expr)
        if canonical is None:
            assert all(truth)
            return
        if canonical == "any()":
            assert not any(truth)
            return
        assert table(canonical) == truth, (expr, canonical)
        assert tt.canonical_cfg_text(canonical) == canonical
        if sum(truth) <= 6:
            assert canonical == brute_force(truth), (expr, canonical)

    check()
    # Ties between equally small covers resolve to the lexicographically
    # smallest rendering. The cyclic function ¬a¬b + b¬c + ac has two minimal
    # forms of three terms and six literals; the other is ab + ¬bc + ¬a¬c.
    assert (
        tt.canonical_cfg_text("any(all(not(a), not(b)), all(b, not(c)), all(a, c))")
        == "any(all(a, b), all(c, not(b)), all(not(a), not(c)))"
    )
    too_many = "any(" + ", ".join(f"x{n:02}" for n in range(13)) + ")"
    expect_error(tt.TestTargetsError, lambda: tt.canonical_cfg_text(too_many), "12")


def test_cuda_preflight(fc: ModuleType) -> None:
    good = (
        "0, 00000000:41:00.0, NVIDIA GeForce RTX 3090\n"
        "1, 00000000:42:00.0, NVIDIA GeForce RTX 3090\n"
        "2, 00000000:61:00.0, Quadro K620\n"
    )

    def runner(output: str) -> Callable[[list[str], dict[str, str]], str]:
        def run(command: list[str], env: dict[str, str]) -> str:
            assert env["CUDA_DEVICE_ORDER"] == "PCI_BUS_ID"
            return output

        return run

    with tempfile.TemporaryDirectory() as directory:
        cuda = Path(directory) / "cuda"
        (cuda / "bin").mkdir(parents=True)
        (cuda / "lib64").mkdir()
        nvcc = cuda / "bin" / "nvcc"
        nvcc.write_text("#!/bin/sh\n")
        nvcc.chmod(0o755)
        env = fc.cuda_environment({"PATH": "/usr/bin"}, cuda, runner(good))
        assert env["CUDA_VISIBLE_DEVICES"] == "0,1"
        assert env["CUDA_DEVICE_ORDER"] == "PCI_BUS_ID"
        assert env["CUDA_ROOT"] == env["CUDA_PATH"] == str(cuda)
        assert env["PATH"].split(":")[0] == str(cuda / "bin")
        assert str(cuda / "lib64") in env["LIBRARY_PATH"]
        swapped = good.replace(
            "1, 00000000:42:00.0, NVIDIA GeForce RTX 3090",
            "1, 00000000:61:00.0, Quadro K620",
        )
        expect_error(
            fc.FeatureCompleteError,
            lambda: fc.cuda_environment({}, cuda, runner(swapped)),
            "3090",
        )
        nvcc.unlink()
        expect_error(
            fc.FeatureCompleteError,
            lambda: fc.cuda_environment({}, cuda, runner(good)),
            "nvcc",
        )


def test_runner_environment(fc: ModuleType) -> None:
    env = fc.runner_environment(
        {"FATHOMDB_SKIP_NETWORK_TESTS": "1", "HOME": "/h"}, Path("/scratch")
    )
    assert "FATHOMDB_SKIP_NETWORK_TESTS" not in env
    assert env["FATHOMDB_SLICE72_RUNNER"] == "approved-nvidia"
    assert env["FATHOMDB_SLICE72_RECEIPT_DIR"].startswith("/scratch/")
    # Tests whose live prerequisites the gate provisions fail instead of
    # skipping when one is missing.
    assert env["FATHOMDB_REQUIRE_LIVE"] == "1"
    command = fc.test_command(
        "fathomdb-engine", ("a", "b"), ["--test", "t1", "--lib"], ["x::one", "two"]
    )
    assert command == [
        "cargo",
        "test",
        "--locked",
        "-p",
        "fathomdb-engine",
        "--no-default-features",
        "--features",
        "a,b",
        "--test",
        "t1",
        "--lib",
        "--no-fail-fast",
        "--",
        "--exact",
        "x::one",
        "two",
        "--nocapture",
        "--test-threads=1",
    ]


def test_slice72_assets(fc: ModuleType) -> None:
    """Slice 72's CUDA target needs exactly one visible device and an immutable
    asset root staged from the warmed caches it names by identity."""

    import hashlib

    with tempfile.TemporaryDirectory() as directory:
        base = Path(directory)
        support = base / "slice72_gpu_telemetry.rs"
        support.write_text(
            'cache_prefix("BAAI/bge-small-en-v1.5@abc")\n'
            'cache_prefix(\n    "cross-encoder/ms-marco-TinyBERT-L2-v2@def",\n)\n'
        )

        def prefix(identity: str) -> str:
            return hashlib.sha256(identity.encode()).hexdigest()[:12]

        cache = base / "cache"
        for kind, identity in (
            ("embedders", "BAAI/bge-small-en-v1.5@abc"),
            ("reranker", "cross-encoder/ms-marco-TinyBERT-L2-v2@def"),
        ):
            model = cache / "fathomdb" / kind / prefix(identity)
            model.mkdir(parents=True)
            for name in ("config.json", "tokenizer.json", "model.safetensors"):
                (model / name).write_text(f"{kind}:{name}")
        root = fc.stage_slice72_assets(support, cache, base / "assets")
        assert (
            root / "bge" / "model.safetensors"
        ).read_text() == "embedders:model.safetensors"
        assert (root / "reranker" / "config.json").read_text() == "reranker:config.json"
        env = fc.entry_environment(
            {"CUDA_VISIBLE_DEVICES": "0,1"}, ["slice72_concurrent_gpu"], root
        )
        assert env["CUDA_VISIBLE_DEVICES"] == "0"
        assert env["FATHOMDB_SLICE72_ASSET_ROOT"] == str(root)
        other = fc.entry_environment({"CUDA_VISIBLE_DEVICES": "0,1"}, ["loader"], root)
        assert other == {"CUDA_VISIBLE_DEVICES": "0,1"}
        (cache / "fathomdb" / "reranker").rename(base / "moved")
        expect_error(
            fc.FeatureCompleteError,
            lambda: fc.stage_slice72_assets(support, cache, base / "assets2"),
            "reranker",
        )


def test_weight_provisioning(fc: ModuleType) -> None:
    """Pinned weights are fetched once, verified before they are visible, and
    a digest mismatch leaves nothing behind."""

    import hashlib

    def blob_sha1(data: bytes) -> str:
        return hashlib.sha1(b"blob %d\0" % len(data) + data).hexdigest()

    contents = {"tokenizer.json": b'{"t": 1}', "model.safetensors": b"weights"}
    files = {
        "tokenizer.json": (
            "git-blob-sha1",
            blob_sha1(contents["tokenizer.json"]),
            "u/tok",
        ),
        "model.safetensors": (
            "sha256",
            hashlib.sha256(contents["model.safetensors"]).hexdigest(),
            "u/model",
        ),
    }
    fetched: list[str] = []

    def fetch(url: str, destination: Path) -> None:
        fetched.append(url)
        name = "tokenizer.json" if url == "u/tok" else "model.safetensors"
        destination.write_bytes(contents[name])

    with tempfile.TemporaryDirectory() as directory:
        target = Path(directory) / "fathomdb" / "embedders" / "nomic-v1.5"
        assert fc.provision_weights(target, files, fetch) == [
            "model.safetensors",
            "tokenizer.json",
        ]
        assert (target / "model.safetensors").read_bytes() == b"weights"
        assert sorted(fetched) == ["u/model", "u/tok"]
        # Present and valid: nothing is fetched again.
        fetched.clear()
        assert fc.provision_weights(target, files, fetch) == []
        assert fetched == []
        # A mismatch fails and leaves no partial or final file.
        bad = dict(files, **{"model.safetensors": ("sha256", "0" * 64, "u/model")})
        (target / "model.safetensors").unlink()
        expect_error(
            fc.FeatureCompleteError,
            lambda: fc.provision_weights(target, bad, fetch),
            "sha256",
        )
        assert sorted(p.name for p in target.iterdir()) == ["tokenizer.json"]
    assert fc.NOMIC_FILES["model.safetensors"][0] == "sha256"
    assert fc.NOMIC_REVISION in fc.NOMIC_FILES["model.safetensors"][2]


def test_extra_sets(tt: ModuleType) -> None:
    """Extra sets (gate-derived, for tests behind item-level feature cfgs that
    no target requires) round-trip through the matrix, are preserved by
    `--write-matrix`, and are checked statically for staleness."""

    entries = [("a", ()), ("b", ("x",))]
    extras = [("b", ("lonely",)), ("a", ("gpu",))]
    text = tt.render_matrix(entries, extras)
    assert "[[extra]]" in text
    with tempfile.TemporaryDirectory() as directory:
        path = Path(directory) / "matrix.toml"
        path.write_text(text)
        assert tt.load_matrix(path) == sorted(entries)
        assert tt.load_extra_sets(path) == sorted(extras)
        path.write_text(tt.render_matrix(entries))
        assert tt.load_extra_sets(path) == []

    # Host-buildable features: everything but features whose closure, across
    # workspace crates, reaches a dependency feature whose platform cfg is
    # false on the host. `default` is never a candidate.
    with tempfile.TemporaryDirectory() as directory:
        root = Path(directory)
        (root / "Cargo.toml").write_text('[workspace]\nmembers = ["a", "b"]\n')
        (root / "a").mkdir()
        (root / "a" / "Cargo.toml").write_text(
            '[package]\nname = "a"\nversion = "0.1.0"\n\n[features]\n'
            'default = []\nhooks = []\nextra = ["hooks"]\nlonely = []\n'
            'gpu = ["b/shiny"]\n'
        )
        (root / "b").mkdir()
        (root / "b" / "Cargo.toml").write_text(
            '[package]\nname = "b"\nversion = "0.1.0"\n\n[features]\n'
            'shiny = ["somedep/metal"]\nplain = []\n'
        )
        crates = tt.read_workspace(root)
        table = {"somedep/metal": 'target_os = "macos"'}
        assert tt.host_buildable_features(crates, "a", HOST, table) == (
            "extra",
            "hooks",
            "lonely",
        )
        assert tt.host_buildable_features(
            crates, "a", "aarch64-apple-darwin", table
        ) == ("extra", "gpu", "hooks", "lonely")
        assert tt.host_buildable_features(crates, "b", HOST, table) == ("plain",)
    assert tt.PLATFORM_DEPENDENCY_FEATURES["candle-core/metal"]

    crates = tt.read_workspace(FIXTURE_CRATE)
    complete = tt.derive_matrix(crates)
    workspace = {"hs_fixture": frozenset()}
    # Declared features that are not a target-derived set: valid.
    failures, _ = tt.check_coverage(
        crates,
        workspace,
        complete,
        [],
        HOST,
        extras=[("hs_fixture", ("extra", "hooks"))],
    )
    assert failures == [], failures
    # A duplicate of a target-derived set, an undeclared feature, and an
    # unknown crate are each stale.
    for bad in (
        [("hs_fixture", ("hooks",))],
        [("hs_fixture", ("nope",))],
        [("gone", ("extra",))],
    ):
        failures, _ = tt.check_coverage(
            crates, workspace, complete, [], HOST, extras=bad
        )
        assert len(failures) == 1 and "extra set" in failures[0], (bad, failures)


def test_derive_extra_sets(fc: ModuleType, tt: ModuleType) -> None:
    """A test present under the union of host-buildable features but under
    neither the workspace features nor any target-derived set (an item-level
    `#[cfg(feature = "lonely")]` test in a crate where no target requires
    `lonely`) is assigned the smallest single feature that lists it, else the
    union; the derived sets are compared with the committed ones."""

    (crate,) = tt.read_workspace(FIXTURE_CRATE)
    assert fc.extra_candidates(crate, ("extra", "hooks")) == [("hooks",), ("extra",)]

    workspace = {"lib": {"a"}, "plain": {"runs"}}
    static = {("hooks",): {"lib": {"a", "h"}, "plain": {"runs", "second"}}}
    union_features = ("extra", "gpu", "hooks", "lonely")
    union = {
        "lib": {"a", "h", "lonely_test", "both_test"},
        "plain": {"runs", "second", "gpu_only"},
    }
    singles = {
        ("extra",): {"lib": {"a", "h"}},
        ("lonely",): {"lib": {"a", "lonely_test"}},
        ("gpu",): {"plain": {"runs", "gpu_only"}},
        ("zzz",): {"lib": {"a"}},
    }
    listed: list[tuple[str, ...]] = []

    def lister(features: tuple[str, ...]) -> dict[str, set[str]]:
        listed.append(features)
        return singles[features]

    candidates = [("extra",), ("hooks",), ("lonely",), ("gpu",), ("zzz",)]
    derived, listings = fc.derive_extra_sets(
        workspace, static, union, union_features, candidates, lister
    )
    assert derived == [("lonely",), ("gpu",), union_features], derived
    # A target-derived set is never re-listed.
    assert ("hooks",) not in listed
    pairs = fc.run_pairs(workspace, {**static, **listings})
    assert pairs == [
        (("gpu",), {"plain": ["gpu_only"]}),
        (("hooks",), {"lib": ["h"], "plain": ["second"]}),
        (("lonely",), {"lib": ["lonely_test"]}),
        (union_features, {"lib": ["both_test"]}),
    ], pairs

    # Nothing uncovered: nothing derived and nothing listed.
    listed.clear()
    covered = {"lib": {"a", "h"}, "plain": {"runs", "second"}}
    assert fc.derive_extra_sets(
        workspace, static, covered, union_features, candidates, lister
    ) == ([], {})
    assert listed == []

    assert fc.extra_set_drift("c", [("lonely",)], [("lonely",)]) == []
    drift = fc.extra_set_drift("c", [("lonely",)], [("lonely",), ("old",)])
    assert len(drift) == 1 and "old" in drift[0] and "--write-matrix" in drift[0]
    drift = fc.extra_set_drift("c", [("lonely",), ("new",)], [("lonely",)])
    assert len(drift) == 1 and "new" in drift[0], drift


def test_listing_preserves_both_captured_streams(fc: ModuleType) -> None:
    import os
    import sys

    with tempfile.TemporaryDirectory() as directory:
        base = Path(directory)
        real_run = fc.subprocess.run
        captures: list[tuple[Path, str, str]] = []
        for succeeds in (True, False):
            executable = base / "listed-test"
            executable.write_text(
                f"#!{sys.executable}\n"
                "import sys\n"
                "assert sys.argv[1:] == ['--list', '--format', 'terse']\n"
                "print('tests::works: test')\n"
            )
            executable.chmod(0o755)
            target = {"name": "fixture", "kind": ["test"]}
            record = (
                {"reason": "compiler-artifact", "target": target,
                 "profile": {"test": True}, "executable": str(executable)}
                if succeeds else
                {"reason": "compiler-message", "target": target,
                 "message": {"level": "error", "rendered":
                             "error[E0609]: no field dense_disabled on OpenReport\n"}}
            )
            stdout = json.dumps(record) + "\n"
            stderr = "cargo stderr marker: " + ("finished\n" if succeeds else "failed\n")
            code = 0 if succeeds else 101

            def run(command: list[str], **kwargs: Any) -> Any:
                if command[0] != "cargo":
                    return real_run(command, **kwargs)
                assert command == [
                    "cargo", "build", "--locked", "-p", "fixture",
                    "--no-default-features", "--features", "hooks", "--tests",
                    "--keep-going", "--message-format", "json",
                ], command
                return real_run(
                    [sys.executable, "-c",
                     "import sys;sys.stdout.write(sys.argv[1]);"
                     "sys.stderr.write(sys.argv[2]);sys.exit(int(sys.argv[3]))",
                     stdout, stderr, str(code)],
                    **kwargs,
                )

            fc.subprocess.run = run
            log = base / ("success.log" if succeeds else "failure.log")
            try:
                listing, failed = fc._list_tests(
                    "fixture", ["hooks"], dict(os.environ), log
                )
            finally:
                fc.subprocess.run = real_run
            assert listing == ({"fixture": {"tests::works"}} if succeeds else {})
            assert failed == ([] if succeeds else ["fixture"])
            if succeeds:
                assert not executable.exists(), "listed executables must still be cleaned up"
            captures.append((log, stdout, stderr))
        for log, stdout, stderr in reversed(captures):
            contents = log.read_text()
            assert stdout in contents, (log.name, contents)
            assert stderr in contents, (log.name, contents)
            assert "=== stdout ===\n" in contents, contents
            assert "=== stderr ===\n" in contents, contents


def test_plan_runs(fc: ModuleType, tt: ModuleType) -> None:
    """plan_runs over the fixture crate with fake listings: a test behind an
    item-level cfg on a feature no target requires is planned under its derived
    extra set, a derived set that differs from the committed ones fails, and
    the union is listed only when the workspace features do not already
    cover every host-buildable feature."""

    crates = tt.read_workspace(FIXTURE_CRATE)
    matrix = tt.derive_matrix(crates)
    # Every single host-buildable feature is a target-derived set here, so a
    # test listed only under the union gets the union as its extra set.
    base = {"lib": {"tests::unit_in_lib"}, "plain": {"runs"}}
    hooks = {**base, "hooked": {"hooked"}, "required": {"required"}}
    extra = {**hooks, "extra": {"extra"}}
    union = {**extra, "plain": {"runs", "only_with_both"}}
    listings = {(): base, ("hooks",): hooks, ("extra",): extra, ("extra", "hooks"): union}

    def plan(
        workspace: frozenset[str], extras: list[tuple[str, tuple[str, ...]]]
    ) -> tuple[object, ...]:
        calls: list[tuple[tuple[str, ...], str]] = []

        def list_tests(
            crate: str, features: Any, env: dict[str, str], log: Path
        ) -> tuple[dict[str, set[str]], list[str]]:
            assert crate == "hs_fixture"
            calls.append((tuple(features), log.name))
            return {k: set(v) for k, v in listings[tuple(features)].items()}, []

        with tempfile.TemporaryDirectory() as directory:
            result = fc.plan_runs(
                crates,
                {"hs_fixture": workspace},
                matrix,
                extras,
                set(),
                HOST,
                {},
                Path(directory),
                list_tests=list_tests,
            )
        return (*result, calls)

    committed = [("hs_fixture", ("extra", "hooks"))]
    runs, _, derived, failures, calls = plan(frozenset(), committed)
    assert failures == [], failures
    assert derived == committed, derived
    assert (("extra", "hooks"), {"plain": ["only_with_both"]}) in [
        (features, chosen) for _, features, chosen in runs
    ], runs
    assert (("extra", "hooks"), "list-hs_fixture--extra+hooks.log") in calls, calls
    # Drift between the derived and the committed extra sets fails.
    _, _, _, failures, _ = plan(frozenset(), [])
    assert len(failures) == 1 and "extra-set drift" in failures[0], failures
    # Workspace features that cover every host-buildable feature need no union
    # listing and derive no extra set.
    _, _, derived, failures, calls = plan(frozenset({"extra", "hooks"}), [])
    assert derived == [] and failures == [], (derived, failures)
    assert not any(log.startswith("list-hs_fixture--extra+hooks") for _, log in calls), (
        calls
    )


def test_write_matrix_preserves_extras(tt: ModuleType) -> None:
    """`test_targets.py --write-matrix` rewrites the derived `[[entry]]` sets
    and keeps the committed `[[extra]]` sets, which only listings derive."""

    with tempfile.TemporaryDirectory() as directory:
        root = copy_fixture(Path(directory))
        matrix = root / "scripts" / "test-feature-matrix.toml"
        matrix.parent.mkdir()
        extras = [("hs_fixture", ("extra",))]
        matrix.write_text(tt.render_matrix([("hs_fixture", ("bogus",))], extras))
        assert tt.main(["--root", str(root), "--write-matrix"]) == 0
        assert tt.load_extra_sets(matrix) == extras
        assert tt.load_matrix(matrix) == tt.derive_matrix(tt.read_workspace(root))


def child_process_output() -> str:
    """A parent test that re-executes its own binary for a worker test prints
    the child's libtest lines inside its own run; the worker is also planned
    and runs once on its own."""

    return (
        "     Running tests/plain.rs (target/debug/deps/plain-0123)\n"
        "\n"
        "running 5 tests\n"
        "test worker ... ok\n"
        "test runs ... \n"
        "running 1 test\n"
        "test worker ... ok\n"
        "\n"
        "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 3 filtered out\n"
        "ok\n"
        "test second ... \n"
        "running 1 test\n"
        "test worker ... ok\n"
        "\n"
        "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 3 filtered out\n"
        "FAILED\n"
        "test ignored_by_design ... ignored\n"
        "\n"
        "test result: FAILED. 1 passed; 1 failed; 1 ignored; 0 measured; 0 filtered out\n"
    )


def test_parent_counts(fc: ModuleType, tt: ModuleType) -> None:
    """Counts are per planned (parent) test from the gate's own bookkeeping:
    a child worker's `test result` lines are not counted, and a parent's bare
    status line is attributed to the parent even after child output."""

    (crate,) = tt.read_workspace(FIXTURE_CRATE)
    planned = {
        "hs_fixture::plain::worker",
        "hs_fixture::plain::runs",
        "hs_fixture::plain::second",
        "hs_fixture::plain::ignored_by_design",
        "hs_fixture::plain::never",
    }
    result = fc.scan_output(child_process_output(), crate, planned)
    assert "hs_fixture::plain::second" in result.failed, result.failed
    assert "hs_fixture::plain::worker" not in result.failed, result.failed
    assert fc.parent_counts(planned, result) == {
        "planned": 5,
        "passed": 2,
        "failed": 2,
        "ignored": 1,
    }
    ok = fc.scan_output(
        child_process_output().replace("FAILED\n", "ok\n", 1), crate, planned
    )
    assert fc.parent_counts(planned - {"hs_fixture::plain::never"}, ok) == {
        "planned": 4,
        "passed": 3,
        "failed": 0,
        "ignored": 1,
    }


def worker_first_output(child: str, worker: str, summary: str) -> str:
    """The real libtest order when a planned test re-executes its binary for a
    planned worker that sorts after it: the child's lines for the worker come
    before the worker's own top-level line."""

    return (
        "     Running tests/plain.rs (target/debug/deps/plain-0123)\n"
        "\n"
        "running 2 tests\n"
        "test runs ... \n"
        "\n"
        "running 1 test\n"
        f"test worker ... {child}\n"
        "note: child skipping nothing\n"
        "\n"
        f"test result: {child}. 1 passed; 0 failed; 0 ignored; 0 measured; 3 filtered out\n"
        "\n"
        "ok\n"
        f"test worker ... {worker}\n"
        "\n"
        f"test result: {summary}. 1 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out\n"
    )


def test_child_scopes(fc: ModuleType, tt: ModuleType) -> None:
    """Lines between a `running N test(s)` line printed while a planned test is
    pending and the matching `test result:` line belong to a child process of
    that test: they record no status, failure, or sighting of their own, and
    their markers are the pending test's."""

    (crate,) = tt.read_workspace(FIXTURE_CRATE)
    planned = {"hs_fixture::plain::runs", "hs_fixture::plain::worker"}
    # A worker that fails on its own run fails, even though its child run
    # passed first.
    result = fc.scan_output(worker_first_output("ok", "FAILED", "FAILED"), crate, planned)
    assert result.status == {
        "hs_fixture::plain::runs": "ok",
        "hs_fixture::plain::worker": "FAILED",
    }, result.status
    assert "hs_fixture::plain::worker" in result.failed, result.failed
    assert fc.parent_counts(planned, result) == {
        "planned": 2,
        "passed": 1,
        "failed": 1,
        "ignored": 0,
    }
    assert result.markers == [("hs_fixture::plain::runs", "skipping")], result.markers
    # A child failure the parent tolerates fails nothing.
    result = fc.scan_output(worker_first_output("FAILED", "ok", "ok"), crate, planned)
    assert result.status == {
        "hs_fixture::plain::runs": "ok",
        "hs_fixture::plain::worker": "ok",
    }, result.status
    assert result.failed == [], result.failed
    assert fc.parent_counts(planned, result)["passed"] == 2
    assert fc.run_failures("s", planned, result, 0, Path("/l")) == []
    # A planned worker seen only inside a child did not run.
    only_child = worker_first_output("ok", "ok", "ok").replace(
        "test worker ... ok\n\ntest result: ok. 1 passed; 1 failed",
        "\ntest result: ok. 1 passed; 1 failed",
    )
    result = fc.scan_output(only_child, crate, planned)
    assert "hs_fixture::plain::worker" not in result.seen, result.seen
    assert fc.run_failures("s", planned, result, 0, Path("/l")) == [
        "hs_fixture::plain::worker: did not run"
    ]
    # A pending test whose status never arrives (its child was cut off) fails.
    cut = (
        "     Running tests/plain.rs (target/debug/deps/plain-0123)\n"
        "running 1 test\n"
        "test runs ... \n"
        "running 1 test\n"
        "test worker ... ok\n"
    )
    result = fc.scan_output(cut, crate, {"hs_fixture::plain::runs"})
    assert fc.run_failures("s", {"hs_fixture::plain::runs"}, result, 0, Path("/l")) == [
        "hs_fixture::plain::runs: no result"
    ]
    # A child that crashes without a result line leaves its scope open; the
    # next binary's `Running` line closes it, so that binary's tests count.
    crash = cut + (
        "     Running tests/extra.rs (target/debug/deps/extra-0123)\n"
        "\n"
        "running 1 test\n"
        "test extra ... ok\n"
        "\n"
        "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out\n"
    )
    both = {"hs_fixture::plain::runs", "hs_fixture::extra::extra"}
    result = fc.scan_output(crash, crate, both)
    assert result.status == {"hs_fixture::extra::extra": "ok"}, result.status
    assert fc.run_failures("s", both, result, 0, Path("/l")) == [
        "hs_fixture::plain::runs: no result"
    ]
    # A child that itself re-executes nests a second scope; only the outer
    # child's `test result:` line returns to the parent, whose own FAILED
    # follows it.
    nested = (
        "     Running tests/plain.rs (target/debug/deps/plain-0123)\n"
        "\n"
        "running 2 tests\n"
        "test runs ... \n"
        "running 1 test\n"
        "test runs ... \n"
        "running 1 test\n"
        "test worker ... ok\n"
        "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 3 filtered out\n"
        "ok\n"
        "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 3 filtered out\n"
        "FAILED\n"
        "test worker ... ok\n"
        "\n"
        "test result: FAILED. 1 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out\n"
    )
    result = fc.scan_output(nested, crate, planned)
    assert result.status == {
        "hs_fixture::plain::runs": "FAILED",
        "hs_fixture::plain::worker": "ok",
    }, result.status
    assert "hs_fixture::plain::runs" in result.failed, result.failed
    # A child that prints no `running` line opens no scope: its line for the
    # worker is read as the worker's (a fail-closed misattribution), and the
    # worker's own later `ok` line is its final status.
    scopeless = (
        "     Running tests/plain.rs (target/debug/deps/plain-0123)\n"
        "\n"
        "running 2 tests\n"
        "test runs ... \n"
        "test worker ... FAILED\n"
        "ok\n"
        "test worker ... ok\n"
        "\n"
        "test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out\n"
    )
    result = fc.scan_output(scopeless, crate, planned)
    assert result.status == {
        "hs_fixture::plain::runs": "ok",
        "hs_fixture::plain::worker": "ok",
    }, result.status
    assert "hs_fixture::plain::worker" in result.failed, result.failed
    # Only an exact `running N test(s)` line opens a child scope; a test's own
    # output that merely starts with those words does not.
    prose = (
        "     Running tests/plain.rs (target/debug/deps/plain-0123)\n"
        "running 1 test\n"
        "test runs ... \n"
        "running 1 test against the fixture\n"
        "ok\n"
        "\n"
        "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out\n"
    )
    result = fc.scan_output(prose, crate, {"hs_fixture::plain::runs"})
    assert result.status == {"hs_fixture::plain::runs": "ok"}, result.status
    assert fc.run_failures("s", {"hs_fixture::plain::runs"}, result, 0, Path("/l")) == []
    # Inside a child scope only a test line's status text is scanned for
    # markers, so a child test whose name contains a marker word adds none.
    named = (
        "     Running tests/plain.rs (target/debug/deps/plain-0123)\n"
        "running 1 test\n"
        "test runs ... \n"
        "running 1 test\n"
        "test mod::skip ... ok\n"
        "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out\n"
        "ok\n"
        "\n"
        "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out\n"
    )
    result = fc.scan_output(named, crate, {"hs_fixture::plain::runs"})
    assert result.status == {"hs_fixture::plain::runs": "ok"}, result.status
    assert result.markers == [], result.markers


def test_status_rules(fc: ModuleType, tt: ModuleType) -> None:
    """A non-ok `test result:` fails its binary even with no failed test line;
    only a planned test becomes the owner of a bare status; a bare status with
    no pending test does not rewrite an earlier one; a planned test's own
    bare status overrides an unscoped line for the same test; and lines after
    a binary's summary belong to the binary, not its last test."""

    (crate,) = tt.read_workspace(FIXTURE_CRATE)
    runs = {"hs_fixture::plain::runs"}
    head = "     Running tests/plain.rs (target/debug/deps/plain-0123)\nrunning 1 test\n"
    summary = "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out\n"
    # A FAILED summary with every test line `ok` still fails the binary.
    result = fc.scan_output(
        head
        + "test runs ... ok\n"
        + "test result: FAILED. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out\n",
        crate,
        runs,
    )
    assert result.status == {"hs_fixture::plain::runs": "ok"}, result.status
    assert result.failed == ["hs_fixture::plain: test result FAILED"], result.failed
    # An unplanned test line does not take the pending test's bare status.
    result = fc.scan_output(
        head + "test runs ... \ntest other ... \nok\n" + summary, crate, runs
    )
    assert result.status == {"hs_fixture::plain::runs": "ok"}, result.status
    assert fc.run_failures("s", runs, result, 0, Path("/l")) == []
    # The first bare status settles the pending test; a second one has no
    # pending owner, so it fails the last test seen without rewriting its status.
    result = fc.scan_output(head + "test runs ... \nok\nFAILED\n" + summary, crate, runs)
    assert result.status == {"hs_fixture::plain::runs": "ok"}, result.status
    assert result.failed == ["hs_fixture::plain::runs"], result.failed
    # A pending test's own bare status is final even after an unscoped line
    # for the same test already recorded one.
    result = fc.scan_output(
        head + "test runs ... \ntest runs ... ok\nFAILED\n" + summary, crate, runs
    )
    assert result.status == {"hs_fixture::plain::runs": "FAILED"}, result.status
    assert fc.parent_counts(runs, result)["passed"] == 0
    # After a binary's `test result:` line no test owns its lines: a marker
    # belongs to the binary and a bare FAILED fails no test, planned or not.
    trailing = (
        head
        + "test runs ... ok\n"
        + summary
        + "note: skipping cleanup\n"
        + "FAILED\n"
        + "     Running tests/extra.rs (target/debug/deps/extra-0123)\n"
    )
    for plan in (runs, None):
        result = fc.scan_output(trailing, crate, plan)
        assert result.status == {"hs_fixture::plain::runs": "ok"}, result.status
        assert result.failed == [], result.failed
        assert result.markers == [("hs_fixture::plain", "skipping")], result.markers


def test_run_failures(fc: ModuleType, tt: ModuleType) -> None:
    """A planned test missing from the output, a non-zero cargo exit, and a
    binary that does not build each fail the gate."""

    (crate,) = tt.read_workspace(FIXTURE_CRATE)
    planned = {"hs_fixture::plain::runs", "hs_fixture::plain::never"}
    result = fc.scan_output(child_process_output(), crate, planned)
    failures = fc.run_failures("hs_fixture[hooks]", planned, result, 101, Path("/l"))
    assert failures == [
        "hs_fixture[hooks]: cargo test exited 101 (see /l)",
        "hs_fixture::plain::never: did not run",
    ], failures
    assert (
        fc.run_failures(
            "hs_fixture[hooks]", {"hs_fixture::plain::runs"}, result, 0, Path("/l")
        )
        == []
    )
    assert fc.listing_failures("c", ["lib", "plain"], None) == [
        "c::lib: does not build",
        "c::plain: does not build",
    ]
    assert fc.listing_failures("c", ["lib"], ("a", "b")) == [
        "c::lib: does not build with ['a', 'b']"
    ]
    assert fc.listing_failures("c", [], ("a",)) == []


def test_repository_wiring(tt: ModuleType) -> None:
    script = (ROOT / "scripts" / "test-feature-complete.sh").read_text()
    assert "feature_complete.py" in script
    check = (ROOT / "scripts" / "check.sh").read_text()
    assert 'FATHOMDB_FEATURE_COMPLETE:-0}" = "1"' in check
    assert "scripts/test-feature-complete.sh" in check
    agent_test = (ROOT / "scripts" / "agent-test.sh").read_text()
    for line in (
        "run_tier_suite fast check-test-target-coverage python3 scripts/check-test-target-coverage.py",
        "run_tier_suite fast test-test-targets python3 scripts/tests/test_test_targets.py",
    ):
        assert line in agent_test, line
    # The committed matrix is exactly what --write-matrix renders, including
    # the gate-derived extra sets for item-level feature tests no target
    # requires.
    crates = tt.read_workspace(ROOT)
    matrix = ROOT / "scripts" / "test-feature-matrix.toml"
    extras = tt.load_extra_sets(matrix)
    assert matrix.read_text() == tt.render_matrix(tt.derive_matrix(crates), extras)
    for known in (
        ("fathomdb-cli", ("default-embedder",)),
        ("fathomdb-cli", ("default-reranker",)),
        ("fathomdb-embedder", ("rerank-cuda",)),
    ):
        assert known in extras, (known, extras)
    # A test target (tegra_fragmented_va_cuda) requires embed-cuda, so that set
    # is target-derived; an identical extra set would be redundant.
    entries = tt.derive_matrix(crates)
    assert ("fathomdb-embedder", ("embed-cuda",)) in entries, entries
    assert ("fathomdb-embedder", ("embed-cuda",)) not in extras, extras
    # The calibration's assertions run in a gate-run test; only the writer of
    # the committed record is excluded.
    calibration = (
        ROOT / "src/rust/crates/fathomdb-embedder/tests/cross_backend_calibration.rs"
    ).read_text()
    assert "#[test]\nfn calibration_cpu_baseline_components_hold() {" in calibration
    for assertion in (
        'assert!(mean_l2 > 1e-3, "pinned mean fixture must be non-degenerate (‖mean‖₂={mean_l2:.6})");',
        'assert_eq!(m.mean_centered_flips_total, 0, "CPU baseline mean-centered flips must be 0");',
        'assert!(m.p2_l2_max < 1e-4, "CPU baseline P2 L2 max {:.3e} unexpectedly large", m.p2_l2_max);',
    ):
        assert calibration.count(assertion) == 1, assertion
    body = calibration.split("fn calibration_cpu_baseline_components_hold() {")[1]
    body = body.split("\n}\n")[0]
    assert "assert_cpu_baseline_components(" in body, body
    assert "write_durable_doc" not in body, body
    allowlist = tt.load_allowlist(ROOT / "scripts" / "test-skip-allowlist.toml")
    assert all(entry["reason"].strip() for entry in allowlist)
    excluded = [entry["id"] for entry in allowlist if entry.get("exclude")]
    assert (
        "fathomdb-embedder::cross_backend_calibration::calibration_reports_p1_flips_and_p2_l2"
        in excluded
    )
    assert not any("calibration_cpu_baseline_components_hold" in e for e in excluded)


def test_grouped_engine_tests_forbid_process_global_mutations(tt: ModuleType) -> None:
    with tempfile.TemporaryDirectory() as tmp:
        repo = Path(tmp)
        tests_dir = repo / "src" / "rust" / "crates" / "fathomdb-engine" / "tests"
        (tests_dir / "clean_group").mkdir(parents=True)
        (tests_dir / "clean_group" / "main.rs").write_text("mod ok;\n", encoding="utf-8")
        (tests_dir / "clean_group" / "ok.rs").write_text(
            "// std::env::set_var(\"COMMENTED\", \"1\");\n"
            "#[test]\n"
            "fn pure_test() {\n"
            "    let x = 1 + 1; // std::env::set_var(\"INLINE_COMMENT\", \"1\");\n"
            "    assert_eq!(x, 2);\n"
            "}\n",
            encoding="utf-8",
        )
        # Standalone binary and support/fixtures helpers are allowed to mutate globals.
        (tests_dir / "standalone_env.rs").write_text(
            "#[test]\nfn isolated() { unsafe { std::env::set_var(\"K\", \"V\"); } }\n",
            encoding="utf-8",
        )
        (tests_dir / "support").mkdir(parents=True)
        (tests_dir / "support" / "helper.rs").write_text(
            "pub fn helper() { std::env::set_var(\"K\", \"V\"); }\n",
            encoding="utf-8",
        )
        assert tt.check_grouped_test_isolation(repo) == []

        # Adding process-global mutations (qualified or imported unqualified) must fail with file:line + pattern.
        (tests_dir / "bad_group").mkdir(parents=True)
        (tests_dir / "bad_group" / "main.rs").write_text("mod leaky;\n", encoding="utf-8")
        (tests_dir / "bad_group" / "leaky.rs").write_text(
            "use std::env::set_var;\n"
            "#[test]\n"
            "fn leaks_globals() {\n"
            "    unsafe { std::env::set_var(\"FOO\", \"BAR\"); }\n"
            "    unsafe { env::remove_var(\"FOO\"); }\n"
            "    fathomdb_engine::configure_runtime(Default::default());\n"
            "    let _ = std::env::set_current_dir(\"/tmp\");\n"
            "    unsafe { set_var(\"IMPORTED\", \"1\"); }\n"
            "}\n",
            encoding="utf-8",
        )
        hits = tt.check_grouped_test_isolation(repo)
        assert len(hits) == 5, hits
        joined = "\n".join(hits)
        for token in (
            "bad_group/leaky.rs:4",
            "set_var",
            "bad_group/leaky.rs:5",
            "remove_var",
            "bad_group/leaky.rs:6",
            "configure_runtime",
            "bad_group/leaky.rs:7",
            "set_current_dir",
            "bad_group/leaky.rs:8",
        ):
            assert token in joined, (token, hits)

    # Real repository grouped crates must be clean.
    assert tt.check_grouped_test_isolation(ROOT) == []


def main() -> None:
    tt = load("test_targets", ROOT / "scripts" / "lib" / "test_targets.py")
    fc = load("feature_complete", ROOT / "scripts" / "lib" / "feature_complete.py")
    for test in (
        test_cfg_parsing,
        test_read_fixture_workspace,
        test_matrix_round_trip,
        test_coverage_check,
        test_library_test_allowlist,
        test_library_allowlist_target_boundary,
        test_extra_sets,
        test_write_matrix_preserves_extras,
        test_repository_wiring,
        test_grouped_engine_tests_forbid_process_global_mutations,
    ):
        test(tt)
        print(f"ok    {test.__name__}")
    test_skip_contract(fc, tt)
    print("ok    test_skip_contract")
    test_skip_markers(fc, tt)
    print("ok    test_skip_markers")
    for paired in (
        test_derive_extra_sets,
        test_plan_runs,
        test_parent_counts,
        test_child_scopes,
        test_status_rules,
        test_run_failures,
    ):
        paired(fc, tt)
        print(f"ok    {paired.__name__}")
    test_canonical_properties(tt)
    print("ok    test_canonical_properties")
    for test in (
        test_cuda_preflight,
        test_runner_environment,
        test_slice72_assets,
        test_weight_provisioning,
        test_onnx_provisioning,
        test_listing_preserves_both_captured_streams,
        test_run_pairs,
    ):
        test(fc)
        print(f"ok    {test.__name__}")
    print("ok    test-targets")


if __name__ == "__main__":
    main()
