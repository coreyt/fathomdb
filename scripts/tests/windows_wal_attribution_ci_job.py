#!/usr/bin/env python3
"""Slice 65: protects the hosted Windows attribution witness and its redacted
retained artifact from a later Linux-only edit.

Single-process Python implementation invoked by
scripts/tests/test_windows_wal_attribution_ci_job.sh. Parses ci.yml, Rust/Python
sources, and the managed-connection owner inventory once in memory and executes
all positive, owner-contract, and mutation arms without subprocess churn.
"""

from __future__ import annotations

import ast
import importlib.util
import os
from pathlib import Path
import re
import sys

SCRIPT_DIR = Path(__file__).resolve().parent
REPO_ROOT = SCRIPT_DIR.parent.parent
if str(SCRIPT_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPT_DIR))

from rust_source_lex import outer_attributes  # noqa: E402
from slice65_managed_connection_owners import (  # noqa: E402
    owner_errors,
    production,
    source_inventory,
)


class Recorder:
    def __init__(self, emit: bool = True) -> None:
        self.passed = 0
        self.failed = 0
        self.emit = emit
        self.messages: list[str] = []

    def pass_(self, message: str) -> None:
        self.passed += 1
        line = f"PASS  {message}"
        if self.emit:
            print(line)
        else:
            self.messages.append(line)

    def fail(self, message: str) -> None:
        self.failed += 1
        line = f"FAIL  {message}"
        if self.emit:
            print(line, file=sys.stderr)
        else:
            self.messages.append(line)

    def assert_contains(self, haystack: str, *needles_and_message: str) -> None:
        *needles, message = needles_and_message
        missing = [n for n in needles if n not in haystack]
        if not missing:
            self.pass_(message)
        else:
            self.fail(f"{message} (missing: {', '.join(missing)})")

    def assert_absent(self, haystack: str, needle: str, message: str) -> None:
        if needle in haystack:
            self.fail(f"{message} (unexpected: {needle})")
        else:
            self.pass_(message)

    def assert_before_in_text(
        self, text: str, first: str, second: str, description: str
    ) -> None:
        idx = text.find(first)
        if idx != -1:
            after = text[idx + len(first) :]
            nl = after.find("\n")
            if nl != -1 and second in after[nl + 1 :]:
                self.pass_(description)
                return
        self.fail(f"{description} (expected {first} before {second})")

    def assert_cfg_test_near_marker(
        self, text: str, marker: str, description: str
    ) -> None:
        last_test_cfg = -100
        for lineno, line in enumerate(text.splitlines(), start=1):
            if "#[cfg(test)]" in line:
                last_test_cfg = lineno
            if marker in line:
                if 0 <= lineno - last_test_cfg <= 5:
                    self.pass_(description)
                else:
                    self.fail(
                        f"{description} (missing nearby #[cfg(test)] for: {marker})"
                    )
                return
        self.pass_(description)


def extract_job_block(ci_text: str) -> str:
    lines: list[str] = []
    in_block = False
    job_header = re.compile(r"^  [A-Za-z0-9_-]+:")
    for line in ci_text.splitlines(keepends=True):
        if line.startswith("  windows-wal-attribution:"):
            in_block = True
            lines.append(line)
            continue
        if in_block and job_header.match(line):
            in_block = False
        if in_block:
            lines.append(line)
    return "".join(lines)


RUST_FN_RE = re.compile(r"(?m)^    (?:pub(?:\(crate\))? )?fn (\w+)\(")


def parse_rust_bodies(source: str) -> dict[str, str]:
    starts = list(RUST_FN_RE.finditer(source))
    ends = [m.start() for m in starts[1:]] + [len(source)]
    bodies: dict[str, str] = {}
    for m, end in zip(starts, ends):
        name = m.group(1)
        if name not in bodies:
            bodies[name] = source[m.start() : end]
    return bodies


def parse_python_bodies(source: str, filename: str) -> dict[str, str]:
    lines = source.splitlines(keepends=True)
    tree = ast.parse(source, filename=filename)
    bodies: dict[str, str] = {}
    for node in tree.body:
        if isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef)):
            if node.name not in bodies:
                bodies[node.name] = "".join(lines[node.lineno - 1 : node.end_lineno])
    return bodies


def strip_mod_tests(source: str) -> str:
    lines: list[str] = []
    for line in source.splitlines(keepends=True):
        if line.rstrip("\r\n") == "mod tests {":
            break
        lines.append(line)
    return "".join(lines)


def check_workflow(ci_text: str, rec: Recorder) -> None:
    job = extract_job_block(ci_text)
    code = "\n".join(
        line for line in job.splitlines() if not line.lstrip().startswith("#")
    )
    if job:
        rec.pass_("ci.yml defines Windows WAL attribution")
    else:
        rec.fail("ci.yml has no windows-wal-attribution job")
    rec.assert_contains(code, "runs-on: windows-latest", "job runs on hosted Windows x64")
    rec.assert_contains(code, 'FATHOMDB_WAL_ATTRIBUTION = "1"', "job opts into private attribution")
    rec.assert_contains(
        code,
        "wal_attribution_owned_reader_typed_refusal_then_post_release_sampler_is_recorded",
        "job runs truthful managed-reader record contract",
    )
    rec.assert_contains(
        code,
        "tests::wal_attribution_owned_reader_typed_refusal_then_post_release_sampler_is_recorded",
        "job selects the truthful full exact lib-test path",
    )
    rec.assert_contains(
        code,
        "managed-reader attribution command selected zero tests",
        "job rejects a zero-test managed-reader invocation",
    )
    rec.assert_contains(
        code,
        "managed_reader_original_erase=typed_erasure_incomplete owned_busy_attempts=5",
        "job requires the original managed-reader typed busy marker",
    )
    rec.assert_contains(
        code,
        "managed_reader_completion_ack reader_autocommit=1 collector_roles=idle",
        "job requires post-finish managed-reader acknowledgement",
    )
    rec.assert_contains(
        code,
        "managed_reader_native_state_inventory=state_inventory=complete reason=complete",
        "job requires complete managed-reader native-state inventory",
    )
    rec.assert_contains(
        code,
        "managed_reader_sampler_native_state control=binding_sampler phase=before",
        "job requires managed-reader sampler before facts",
    )
    rec.assert_contains(
        code,
        "managed_reader_sampler_native_state control=binding_sampler phase=after",
        "job requires managed-reader sampler after facts",
    )
    rec.assert_contains(
        code,
        "managed_reader_sampler_terminal outcome=",
        "job requires managed-reader sampler terminal outcome",
    )
    rec.assert_contains(
        code,
        "wal_attribution_retained_materialized_result_is_idle_at_checkpoint",
        "job runs retained-result idle control",
    )
    rec.assert_contains(
        code,
        "tests::wal_attribution_reader_handoff_is_idle_before_materialized_reply",
        "job selects the exact reader-handoff control",
    )
    rec.assert_contains(
        code,
        "reader-handoff attribution command selected zero tests",
        "job rejects a zero-test reader-handoff invocation",
    )
    rec.assert_contains(
        code,
        "slice65_wal reader_handoff_idle_before_reply=passed",
        "job requires the reader-handoff artifact marker",
    )
    rec.assert_absent(
        code,
        "tests::wal_attribution_incident_checkpoint_ladder_retains_typed_erase_observation",
        "job does not select the perturbing pre-erase raw ladder as primary evidence",
    )
    rec.assert_contains(
        code,
        "tests::wal_attribution_actual_checkpoint_observation_retains_real_attempt_facts",
        "job selects the exact direct-Rust actual-checkpoint control",
    )
    rec.assert_contains(
        code,
        "actual-checkpoint observation selected zero tests",
        "job rejects a zero-test direct-Rust actual-checkpoint invocation",
    )
    rec.assert_contains(
        code,
        "slice65_wal actual_checkpoint control=direct_rust phase=before",
        "job retains direct-Rust pre-attempt facts",
    )
    rec.assert_contains(
        code,
        "slice65_wal actual_checkpoint control=direct_rust phase=after",
        "job retains direct-Rust post-attempt facts",
    )
    rec.assert_contains(
        code,
        "slice65_wal actual_checkpoint control=python_serial phase=before",
        "job retains installed-Python pre-attempt facts",
    )
    rec.assert_contains(
        code,
        "slice65_wal actual_checkpoint control=python_serial phase=after",
        "job retains installed-Python post-attempt facts",
    )
    rec.assert_contains(
        code,
        "wal_attribution_projection_worker_typed_refusal_then_post_release_sampler_is_recorded",
        "job runs truthful projection-worker record contract",
    )
    rec.assert_contains(
        code,
        "tests::wal_attribution_projection_worker_typed_refusal_then_post_release_sampler_is_recorded",
        "job selects the truthful full projection-worker lib-test path",
    )
    rec.assert_contains(
        code,
        "projection-worker attribution command selected zero tests",
        "job rejects a zero-test projection-worker invocation",
    )
    rec.assert_contains(
        code,
        "projection_worker_original_erase=typed_erasure_incomplete owned_busy_attempts=5",
        "job requires the original projection-worker typed busy marker",
    )
    rec.assert_contains(
        code,
        "projection_worker_completion_ack worker_autocommit=1 collector_roles=idle",
        "job requires post-finish projection-worker acknowledgement",
    )
    rec.assert_contains(
        code,
        "projection_worker_native_state_inventory=state_inventory=complete reason=complete",
        "job requires complete projection-worker native-state inventory",
    )
    rec.assert_contains(
        code,
        "projection_worker_sampler_native_state control=binding_sampler phase=before",
        "job requires projection-worker sampler before facts",
    )
    rec.assert_contains(
        code,
        "projection_worker_sampler_native_state control=binding_sampler phase=after",
        "job requires projection-worker sampler after facts",
    )
    rec.assert_contains(
        code,
        "projection_worker_sampler_terminal outcome=",
        "job requires projection-worker sampler terminal outcome",
    )
    rec.assert_contains(
        code,
        "tests::wal_attribution_post_commit_acknowledges_and_records_raw_checkpoint_diagnostic",
        "job selects the exact post-commit diagnostic control",
    )
    rec.assert_contains(
        code,
        "post-commit diagnostic command selected zero tests",
        "job rejects a zero-test post-commit diagnostic invocation",
    )
    rec.assert_contains(
        code,
        "slice65_wal post_commit_ack direct_inventory=",
        "job requires direct post-commit transaction facts",
    )
    rec.assert_contains(
        code,
        "collector_roles=idle",
        "job retains collector state separately from direct transaction facts",
    )
    rec.assert_contains(
        code,
        "slice65_wal post_commit_raw case=pre_close",
        "job requires redacted pre-close raw checkpoint samples",
    )
    rec.assert_contains(
        code,
        "slice65_wal post_commit_child_raw case=after_close",
        "job requires the redacted fresh-child probe outcome",
    )
    rec.assert_contains(
        code,
        "python_binding_completion_ack reader_autocommit=1 collector=idle",
        "job requires installed binding direct completion acknowledgement",
    )
    rec.assert_absent(
        code,
        "python_binding_completion_ack collector=idle",
        "job does not accept the collector-only binding completion marker",
    )
    rec.assert_contains(
        code,
        "$artifact -SimpleMatch 'slice65_wal python_binding_completion_ack reader_autocommit=1 collector=idle'",
        "job requires the binding completion acknowledgement in the retained artifact",
    )
    rec.assert_absent(
        code,
        "python_binding_snapshot_released",
        "job does not require the removed binding post-release marker",
    )
    rec.assert_contains(
        code,
        "python_binding_direct_inventory=",
        "job requires direct installed binding inventory",
    )
    rec.assert_contains(
        code,
        "python_binding_direct_inventory=roles=writer:0,readers:0-7,dispatcher:0,workers:0-1;writer=autocommit;readers=8-autocommit;dispatcher=autocommit;workers=2-autocommit;creation=writer:1,readers:8,dispatcher:1,workers:2,probes:0",
        "installed binding expects no cfg(test)-only runtime probes",
    )
    rec.assert_contains(
        code,
        "python_binding_held_reader_native_state=",
        "job requires the held reader native-state positive control",
    )
    rec.assert_contains(
        code,
        "readers:0(auto=0,txn=read,",
        "job requires held reader autocommit-off/read-state evidence",
    )
    rec.assert_contains(
        code,
        "python_binding_native_state_inventory=state_inventory=complete reason=complete",
        "job requires post-release complete native-state inventory",
    )
    rec.assert_contains(
        code,
        "workers:1(auto=1,txn=none,busy=0,received=1)",
        "job requires every managed role to be direct-native idle",
    )
    rec.assert_contains(
        code,
        "python_binding_native_state control=binding_sampler phase=before",
        "job requires binding sampler native state before each checkpoint",
    )
    rec.assert_contains(
        code,
        "python_binding_native_state control=binding_sampler phase=after",
        "job requires binding sampler native state after each checkpoint",
    )
    rec.assert_contains(
        code,
        "installed binding sampler did not retain complete before/after native-state facts",
        "job fails closed on incomplete sampler native state",
    )
    rec.assert_contains(
        code,
        "python_binding_raw case=before_engine_sampler",
        "job requires the first installed binding raw sample",
    )
    rec.assert_contains(
        code,
        "python_binding_engine_sampler",
        "job requires exactly one installed binding Engine-path sampler",
    )
    rec.assert_contains(
        code,
        "python_binding_raw case=after_engine_sampler",
        "job requires the second installed binding raw sample",
    )
    rec.assert_contains(
        code,
        "python_binding_child_raw case=after_close",
        "job requires the conditional installed binding child probe outcome",
    )
    rec.assert_contains(
        code,
        "wal_attribution_close_boundary_raw_checkpoint_is_clean",
        "job runs direct close-boundary control",
    )
    rec.assert_contains(
        code,
        "wal_attribution_close_boundary_fresh_open_is_clean",
        "job runs fresh-open close-boundary control",
    )
    rec.assert_contains(
        code,
        "wal_attribution_close_boundary_read_get_is_clean",
        "job runs read-get close-boundary control",
    )
    rec.assert_contains(
        code,
        "wal_attribution_close_boundary_neighbors_is_clean",
        "job runs neighbors close-boundary control",
    )
    rec.assert_contains(
        code,
        "close-boundary direct checkpoint control selected zero tests",
        "job rejects zero selected direct close-boundary tests",
    )
    rec.assert_contains(
        code,
        "close-boundary fresh-open control selected zero tests",
        "job rejects zero selected fresh-open close-boundary tests",
    )
    rec.assert_contains(
        code,
        "close-boundary read-get control selected zero tests",
        "job rejects zero selected read-get close-boundary tests",
    )
    rec.assert_contains(
        code,
        "close-boundary neighbors control selected zero tests",
        "job rejects zero selected neighbors close-boundary tests",
    )
    rec.assert_contains(
        code, "test_slice65_wal_attribution_installed.py", "job runs installed-wheel controls"
    )
    rec.assert_contains(code, "--control retained", "job runs installed retained-result control")
    rec.assert_contains(
        code, "current_head=$(git rev-parse HEAD)", "job records current source identity"
    )
    rec.assert_contains(
        code,
        "args: --release --out ${{ github.workspace }}/dist-slice65-test -i python3.11 --features pyo3/extension-module,test-hooks",
        "job builds the disposable wheel at an explicit workspace-absolute path",
    )
    rec.assert_contains(
        code,
        '$currentWheelDir = Join-Path $env:GITHUB_WORKSPACE "dist-slice65-test"',
        "job derives the current wheel directory from the workspace",
    )
    rec.assert_contains(
        code,
        "Test-Path -LiteralPath $currentWheelDir -PathType Container",
        "job fails closed when the current wheel directory is missing",
    )
    rec.assert_contains(
        code,
        '$currentWheelCandidates = @(Get-ChildItem -LiteralPath $currentWheelDir -Filter "*.whl" -File)',
        "job discovers the disposable current wheel only beneath the resolved workspace directory",
    )
    rec.assert_contains(
        code,
        "expected exactly one disposable current test-hooks wheel",
        "job rejects an ambiguous disposable current wheel output",
    )
    rec.assert_contains(
        code, "current_wheel_path=", "job records the resolved current wheel path"
    )
    rec.assert_contains(
        code, "current_wheel_sha256=", "job records current wheel digest"
    )
    rec.assert_contains(
        code,
        '& "$currentEnv\\Scripts\\python.exe" -m pip install --no-index --no-deps $currentWheel',
        "job installs exactly the resolved current wheel",
    )
    rec.assert_absent(
        code,
        "src/python/dist-slice65-test",
        "job does not look for the disposable wheel beneath the Python source directory",
    )
    rec.assert_absent(
        code,
        'Get-ChildItem -Path "dist-slice65-test"',
        "job has no naked relative current-wheel lookup",
    )
    rec.assert_absent(
        code, "-Recurse", "job does not recursively discover a current wheel"
    )
    rec.assert_contains(
        code, "released_native_sha256=", "job records released native input identity"
    )
    rec.assert_contains(
        code, "test-hooks", "job builds a non-shipping test-hooks wheel"
    )
    rec.assert_contains(
        code, "fathomdb==0.8.22", "job installs the released 0.8.22 comparison wheel"
    )
    rec.assert_contains(
        code, "serial_wheel_selector=released-0.8.22", "job retains released-wheel selector"
    )
    rec.assert_contains(
        code,
        "serial_wheel_selector=current-source-test-hooks",
        "job retains current-wheel selector",
    )
    rec.assert_contains(
        code,
        "src/python/pyproject.toml",
        "job derives the disposable current-wheel version from candidate source",
    )
    rec.assert_contains(
        code,
        "$currentWheelVersion",
        "job binds every current-wheel control to the candidate version",
    )
    cur_count = sum(
        1 for line in code.splitlines() if "--wheel-version $currentWheelVersion" in line
    )
    if cur_count == 3:
        rec.pass_("job checks all three current-wheel controls against the candidate version")
    else:
        rec.fail(f"job has {cur_count} current-wheel version controls; expected 3")
    rel_count = sum(
        1 for line in code.splitlines() if "--wheel-version 0.8.22" in line
    )
    if rel_count == 1:
        rec.pass_("job keeps the released baseline version separate from the candidate version")
    else:
        rec.fail(f"job has {rel_count} released-wheel version controls; expected 1")
    rec.assert_contains(
        code,
        "--observe-baseline-first-erase",
        "job explicitly observes exactly the released serial first erase",
    )
    rec.assert_contains(
        code, "$releasedSerialExit", "job retains the released serial process outcome"
    )
    rec.assert_contains(
        code,
        "BASELINE_FIRST_ERASE outcome=typed_erasure_incomplete",
        "job parses the typed first-erase baseline observation",
    )
    rec.assert_contains(
        code,
        "BASELINE_FIRST_ERASE outcome=clean_completion",
        "job parses the clean first-erase baseline observation",
    )
    rec.assert_contains(
        code,
        "OBSERVED_EXPECTED_ERASURE_INCOMPLETE",
        "job emits the typed released failure observation",
    )
    rec.assert_contains(
        code,
        "OBSERVED_CLEAN_SERIAL_COMPLETION",
        "job emits the clean released completion observation",
    )
    rec.assert_contains(
        code,
        "$releasedSerialExit -eq 65",
        "job accepts only the typed baseline observation exit",
    )
    rec.assert_contains(
        code,
        "$releasedSerialExit -eq 66",
        "job accepts only the clean baseline observation exit",
    )
    rec.assert_contains(
        code,
        "released serial baseline did not produce an accepted first-erase observation",
        "job rejects every other released baseline process outcome",
    )
    rec.assert_contains(
        code,
        "serial_current_attribution_expected=1",
        "job validates current serial attribution marker",
    )
    rec.assert_contains(
        code,
        "serial_idle_after_read_get=passed",
        "job retains immediate serial read.get idle marker",
    )
    rec.assert_contains(
        code,
        "serial_idle_after_neighbors=passed",
        "job retains immediate serial neighbors idle marker",
    )
    rec.assert_contains(
        code,
        "erasure_busy_cross_process_windows_yields_typed_diagnostic",
        "job retains external-reader comparison",
    )
    rec.assert_contains(
        code,
        "external-reader attribution command selected zero tests",
        "job rejects a zero-test external-reader invocation",
    )
    rec.assert_contains(
        code, "running 1 test", "job rejects a zero-test managed-reader invocation"
    )
    rec.assert_contains(
        code,
        'Select-String -Path $managedReaderLog -SimpleMatch "running 1 test" -Quiet',
        "job checks managed-reader output for an executed test",
    )
    rec.assert_contains(code, "--nocapture", "job retains diagnostic lifecycle markers")
    rec.assert_contains(
        code, "slice65-windows-wal-attribution.log", "job writes Slice 65 artifact"
    )
    rec.assert_contains(
        code,
        "slice65-windows-wal-attribution-${{ github.run_id }}-${{ github.run_attempt }}",
        "artifact name is unique",
    )
    rec.assert_contains(code, "if: always()", "artifact uploads after a failure")
    rec.assert_contains(
        code,
        "actions/upload-artifact@043fb46d1a93c77aae656e7c1c64a875d1fc6a0a",
        "artifact uploader is pinned",
    )
    rec.assert_contains(
        code,
        "tests::local_canonical_path_does_not_strand_idle_wal_readers",
        "job retains canonical Windows path control unconditionally",
    )
    rec.assert_contains(
        code,
        "tests::unpatched_sqlite_refuses_unsimplifiable_local_verbatim_paths",
        "job retains verbatim Windows path control unconditionally",
    )
    rec.assert_contains(
        code,
        "cargo test --locked -p fathomdb-cli --test migrate_cli",
        "job retains Windows migrate CLI smoke unconditionally",
    )
    rec.assert_contains(
        code,
        "slice60-windows-wal-diagnostic.log",
        "job retains Slice 60 cross-process WAL diagnostic log",
    )
    for step_name in (
        "Run cross-process WAL checkpoint diagnosis",
        "Execute real Windows canonical and verbatim path controls",
        "Run Windows fathomdb migrate 37-to-38 CLI smoke tests",
    ):
        step_match = re.search(
            rf"^      - name: {re.escape(step_name)}\n(.*?)(?=^      - |\Z)",
            code,
            re.M | re.S,
        )
        if step_match and not re.search(r"^\s*if:", step_match.group(1), re.M):
            rec.pass_(f"{step_name} runs unconditionally outside slice65-source gating")
        else:
            rec.fail(f"{step_name} must run unconditionally outside slice65-source gating")
    rec.assert_before_in_text(
        code,
        "--control serial",
        "--control binding",
        "installed serial control runs before the binding diagnostic",
    )
    rec.assert_before_in_text(
        code,
        "--control binding",
        "--control retained",
        "installed binding diagnostic runs before retained-result control",
    )
    rec.assert_before_in_text(
        code,
        "post-commit diagnostic command selected zero tests",
        "serial_wheel_selector=current-source-test-hooks",
        "current instrumented serial control runs after post-commit diagnostic artifact",
    )


class BodyCache:
    def __init__(self) -> None:
        self._rust: dict[tuple[str, str], dict[str, str]] = {}
        self._py: dict[tuple[str, str], dict[str, str]] = {}
        self._mr_gate: dict[str, tuple[bool, str]] = {}

    def rust(self, key: str, text: str) -> dict[str, str]:
        cache_key = (key, text)
        res = self._rust.get(cache_key)
        if res is None:
            res = parse_rust_bodies(text)
            self._rust[cache_key] = res
        return res

    def python(self, key: str, text: str) -> dict[str, str]:
        cache_key = (key, text)
        res = self._py.get(cache_key)
        if res is None:
            res = parse_python_bodies(text, key)
            self._py[cache_key] = res
        return res

    def managed_reader_gate(self, wal_text: str) -> tuple[bool, str]:
        res = self._mr_gate.get(wal_text)
        if res is not None:
            return res
        try:
            match = re.search(
                r"(?m)^    pub fn pause_reader_after_wal_snapshot_for_test\(", wal_text
            )
            assert match is not None, "managed-reader hook missing"
            gates = [
                a
                for a in outer_attributes(wal_text, match.start() + 4)
                if a.startswith("#[cfg")
            ]
            assert gates == ['#[cfg(any(test,feature="test-hooks"))]'], str(gates)
            res = (True, "")
        except AssertionError as exc:
            res = (False, str(exc))
        self._mr_gate[wal_text] = res
        return res


SOURCE_MARKERS = (
    "slice65_wal managed_reader_snapshot_ready",
    "pause_reader_after_wal_snapshot_for_test",
    "wal_attribution_checkpoints_for_test",
    "managed_reader_original_erase=typed_erasure_incomplete owned_busy_attempts=",
    "managed_reader_completion_ack reader_autocommit=1 collector_roles=idle",
    "managed_reader_native_state_inventory=",
    "managed_reader_sampler_native_state",
    "managed_reader_sampler_terminal outcome=",
    "active_roles == vec![(WalAttributionRole::ReaderWorker, 0)]",
    "SELECT COUNT(*) FROM canonical_nodes",
    "owned_reader_snapshot",
    "owned_runtime_transaction",
    "reader_handoff_idle_before_reply=passed",
    "fn wal_attribution_incident_checkpoint_ladder_retains_typed_erase_observation",
    '"old_close"',
    "incident_ladder stage=after_fresh_reads",
    "incident_ladder runtime_probe_drop_ack",
    "incident_ladder typed_erase_observation=wal_checkpoint",
    "incident_ladder erase_observation=",
    "RuntimeProbeRegistration",
    "runtime_probe_actual_drop",
    "retained_materialized_idle=passed",
    "projection_worker_transaction_ready",
    "fn wal_attribution_projection_worker_typed_refusal_then_post_release_sampler_is_recorded",
    "projection_worker_original_erase=typed_erasure_incomplete owned_busy_attempts=",
    "projection_worker_completion_ack worker_autocommit=1 collector_roles=idle",
    "projection_worker_native_state_inventory=",
    "projection_worker_sampler_native_state",
    "projection_worker_sampler_terminal outcome=",
    "fn wal_attribution_post_commit_acknowledges_and_records_raw_checkpoint_diagnostic",
    "post_commit_ack_for_test",
    "post_commit_raw case={case}",
    "post_commit_child_raw case=after_close",
    "WalConnectionInventory",
    "RuntimeConnectionInventoryRequest",
    "report_runtime_connection_inventory_for_test",
    "ManagedConnectionRegistry",
    "post_commit_inventory=incomplete",
    "fn wal_attribution_close_boundary_raw_checkpoint_is_clean",
    "fn wal_attribution_close_boundary_fresh_open_is_clean",
    "fn wal_attribution_close_boundary_read_get_is_clean",
    "fn wal_attribution_close_boundary_neighbors_is_clean",
    "unclassified_external",
)

CFG_TEST_RUNTIME_MARKERS = (
    "runtime_probe_lifecycle: Mutex<RuntimeProbeLifecycle>",
    "struct RuntimeProbeLifecycle",
    "struct RuntimeProbeRegistration",
    "struct RuntimeProbeConnection",
    "fn register_runtime_probe",
    "impl RuntimeProbeRegistration",
    "impl Drop for RuntimeProbeRegistration",
    "impl RuntimeProbeConnection",
)


def check_sources(texts: dict[str, str], cache: BodyCache, rec: Recorder) -> None:
    engine_bodies = cache.rust("ENGINE_SOURCE", texts["ENGINE_SOURCE"])
    wal_bodies = cache.rust("WAL_RUNTIME_SOURCE", texts["WAL_RUNTIME_SOURCE"])
    erasure_bodies = cache.rust("ERASURE_SOURCE", texts["ERASURE_SOURCE"])
    runtime_bodies = cache.rust("RUNTIME_SOURCE", texts["RUNTIME_SOURCE"])
    py_bodies = cache.python("PY_CONTROL", texts["PY_CONTROL"])

    combined = " ".join(
        (
            texts["SOURCE_TEST"],
            texts["ENGINE_SOURCE"],
            texts["WAL_RUNTIME_SOURCE"],
            texts["READER_POOL_SOURCE"],
            texts["PROJECTION_WORKER_SOURCE"],
        )
    )
    for marker in SOURCE_MARKERS:
        rec.assert_contains(combined, marker, f"source retains {marker}")

    rec.assert_contains(
        texts["PY_ENGINE_SOURCE"],
        "_arm_next_reader_snapshot_pause_for_test",
        "wal_attribution_checkpoint_records_for_test",
        "installed binding exposes the rendezvous only in its test-hooks build",
    )
    rec.assert_contains(
        texts["PY_ENGINE_SOURCE"],
        "_arm_next_reader_completion_pause_for_test",
        "_wal_attribution_binding_inventory_for_test",
        "installed binding exposes completion and direct-inventory hooks only in its test-hooks build",
    )
    rec.assert_contains(
        texts["PY_ENGINE_SOURCE"],
        "_arm_binding_native_state_observation_for_test",
        "_drain_binding_native_state_observations_for_test",
        "installed binding exposes the private binding native-state observer only in its test-hooks build",
    )
    rec.assert_contains(
        texts["PY_ENGINE_SOURCE"],
        "_wal_attribution_binding_native_state_inventory_for_test",
        "installed binding exposes complete native-state inventory",
    )
    rec.assert_contains(
        texts["PY_TEST_SUPPORT_SOURCE"],
        "fn reader_native_state_for_test(&self)",
        "installed binding exposes held-reader positive evidence",
    )
    rec.assert_contains(
        texts["PY_TEST_SUPPORT_SOURCE"],
        "_native_raw_wal_checkpoint_for_test",
        "native raw-checkpoint hook implementation remains gated",
    )
    rec.assert_contains(
        texts["PY_SOURCE"],
        "wrap_pyfunction!(native_raw_wal_checkpoint_for_test, &m)",
        "installed binding exposes the native child raw-checkpoint hook only in its test-hooks build",
    )
    rec.assert_contains(
        texts["PY_ENGINE_SOURCE"],
        "_arm_actual_checkpoint_observation_for_test",
        "_drain_actual_checkpoint_observations_for_test",
        "installed serial exposes actual-checkpoint observation only in its test-hooks build",
    )
    rec.assert_contains(
        texts["ENGINE_CARGO_TOML"],
        "test-hooks = []",
        "engine reader rendezvous is a non-default test feature",
    )
    rec.assert_contains(
        texts["WAL_RUNTIME_SOURCE"],
        '#[cfg(any(test, feature = "test-hooks"))]',
        "pub fn pause_reader_after_wal_snapshot_for_test",
        "managed-reader hook is unavailable from shipped production builds",
    )
    mr_ok, mr_out = cache.managed_reader_gate(texts["WAL_RUNTIME_SOURCE"])
    if mr_ok:
        rec.pass_("managed-reader hook cfg requires unit tests or explicit test-hooks")
    else:
        rec.fail(
            f"managed-reader hook cfg requires unit tests or explicit test-hooks ({mr_out})"
        )

    rec.assert_contains(
        texts["READER_POOL_SOURCE"],
        "wal_attribution.fire_reader_completion_pause(connection.is_autocommit())",
        "reader pool retains the private completion-pause seam",
    )
    rec.assert_contains(
        texts["WAL_RUNTIME_SOURCE"],
        "binding_connection_inventory_for_test",
        "checkpoint_at_rest_for_test",
        "engine retains private inventory and checkpoint sampler seams",
    )
    rec.assert_contains(
        texts["WAL_RUNTIME_SOURCE"],
        "pub(crate) struct RuntimeConnectionInventoryRequest",
        "pub(crate) struct RuntimeNativeStateRequest",
        "WAL runtime owns both distinct inventory request carriers",
    )
    rec.assert_absent(
        texts["ENGINE_SOURCE"],
        "struct RuntimeConnectionInventoryRequest",
        "root no longer defines the WAL runtime inventory carrier",
    )
    rec.assert_contains(
        texts["PROJECTION_WORKER_SOURCE"],
        "fn report_runtime_connection_inventory_for_test(",
        "fn report_runtime_native_state_inventory_for_test(",
        "projection worker owns both connection-thread inventory reply arms",
    )
    rec.assert_absent(
        texts["ENGINE_SOURCE"],
        "fn report_runtime_connection_inventory_for_test(",
        "root no longer defines the projection connection inventory reply arm",
    )
    rec.assert_absent(
        texts["ENGINE_SOURCE"],
        "fn report_runtime_native_state_inventory_for_test(",
        "root no longer defines the projection native-state inventory reply arm",
    )
    rec.assert_contains(
        texts["WAL_ATTRIBUTION_SOURCE"],
        "NativeTransactionState",
        "native_connection_state_for_test",
        "WAL owner retains private native SQLite transaction and statement-state observation",
    )
    rec.assert_contains(
        texts["ENGINE_SOURCE"],
        "binding_native_state_observations",
        "engine retains the private binding observer field",
    )
    rec.assert_contains(
        texts["WAL_ATTRIBUTION_SOURCE"],
        'connection.transaction_state(Some("main"))',
        "connection.is_busy()",
        "WAL owner uses rusqlite state APIs on owning connections without custom SQLite FFI",
    )
    rec.assert_contains(
        texts["READER_POOL_SOURCE"],
        "WalNativeStateInventory",
        "reader pool retains the native-state reader request",
    )
    rec.assert_contains(
        texts["ENGINE_SOURCE"],
        '#[cfg(any(test, feature = "test-hooks"))]',
        "actual_checkpoint_observations: Mutex<Option<ActualCheckpointObserver>>",
        "actual checkpoint observation is test/test-hooks-only",
    )
    rec.assert_contains(
        texts["WAL_RUNTIME_SOURCE"],
        "native_raw_wal_checkpoint_for_test",
        "open_managed_connection",
        "engine retains the native fresh-child raw-checkpoint seam behind the audited opener",
    )
    rec.assert_contains(
        texts["ENGINE_SOURCE"],
        "fresh_writer_connection_open=",
        "source records the live fresh writer connection fact",
    )
    rec.assert_contains(
        texts["ENGINE_SOURCE"],
        "fn wal_attribution_owned_reader_typed_refusal_then_post_release_sampler_is_recorded",
        "engine source retains the WAL-attribution tests",
    )
    rec.assert_contains(
        texts["WAL_ATTRIBUTION_SOURCE"],
        "struct WalAttributionCollector",
        "enum WalAttributionRole",
        "WAL attribution module owns the runtime",
    )
    rec.assert_contains(
        texts["ERASURE_SOURCE"],
        "pub(crate) fn complete_erasure_at_rest(",
        "erasure source owns complete_erasure_at_rest",
    )
    for marker in CFG_TEST_RUNTIME_MARKERS:
        rec.assert_cfg_test_near_marker(
            texts["WAL_RUNTIME_SOURCE"],
            marker,
            f"runtime-probe ladder bookkeeping is cfg(test)-only: {marker}",
        )
    rec.assert_contains(
        texts["CONNECTION_SOURCE"],
        "fn open_managed_connection",
        "connection owner centralizes Engine-managed SQLite opens through the audited factory",
    )
    rec.assert_absent(
        texts["ENGINE_SOURCE"],
        "fn open_managed_connection",
        "root no longer defines the audited connection factory",
    )
    factory_opens = sum(
        sum(1 for line in strip_mod_tests(texts[k]).splitlines() if "Connection::open(" in line)
        for k in ("ENGINE_SOURCE", "CONNECTION_SOURCE", "WAL_RUNTIME_SOURCE")
    )
    if factory_opens == 1:
        rec.pass_("only the audited factory directly opens Engine SQLite connections")
    else:
        rec.fail(
            f"Engine, WAL runtime, and connection production sources have {factory_opens} direct SQLite opens; expected the one audited factory"
        )

    py_ctrl = texts["PY_CONTROL"]
    rec.assert_contains(
        py_ctrl,
        "--observe-baseline-first-erase",
        "installed serial control has an explicit first-erase baseline observation mode",
    )
    rec.assert_contains(
        py_ctrl,
        "ErasureIncompleteError",
        "installed serial baseline accepts only the typed erasure error",
    )
    rec.assert_contains(
        py_ctrl,
        'stage != "wal_checkpoint"',
        "installed serial baseline rejects a non-WAL erasure stage",
    )
    rec.assert_contains(
        py_ctrl,
        "frames still in the log",
        "installed serial baseline records normalized WAL frame evidence",
    )
    rec.assert_contains(
        py_ctrl,
        "BASELINE_FIRST_ERASE outcome=clean_completion",
        "installed serial baseline records clean first-erase completion separately",
    )
    rec.assert_absent(
        py_ctrl,
        "import sqlite3",
        "installed binding diagnostic never imports Python stdlib sqlite3",
    )
    rec.assert_absent(
        py_ctrl,
        "sqlite3.connect",
        "installed binding diagnostic never opens a stdlib raw checkpoint connection",
    )
    serial_incident_body = py_bodies.get("run_serial_incident", "")
    rec.assert_absent(
        serial_incident_body,
        "fresh.transition",
        "installed serial has no deletion transition after its one original erase",
    )
    rec.assert_absent(
        serial_incident_body,
        "fresh.purge",
        "installed serial has no purge after its one original erase",
    )
    binding_body = py_bodies.get("run_binding_reader_erase", "")
    rec.assert_before_in_text(
        binding_body,
        "completion_pause.reader_connection_autocommit_for_test()",
        "python_binding_completion_ack reader_autocommit=1 collector=idle",
        "binding diagnostic verifies actual reader autocommit before completion acknowledgement",
    )
    rec.assert_before_in_text(
        binding_body,
        "python_binding_completion_ack reader_autocommit=1 collector=idle",
        "python_binding_direct_inventory=",
        "binding diagnostic emits completion acknowledgement before direct inventory",
    )
    rec.assert_before_in_text(
        binding_body,
        "python_binding_direct_inventory=",
        '_raw_binding_checkpoint(path, "before_engine_sampler")',
        "binding diagnostic completes direct inventory before raw samples",
    )
    rec.assert_before_in_text(
        binding_body,
        '_raw_binding_checkpoint(path, "before_engine_sampler")',
        "samples = test_hooks._checkpoint_at_rest_for_test()",
        "binding diagnostic places the Engine sampler after raw sample one",
    )
    rec.assert_before_in_text(
        binding_body,
        "samples = test_hooks._checkpoint_at_rest_for_test()",
        '_raw_binding_checkpoint(path, "after_engine_sampler")',
        "binding diagnostic places raw sample two after the Engine sampler",
    )
    binding_erase_calls = sum(
        1 for line in binding_body.splitlines() if "engine.erase_source(" in line
    )
    if binding_erase_calls == 1:
        rec.pass_("binding diagnostic retains exactly one original erasure")
    else:
        rec.fail(
            f"binding diagnostic must retain exactly one original erasure; found {binding_erase_calls}"
        )
    rec.assert_contains(
        binding_body,
        "all(role_fact in before for role_fact in NATIVE_IDLE_ROLE_FACTS)",
        "every sampler before record carries all twelve native role facts",
    )
    rec.assert_contains(
        binding_body,
        "all(role_fact in after for role_fact in NATIVE_IDLE_ROLE_FACTS)",
        "every sampler after record carries all twelve native role facts",
    )
    rec.assert_contains(
        binding_body,
        "if first_raw[0] != 0 or second_raw[0] != 0:",
        "binding diagnostic runs the child only after a busy raw sample",
    )
    rec.assert_before_in_text(
        binding_body,
        "engine.close()",
        "subprocess.run(",
        "binding diagnostic closes and joins its Engine before the conditional child",
    )
    binding_child_calls = sum(
        1 for line in binding_body.splitlines() if "subprocess.run(" in line
    )
    if binding_child_calls == 1:
        rec.pass_("binding diagnostic retains exactly one conditional fresh child")
    else:
        rec.fail(
            f"binding diagnostic must retain exactly one conditional fresh child; found {binding_child_calls}"
        )
    binding_child_body = py_bodies.get("run_binding_child", "")
    rec.assert_contains(
        binding_child_body,
        "_native_raw_checkpoint_test_hook()._native_raw_wal_checkpoint_for_test(path)",
        "fresh child calls the native FathomDB/Rusqlite checkpoint hook",
    )

    actual_checkpoint_body = engine_bodies.get(
        "wal_attribution_actual_checkpoint_observation_retains_real_attempt_facts", ""
    )
    rec.assert_contains(
        actual_checkpoint_body,
        "arm_actual_checkpoint_observation_for_test",
        "direct-Rust actual-checkpoint control arms the private observer",
    )
    rec.assert_contains(
        actual_checkpoint_body,
        "fresh.engine.erase_source(",
        "direct-Rust actual-checkpoint control retains one original erase",
    )
    rec.assert_before_in_text(
        actual_checkpoint_body,
        "arm_actual_checkpoint_observation_for_test",
        "fresh.engine.erase_source(",
        "direct-Rust observer arms immediately before the original erase",
    )
    rec.assert_absent(
        actual_checkpoint_body,
        "incident_ladder_raw_checkpoint",
        "direct-Rust actual-checkpoint control has no raw TRUNCATE probe",
    )
    rec.assert_absent(
        actual_checkpoint_body,
        "RuntimeProbe",
        "direct-Rust actual-checkpoint control has no RuntimeProbe",
    )
    rec.assert_absent(
        actual_checkpoint_body,
        "wal_checkpoint_truncate_once",
        "direct-Rust actual-checkpoint control has no extra checkpoint call",
    )

    managed_reader_body = engine_bodies.get(
        "wal_attribution_owned_reader_typed_refusal_then_post_release_sampler_is_recorded",
        "",
    )
    mr_erase_calls = sum(
        1
        for line in managed_reader_body.splitlines()
        if "opened.engine.erase_source(" in line
    )
    if mr_erase_calls == 1:
        rec.pass_("managed-reader diagnostic retains exactly one original erase")
    else:
        rec.fail(
            f"managed-reader diagnostic must retain exactly one original erase; found {mr_erase_calls}"
        )
    rec.assert_contains(
        managed_reader_body,
        "arm_next_reader_completion_pause_for_test",
        "managed-reader diagnostic waits for post-finish owner-thread acknowledgement",
    )
    rec.assert_contains(
        managed_reader_body,
        "native_state_inventory_for_test",
        "managed-reader diagnostic requires complete native-state inventory",
    )
    rec.assert_contains(
        managed_reader_body,
        "state_inventory=incomplete",
        "managed-reader diagnostic emits incomplete inventory before failure",
    )
    rec.assert_contains(
        managed_reader_body,
        "arm_binding_native_state_observation_for_test",
        "managed-reader diagnostic arms the bounded sampler observer",
    )
    rec.assert_contains(
        managed_reader_body,
        "checkpoint_at_rest_for_test",
        "managed-reader diagnostic runs exactly one bounded sampler",
    )
    rec.assert_absent(
        managed_reader_body,
        "retry after release",
        "managed-reader diagnostic does not retry the original erase",
    )

    projection_worker_body = engine_bodies.get(
        "wal_attribution_projection_worker_typed_refusal_then_post_release_sampler_is_recorded",
        "",
    )
    pw_erase_calls = sum(
        1
        for line in projection_worker_body.splitlines()
        if "opened.engine.complete_erasure_at_rest(" in line
    )
    if pw_erase_calls == 1:
        rec.pass_("projection-worker diagnostic retains exactly one original erase")
    else:
        rec.fail(
            f"projection-worker diagnostic must retain exactly one original erase; found {pw_erase_calls}"
        )
    rec.assert_contains(
        projection_worker_body,
        "report_runtime_connection_inventory_for_test",
        "projection-worker diagnostic waits for post-finish owner-thread acknowledgement",
    )
    rec.assert_contains(
        projection_worker_body,
        "native_state_inventory_for_test",
        "projection-worker diagnostic requires complete native-state inventory",
    )
    rec.assert_contains(
        projection_worker_body,
        "state_inventory=incomplete",
        "projection-worker diagnostic emits incomplete inventory before failure",
    )
    rec.assert_contains(
        projection_worker_body,
        "arm_binding_native_state_observation_for_test",
        "projection-worker diagnostic arms the bounded sampler observer",
    )
    rec.assert_contains(
        projection_worker_body,
        "checkpoint_at_rest_for_test",
        "projection-worker diagnostic runs exactly one bounded sampler",
    )
    rec.assert_absent(
        projection_worker_body,
        "retry after release",
        "projection-worker diagnostic does not retry the original erase",
    )

    actual_checkpoint_engine_body = erasure_bodies.get("checkpoint_erasure_at_rest", "")
    rec.assert_before_in_text(
        actual_checkpoint_engine_body,
        "self.actual_checkpoint_observation_for_test(",
        "let checkpoint_result = self.wal_checkpoint_truncate_once(false);",
        "erasure source keeps the before observer ahead of the checkpoint",
    )
    rec.assert_before_in_text(
        actual_checkpoint_engine_body,
        "let checkpoint_result = self.wal_checkpoint_truncate_once(false);",
        "checkpoint_result.as_ref().ok().cloned()",
        "erasure source keeps the checkpoint ahead of the after observer result",
    )
    actual_checkpoint_observer_body = wal_bodies.get(
        "actual_checkpoint_observation_for_test", ""
    )
    rec.assert_contains(
        actual_checkpoint_observer_body,
        '"python_serial" => 0',
        "feature-built Python observer expects no cfg(test)-only runtime probes",
    )
    normal_runtime_inventory_body = runtime_bodies.get(
        "report_runtime_connection_inventory_for_test", ""
    )
    rec.assert_contains(
        texts["WAL_RUNTIME_SOURCE"],
        "respond: SyncSender<(WalAttributionRole, usize, bool)>",
        "normal actual/post-commit runtime inventory retains boolean replies",
    )
    rec.assert_contains(
        normal_runtime_inventory_body,
        "Duration::from_secs(2)",
        "normal actual/post-commit runtime inventory retains its two-second timeout",
    )
    rec.assert_absent(
        normal_runtime_inventory_body,
        "native_connection_state_for_test",
        "normal actual/post-commit runtime inventory cannot sample native state",
    )
    rec.assert_absent(
        normal_runtime_inventory_body,
        "NativeConnectionStateFact",
        "normal actual/post-commit runtime inventory cannot return native state facts",
    )
    native_runtime_inventory_body = runtime_bodies.get(
        "report_runtime_native_state_inventory_for_test", ""
    )
    rec.assert_contains(
        native_runtime_inventory_body,
        "Duration::from_millis(250)",
        "binding native-state runtime inventory has its own finite timeout",
    )
    rec.assert_contains(
        native_runtime_inventory_body,
        "NativeConnectionStateFact",
        "binding native-state runtime inventory has a separate fact reply",
    )
    native_state_inventory_body = wal_bodies.get("native_state_inventory_for_test", "")
    rec.assert_contains(
        native_state_inventory_body,
        "report_runtime_native_state_inventory_for_test",
        "binding native-state inventory alone requests runtime native facts",
    )
    actual_direct_inventory_body = wal_bodies.get(
        "actual_checkpoint_direct_inventory_for_test", ""
    )
    rec.assert_contains(
        actual_direct_inventory_body,
        "report_runtime_connection_inventory_for_test",
        "normal actual observer retains its boolean runtime inventory request",
    )
    rec.assert_absent(
        actual_direct_inventory_body,
        "report_runtime_native_state_inventory_for_test",
        "normal actual observer cannot request runtime native facts",
    )
    rec.assert_contains(
        serial_incident_body,
        "creation=writer:1,readers:8,dispatcher:1,workers:2,probes:0;complete=1",
        "installed Python serial expects no cfg(test)-only runtime probes",
    )
    binding_inventory_body = wal_bodies.get("binding_connection_inventory_for_test", "")
    rec.assert_contains(
        binding_inventory_body,
        "creation != (1, READER_POOL_SIZE, 1, worker_count, 0)",
        "installed binding inventory rejects cfg(test)-only runtime probes",
    )
    rec.assert_contains(
        serial_incident_body,
        "test_hooks._arm_actual_checkpoint_observation_for_test()",
        "installed Python serial arms the private observer immediately before erase",
    )
    rec.assert_contains(
        serial_incident_body,
        "test_hooks._drain_actual_checkpoint_observations_for_test()",
        "installed Python serial drains real-attempt records after erase",
    )
    rec.assert_before_in_text(
        serial_incident_body,
        "test_hooks._arm_actual_checkpoint_observation_for_test()",
        "nested = fresh.erase_source(",
        "installed Python observer arms immediately before its original erase",
    )
    rec.assert_absent(
        serial_incident_body,
        "_native_raw_wal_checkpoint_for_test",
        "installed Python serial has no raw TRUNCATE probe",
    )
    rec.assert_absent(
        serial_incident_body,
        "_checkpoint_at_rest_for_test",
        "installed Python serial has no extra Engine checkpoint sampler",
    )
    rec.assert_absent(
        serial_incident_body,
        "_arm_binding_native_state_observation_for_test",
        "installed Python serial never arms the binding-only native-state observer",
    )
    rec.assert_absent(
        actual_checkpoint_engine_body,
        "binding_native_state_observation_for_test",
        "real erasure checkpoint path is untouched by the binding sampler observer",
    )
    retained_rust_body = engine_bodies.get(
        "wal_attribution_retained_materialized_result_is_idle_at_checkpoint", ""
    )
    rec.assert_contains(
        retained_rust_body,
        'Err(EngineError::ErasureIncomplete { stage, .. }) if stage == "wal_checkpoint"',
        "retained Rust control accepts only the typed WAL-checkpoint refusal",
    )
    rec.assert_contains(
        retained_rust_body,
        'record.busy && record.classification == "unclassified_external"',
        "retained Rust control classifies an idle-owned BUSY checkpoint as unattributed",
    )
    rec.assert_contains(
        retained_rust_body,
        "records.iter().all(|record| record.active_roles.is_empty())",
        "retained Rust control rejects a managed active role on every attempt",
    )
    rec.assert_contains(
        retained_rust_body,
        'record.classification == "no_owned_snapshot"',
        "retained Rust control preserves the clean checkpoint outcome",
    )
    retained_python_body = py_bodies.get("run_retained_materialized", "")
    rec.assert_contains(
        retained_python_body,
        "except ErasureIncompleteError as error:",
        "retained installed-Python control accepts only a typed erasure refusal",
    )
    rec.assert_contains(
        retained_python_body,
        'error.stage == "wal_checkpoint"',
        "retained installed-Python control rejects a non-WAL refusal",
    )
    rec.assert_contains(
        retained_python_body,
        '(True, "unclassified_external", [])',
        "retained installed-Python control requires unattributed BUSY with no managed role",
    )
    rec.assert_contains(
        retained_python_body,
        '(False, "no_owned_snapshot", [])',
        "retained installed-Python control preserves clean no-owned checkpoints",
    )
    for control in (
        "wal_attribution_close_boundary_fresh_open_is_clean",
        "wal_attribution_close_boundary_read_get_is_clean",
        "wal_attribution_close_boundary_neighbors_is_clean",
    ):
        rec.assert_before_in_text(
            engine_bodies.get(control, ""),
            "raw_close_boundary_checkpoint",
            'fresh.engine.close().expect("fresh close")',
            f"{control} probes while the fresh Engine remains open",
        )


OWNER_KEY_TO_REL = {
    "ENGINE_SOURCE": "lib.rs",
    "SLICE20_FIX1_SOURCE": "unit_tests/slice20_fix1_tests.rs",
    "WAL_RUNTIME_SOURCE": "wal_runtime.rs",
    "CONNECTION_SOURCE": "connection_runtime.rs",
    "OPEN_SOURCE": "open.rs",
    "PROJECTION_WORKER_SOURCE": "projection_worker.rs",
    "PROJECTION_COMMIT_SOURCE": "projection_commit.rs",
    "READ_API_SOURCE": "read_api.rs",
    "READER_POOL_SOURCE": "reader_pool.rs",
}


def check_managed_owners(
    base_inventory: dict[str, str],
    overrides: dict[str, str],
    rec: Recorder,
) -> None:
    if overrides:
        sources = dict(base_inventory)
        for key, text in overrides.items():
            rel = OWNER_KEY_TO_REL.get(key)
            if rel is not None:
                sources[rel] = production(text)
    else:
        sources = base_inventory
    errors = owner_errors(sources)
    if not errors:
        rec.pass_("source classifies every Engine-managed SQLite open")
    else:
        rec.fail(f"source classifies every Engine-managed SQLite open ({'; '.join(errors)})")


def check_inventory_mutations(base_inventory: dict[str, str], rec: Recorder) -> None:
    try:
        body = 'fn sample() { let connection = rusqlite::Connection::open("sample.sqlite"); }\n'
        assert "Connection::open" not in production("#[test]\n" + body)
        for ordinary in (
            body,
            "// #[test]\n" + body,
            'const DECOY: &str = "#[test]";\n' + body,
        ):
            assert "Connection::open" in production(ordinary), ordinary
        rec.pass_(
            "production opener inventory excludes actual unit tests and retains ordinary opener mutants"
        )
    except AssertionError as exc:
        rec.fail(
            f"production opener inventory excludes actual unit tests and retains ordinary opener mutants ({exc})"
        )

    try:
        assert owner_errors(base_inventory) == []
        owner = "erasure_maintenance.rs"
        src = base_inventory[owner]
        assert "fn validate_policy_before_open(" in src
        for mutant in (
            src.replace(
                "rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY",
                "rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE",
                1,
            ),
            src.replace("fn validate_policy_before_open(", "fn wrong_policy_owner(", 1),
            src + '\nfn extra_policy_open() { let _ = Connection::open("extra.sqlite"); }\n',
        ):
            errors = owner_errors(base_inventory | {owner: mutant})
            assert any(
                "direct SQLite open outside sole audited factory" in err for err in errors
            ), errors
        rec.pass_(
            "persisted-policy read-only probe has exact scoped owner and rejects writable/extra opens"
        )
    except AssertionError as exc:
        rec.fail(f"persisted-policy probe census or mutation guard failed ({exc})")

    try:
        assert not owner_errors(base_inventory)
        src = base_inventory["search.rs"]
        anchor = "let corpus = Connection::open_in_memory()?;"
        assert src.count(anchor) == 1
        for replacement in (
            'let corpus = Connection::open("/tmp/property-corpus.sqlite")?;',
            "let extra = Connection::open_in_memory()?; let corpus = Connection::open_in_memory()?;",
        ):
            errors = owner_errors(
                base_inventory | {"search.rs": src.replace(anchor, replacement, 1)}
            )
            assert any(
                "direct SQLite open outside sole audited factory" in err for err in errors
            ), errors
        unrelated = (
            src + "\nfn unrelated_private_open() { let _ = Connection::open_in_memory(); }\n"
        )
        errors = owner_errors(base_inventory | {"search.rs": unrelated})
        assert any(
            "direct SQLite open outside sole audited factory" in err for err in errors
        ), errors
        rec.pass_(
            "private property corpus allowance rejects file, duplicate and unrelated opens"
        )
    except AssertionError as exc:
        rec.fail(f"private property corpus opener audit mutation ({exc})")


def run_hook_inventory(hook_contract: Path) -> bool:
    if not hook_contract.is_file():
        return False
    spec = importlib.util.spec_from_file_location(
        "_test_slice50_hook_inventory", SCRIPT_DIR / "test_slice50_hook_inventory.py"
    )
    if spec is None or spec.loader is None:
        return False
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    # Suppress PASS stdout line from hook inventory script to match original >/dev/null.
    saved = sys.stdout
    try:
        with open(os.devnull, "w", encoding="utf-8") as devnull:
            sys.stdout = devnull
            mod.main()
        return True
    except BaseException:
        return False
    finally:
        sys.stdout = saved


def sed_range_sub(
    text: str, start_re: str, end_re: str, pattern: str, repl: str
) -> str:
    start_pat = re.compile(start_re)
    end_pat = re.compile(end_re)
    sub_pat = re.compile(pattern)
    in_range = False
    out: list[str] = []
    for line in text.splitlines(keepends=True):
        if not in_range and start_pat.search(line):
            in_range = True
            out.append(sub_pat.sub(repl, line, count=1))
            continue
        if in_range:
            out.append(sub_pat.sub(repl, line, count=1))
            if end_pat.search(line):
                in_range = False
            continue
        out.append(line)
    return "".join(out)


def sed_delete_lines(text: str, *regexes: str) -> str:
    compiled = [re.compile(r) for r in regexes]
    return "".join(
        line
        for line in text.splitlines(keepends=True)
        if not any(p.search(line) for p in compiled)
    )


def sed_delete_range(text: str, start_re: str, end_re: str) -> str:
    start_pat = re.compile(start_re)
    end_pat = re.compile(end_re)
    deleting = False
    out: list[str] = []
    for line in text.splitlines(keepends=True):
        if not deleting and start_pat.search(line):
            deleting = True
            continue
        if deleting:
            if end_pat.search(line):
                deleting = False
            continue
        out.append(line)
    return "".join(out)


def run_mutations(
    ci_text: str,
    base_texts: dict[str, str],
    base_inventory: dict[str, str],
    cache: BodyCache,
    rec: Recorder,
) -> None:
    def run_workflow_mut(mutated_ci: str) -> tuple[bool, str]:
        m = Recorder(emit=False)
        check_workflow(mutated_ci, m)
        return (m.failed > 0, "\n".join(m.messages))

    def run_sources_mut(overrides: dict[str, str]) -> tuple[bool, str]:
        m = Recorder(emit=False)
        merged = base_texts | overrides
        check_sources(merged, cache, m)
        if any(k in OWNER_KEY_TO_REL for k in overrides):
            check_managed_owners(base_inventory, overrides, m)
        return (m.failed > 0, "\n".join(m.messages))

    def expect_mut(
        failed: bool,
        out: str,
        required: tuple[str, ...],
        pass_msg: str,
        fail_prefix: str,
    ) -> None:
        if failed and all(needle in out for needle in required):
            rec.pass_(pass_msg)
        else:
            rec.fail(f"{fail_prefix}: {out}")

    check_inventory_mutations(base_inventory, rec)

    # 1. managed-reader debug cfg widening
    wal = base_texts["WAL_RUNTIME_SOURCE"]
    anchor = '#[cfg(any(test, feature = "test-hooks"))]\n    #[allow(dead_code)]\n    #[doc(hidden)]\n    pub fn pause_reader_after_wal_snapshot_for_test('
    assert wal.count(anchor) == 1
    mut_wal = wal.replace(
        anchor, anchor.replace("any(test, feature", "any(test, debug_assertions, feature"), 1
    )
    expect_mut(
        *run_sources_mut({"WAL_RUNTIME_SOURCE": mut_wal}),
        ("FAIL  managed-reader hook cfg requires unit tests or explicit test-hooks",),
        "mutation rejects managed-reader cfg widened to default debug builds",
        "mutation did not reject managed-reader debug cfg widening",
    )

    # 2. wrong engine owner
    expect_mut(
        *run_sources_mut({"ENGINE_SOURCE": base_texts["ERASURE_SOURCE"]}),
        ("engine source retains the WAL-attribution tests",),
        "fixture proves ENGINE_SOURCE is independently injectable",
        "fixture did not reject the wrong engine owner",
    )

    # 3. old connection owner
    expect_mut(
        *run_sources_mut({"CONNECTION_SOURCE": base_texts["ENGINE_SOURCE"]}),
        ("connection owner centralizes Engine-managed SQLite opens",),
        "fixture rejects the old root as connection factory owner",
        "fixture did not reject the old connection owner",
    )

    # 4. missing connection factory
    expect_mut(
        *run_sources_mut(
            {
                "CONNECTION_SOURCE": base_texts["CONNECTION_SOURCE"].replace(
                    "fn open_managed_connection(", "fn removed_managed_connection("
                )
            }
        ),
        ("connection owner centralizes Engine-managed SQLite opens",),
        "fixture rejects a missing audited connection factory",
        "fixture did not reject a missing connection factory",
    )

    # 5. extra direct SQLite open in connection owner
    expect_mut(
        *run_sources_mut(
            {
                "CONNECTION_SOURCE": base_texts["CONNECTION_SOURCE"]
                + '\nfn unaudited_open() { let _ = Connection::open("/tmp/unaudited"); }\n'
            }
        ),
        ("direct SQLite opens; expected the one audited factory",),
        "fixture rejects an extra direct SQLite open in the connection owner",
        "fixture did not reject an extra direct SQLite open",
    )

    # 6. wrong writer role with old-root decoy
    open_src = base_texts["OPEN_SOURCE"]
    assert open_src.count("ManagedConnectionCategory::Writer") == 1
    wrong_open = open_src.replace(
        "ManagedConnectionCategory::Writer", "ManagedConnectionCategory::ReaderWorker", 1
    )
    root_src = base_texts["ENGINE_SOURCE"]
    assert "mod tests {" in root_src
    root_decoy = root_src.replace(
        "mod tests {",
        'const OLD_CATEGORY_TOKEN: &str = "ManagedConnectionCategory";\nmod tests {',
        1,
    )
    expect_mut(
        *run_sources_mut({"OPEN_SOURCE": wrong_open, "ENGINE_SOURCE": root_decoy}),
        (
            "managed call inventory differs",
            "('open.rs', 'open_managed_connection', 'Writer')",
        ),
        "mutation rejects a wrong writer category despite an old-root category decoy",
        "mutation missed a wrong writer category with old-root decoy",
    )

    # 7. wrong category owner
    expect_mut(
        *run_sources_mut(
            {
                "READER_POOL_SOURCE": base_texts["READER_POOL_SOURCE"]
                + "\nfn wrong_owner_open(path: &str, registry: &ManagedConnectionRegistry) { let _ = open_managed_connection(path, ManagedConnectionCategory::Writer, registry); }\n"
            }
        ),
        (
            "managed call inventory differs",
            "('reader_pool.rs', 'open_managed_connection', 'Writer')",
        ),
        "mutation rejects a managed writer open in the wrong production owner",
        "mutation missed a managed writer open in the wrong owner",
    )

    # 8. missing category registration
    expect_mut(
        *run_sources_mut(
            {
                "CONNECTION_SOURCE": sed_delete_lines(
                    base_texts["CONNECTION_SOURCE"],
                    r"managed_connections\.record_open\(category\);",
                )
            }
        ),
        ("managed factory lacks typed category registration before SQLite open",),
        "mutation rejects a managed factory that omits category registration",
        "mutation missed missing category registration",
    )

    # 9. wrong runtime forward
    conn_src = base_texts["CONNECTION_SOURCE"]
    assert conn_src.count("        category,\n") == 1
    expect_mut(
        *run_sources_mut(
            {
                "CONNECTION_SOURCE": conn_src.replace(
                    "        category,\n", "        ManagedConnectionCategory::ReaderWorker,\n", 1
                )
            }
        ),
        ("runtime opener does not forward typed category to managed factory",),
        "mutation rejects a runtime opener that discards its typed category",
        "mutation missed a discarded runtime category",
    )

    # 10. direct worker open
    expect_mut(
        *run_sources_mut(
            {
                "PROJECTION_WORKER_SOURCE": base_texts["PROJECTION_WORKER_SOURCE"]
                + '\nfn bypass_managed_factory() { let _ = Connection::open("/tmp/bypass"); }\n'
            }
        ),
        ("direct SQLite open outside sole audited factory", "projection_worker.rs"),
        "mutation rejects a direct SQLite open in a moved production owner",
        "mutation missed a direct SQLite open in the projection worker",
    )

    # 11-12. projection worker Connection variants
    for constructor in (
        'open_with_flags("/tmp/bypass", rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE)',
        "open_in_memory()",
    ):
        expect_mut(
            *run_sources_mut(
                {
                    "PROJECTION_WORKER_SOURCE": base_texts["PROJECTION_WORKER_SOURCE"]
                    + f"\nfn bypass_managed_factory() {{ let _ = Connection::{constructor}; }}\n"
                }
            ),
            ("direct SQLite open outside sole audited factory", "'projection_worker.rs'"),
            f"mutation rejects projection-worker Connection::{constructor}",
            f"mutation missed projection-worker Connection::{constructor}",
        )

    # 13. wrong schema probe
    orig_probe = "read_only_sqlite_uri(path),\n        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY"
    assert open_src.count(orig_probe) == 1
    expect_mut(
        *run_sources_mut(
            {
                "OPEN_SOURCE": open_src.replace(
                    orig_probe, orig_probe.replace("READ_ONLY", "READ_WRITE"), 1
                )
            }
        ),
        (
            "direct SQLite open outside sole audited factory",
            "('open.rs', 'read_effective_schema_version', 'open_with_flags'",
        ),
        "mutation rejects changing the exact read-only open schema probe",
        "mutation missed a writable schema probe",
    )

    # 14. ungated test module
    orig_mod = "#[cfg(test)]\nmod unit_tests;"
    assert root_src.count(orig_mod) == 1
    s20_src = base_texts["SLICE20_FIX1_SOURCE"]
    assert "#[test]" in s20_src
    expect_mut(
        *run_sources_mut(
            {
                "ENGINE_SOURCE": root_src.replace(orig_mod, "mod unit_tests;", 1),
                "SLICE20_FIX1_SOURCE": s20_src.replace("#[test]", ""),
            }
        ),
        (
            "direct SQLite open outside sole audited factory",
            "unit_tests/slice20_fix1_tests.rs",
        ),
        "mutation rejects external test openers after module and function test gates are removed",
        "mutation missed an ungated external test module",
    )

    # 15. root open after test module
    expect_mut(
        *run_sources_mut(
            {
                "ENGINE_SOURCE": root_src
                + "\nfn appended_bypass() { let _ = Connection::open_in_memory(); }\n"
            }
        ),
        (
            "direct SQLite open outside sole audited factory",
            "('lib.rs', 'appended_bypass', 'open_in_memory'",
        ),
        "mutation scans production declarations after a cfg(test) module",
        "mutation missed a root open after its test module",
    )

    # 16. missing erasure owner
    erasure_src = base_texts["ERASURE_SOURCE"]
    expect_mut(
        *run_sources_mut(
            {
                "ERASURE_SOURCE": erasure_src.replace(
                    "fn complete_erasure_at_rest(", "fn completion_owner_removed("
                )
            }
        ),
        ("erasure source owns complete_erasure_at_rest",),
        "fixture proves ERASURE_SOURCE rejects a missing completion owner",
        "fixture did not reject the missing erasure owner",
    )

    # 17. swapped erasure observer/checkpoint order
    owner_idx = erasure_src.index("    fn checkpoint_erasure_at_rest(")
    cp_idx = erasure_src.index(
        "            let checkpoint_result = self.wal_checkpoint_truncate_once(false);",
        owner_idx,
    )
    obs_idx = erasure_src.rfind(
        '            #[cfg(any(test, feature = "test-hooks"))]', owner_idx, cp_idx
    )
    obs_end = erasure_src.index("            );\n", obs_idx) + len("            );\n")
    cp_end = erasure_src.index("\n", cp_idx) + 1
    swapped_erasure = (
        erasure_src[:obs_idx]
        + erasure_src[obs_end:cp_end]
        + erasure_src[obs_idx:obs_end]
        + erasure_src[cp_end:]
    )
    expect_mut(
        *run_sources_mut({"ERASURE_SOURCE": swapped_erasure}),
        ("erasure source keeps the before observer ahead of the checkpoint",),
        "fixture proves ERASURE_SOURCE ordering is independently injectable",
        "fixture did not reject swapped erasure observer/checkpoint ordering",
    )

    # 18. binding workflow probes
    mut_ci = "".join(
        line.replace("workers:2,probes:0", "workers:2,probes:2", 1)
        if "python_binding_direct_inventory=" in line
        else line
        for line in ci_text.splitlines(keepends=True)
    )
    expect_mut(
        *run_workflow_mut(mut_ci),
        ("installed binding expects no cfg(test)-only runtime probes",),
        "mutation proves installed-binding workflow probe count is load-bearing",
        "mutation did not fail installed-binding workflow probe count",
    )

    # 19. binding engine probes
    expect_mut(
        *run_sources_mut(
            {
                "WAL_RUNTIME_SOURCE": sed_range_sub(
                    wal,
                    r"pub fn binding_connection_inventory_for_test",
                    r"^    pub fn ",
                    r"worker_count, 0",
                    "worker_count, 2",
                )
            }
        ),
        ("installed binding inventory rejects cfg(test)-only runtime probes",),
        "mutation proves installed-binding engine probe count is load-bearing",
        "mutation did not fail installed-binding engine probe count",
    )

    # 20. retained Rust classification
    expect_mut(
        *run_sources_mut(
            {
                "ENGINE_SOURCE": sed_range_sub(
                    root_src,
                    r"fn wal_attribution_retained_materialized_result_is_idle_at_checkpoint",
                    r"^    fn ",
                    r"unclassified_external",
                    "retained-classification-removed",
                )
            }
        ),
        (
            "retained Rust control classifies an idle-owned BUSY checkpoint as unattributed",
        ),
        "mutation proves retained Rust unattributed outcome is load-bearing",
        "mutation did not fail retained Rust unattributed outcome",
    )

    # 21. retained Python classification
    expect_mut(
        *run_sources_mut(
            {
                "PY_CONTROL": sed_range_sub(
                    base_texts["PY_CONTROL"],
                    r"^def run_retained_materialized",
                    r"^def ",
                    r"unclassified_external",
                    "retained-classification-removed",
                )
            }
        ),
        (
            "retained installed-Python control requires unattributed BUSY with no managed role",
        ),
        "mutation proves retained installed-Python unattributed outcome is load-bearing",
        "mutation did not fail retained installed-Python unattributed outcome",
    )

    # 22-26. managed-reader artifact markers
    for marker in (
        "managed_reader_completion_ack reader_autocommit=1 collector_roles=idle",
        "managed_reader_native_state_inventory=state_inventory=complete reason=complete",
        "managed_reader_sampler_native_state control=binding_sampler phase=before",
        "managed_reader_sampler_native_state control=binding_sampler phase=after",
        "managed_reader_sampler_terminal outcome=",
    ):
        expect_mut(
            *run_workflow_mut(ci_text.replace(marker, "managed-marker-removed")),
            (f"missing: {marker}",),
            f"mutation proves managed-reader artifact marker is load-bearing: {marker}",
            f"mutation did not fail managed-reader artifact marker: {marker}",
        )

    # 27. managed-reader single-erase guard
    expect_mut(
        *run_sources_mut(
            {
                "ENGINE_SOURCE": root_src.replace(
                    "let samples = opened",
                    'let _second = opened.engine.erase_source("slice65-owned-reader");\n        let samples = opened',
                )
            }
        ),
        ("managed-reader diagnostic must retain exactly one original erase; found 2",),
        "mutation proves managed-reader single-erase guard is load-bearing",
        "mutation did not fail managed-reader single-erase guard",
    )

    # 28. managed-reader no-retry guard
    expect_mut(
        *run_sources_mut(
            {
                "ENGINE_SOURCE": root_src.replace(
                    "let samples = opened",
                    "// retry after release\n        let samples = opened",
                )
            }
        ),
        (
            "managed-reader diagnostic does not retry the original erase (unexpected: retry after release)",
        ),
        "mutation proves managed-reader no-retry guard is load-bearing",
        "mutation did not fail managed-reader no-retry guard",
    )

    # 29-34. projection-worker artifact markers
    for marker in (
        "projection_worker_original_erase=typed_erasure_incomplete owned_busy_attempts=5",
        "projection_worker_completion_ack worker_autocommit=1 collector_roles=idle",
        "projection_worker_native_state_inventory=state_inventory=complete reason=complete",
        "projection_worker_sampler_native_state control=binding_sampler phase=before",
        "projection_worker_sampler_native_state control=binding_sampler phase=after",
        "projection_worker_sampler_terminal outcome=",
    ):
        expect_mut(
            *run_workflow_mut(ci_text.replace(marker, "projection-marker-removed")),
            (f"missing: {marker}",),
            f"mutation proves projection-worker artifact marker is load-bearing: {marker}",
            f"mutation did not fail projection-worker artifact marker: {marker}",
        )

    # 35. projection-worker selector
    expect_mut(
        *run_workflow_mut(
            ci_text.replace(
                "tests::wal_attribution_projection_worker_typed_refusal_then_post_release_sampler_is_recorded",
                "tests::projection-worker-selector-removed",
            )
        ),
        (
            "job selects the truthful full projection-worker lib-test path (missing: tests::wal_attribution_projection_worker_typed_refusal_then_post_release_sampler_is_recorded)",
        ),
        "mutation proves projection-worker exact selector is load-bearing",
        "mutation did not fail projection-worker selector assertion",
    )

    # 36. projection-worker zero-test guard
    expect_mut(
        *run_workflow_mut(
            ci_text.replace(
                "projection-worker attribution command selected zero tests",
                "projection-worker-zero-test-guard-removed",
            )
        ),
        (
            "job rejects a zero-test projection-worker invocation (missing: projection-worker attribution command selected zero tests)",
        ),
        "mutation proves projection-worker zero-test guard is load-bearing",
        "mutation did not fail projection-worker zero-test guard",
    )

    # 37. projection-worker single-erase guard
    expect_mut(
        *run_sources_mut(
            {
                "ENGINE_SOURCE": root_src.replace(
                    "let samples = opened",
                    'let _second = opened.engine.complete_erasure_at_rest("slice65-projection-checkpoint");\n        let samples = opened',
                )
            }
        ),
        (
            "projection-worker diagnostic must retain exactly one original erase; found 2",
        ),
        "mutation proves projection-worker single-erase guard is load-bearing",
        "mutation did not fail projection-worker single-erase guard",
    )

    # 38. projection-worker no-retry guard
    expect_mut(
        *run_sources_mut(
            {
                "ENGINE_SOURCE": root_src.replace(
                    "let samples = opened",
                    "// retry after release\n        let samples = opened",
                )
            }
        ),
        (
            "projection-worker diagnostic does not retry the original erase (unexpected: retry after release)",
        ),
        "mutation proves projection-worker no-retry guard is load-bearing",
        "mutation did not fail projection-worker no-retry guard",
    )

    # 39. missing attribution job
    expect_mut(
        *run_workflow_mut(
            sed_delete_range(ci_text, r"^  windows-wal-attribution:", r"^  native-artifact-runtime-validation:")
        ),
        ("ci.yml has no windows-wal-attribution job",),
        "mutation proves attribution job assertion is load-bearing",
        "mutation did not fail attribution job assertion",
    )

    # 40. execution guard
    expect_mut(
        *run_workflow_mut(
            sed_delete_lines(
                ci_text,
                r'Select-String -Path \$managedReaderLog -SimpleMatch "running 1 test" -Quiet',
                r"managed-reader attribution command selected zero tests",
            )
        ),
        (
            'job checks managed-reader output for an executed test (missing: Select-String -Path $managedReaderLog -SimpleMatch "running 1 test" -Quiet)',
        ),
        "mutation proves zero-test execution guard is load-bearing",
        "mutation did not fail zero-test execution guard",
    )

    # 41-48. simple line-deletion workflow mutations
    for regex, expected, pass_msg, fail_msg in (
        (
            r"tests::wal_attribution_reader_handoff_is_idle_before_materialized_reply",
            "job selects the exact reader-handoff control (missing: tests::wal_attribution_reader_handoff_is_idle_before_materialized_reply)",
            "mutation proves reader-handoff selector assertion is load-bearing",
            "mutation did not fail reader-handoff selector assertion",
        ),
        (
            r"reader-handoff attribution command selected zero tests",
            "job rejects a zero-test reader-handoff invocation (missing: reader-handoff attribution command selected zero tests)",
            "mutation proves reader-handoff zero-test guard assertion is load-bearing",
            "mutation did not fail reader-handoff zero-test guard assertion",
        ),
        (
            r"slice65_wal reader_handoff_idle_before_reply=passed",
            "job requires the reader-handoff artifact marker (missing: slice65_wal reader_handoff_idle_before_reply=passed)",
            "mutation proves reader-handoff artifact assertion is load-bearing",
            "mutation did not fail reader-handoff artifact assertion",
        ),
        (
            r"tests::wal_attribution_post_commit_acknowledges_and_records_raw_checkpoint_diagnostic",
            "job selects the exact post-commit diagnostic control (missing: tests::wal_attribution_post_commit_acknowledges_and_records_raw_checkpoint_diagnostic)",
            "mutation proves post-commit selector assertion is load-bearing",
            "mutation did not fail post-commit selector assertion",
        ),
        (
            r"post-commit diagnostic command selected zero tests",
            "job rejects a zero-test post-commit diagnostic invocation (missing: post-commit diagnostic command selected zero tests)",
            "mutation proves post-commit zero-test guard assertion is load-bearing",
            "mutation did not fail post-commit zero-test guard assertion",
        ),
        (
            r"slice65_wal post_commit_ack direct_inventory=",
            "job requires direct post-commit transaction facts (missing: slice65_wal post_commit_ack direct_inventory=)",
            "mutation proves post-commit artifact assertion is load-bearing",
            "mutation did not fail post-commit artifact assertion",
        ),
        (
            r"tests::wal_attribution_actual_checkpoint_observation_retains_real_attempt_facts",
            "job selects the exact direct-Rust actual-checkpoint control (missing: tests::wal_attribution_actual_checkpoint_observation_retains_real_attempt_facts)",
            "mutation proves actual-checkpoint selector assertion is load-bearing",
            "mutation did not fail actual-checkpoint selector assertion",
        ),
        (
            r"actual-checkpoint observation selected zero tests",
            "job rejects a zero-test direct-Rust actual-checkpoint invocation (missing: actual-checkpoint observation selected zero tests)",
            "mutation proves actual-checkpoint zero-test guard is load-bearing",
            "mutation did not fail actual-checkpoint zero-test guard",
        ),
        (
            r"slice65_wal actual_checkpoint control=direct_rust phase=before",
            "job retains direct-Rust pre-attempt facts (missing: slice65_wal actual_checkpoint control=direct_rust phase=before)",
            "mutation proves actual-checkpoint artifact assertion is load-bearing",
            "mutation did not fail actual-checkpoint artifact assertion",
        ),
    ):
        expect_mut(
            *run_workflow_mut(sed_delete_lines(ci_text, regex)),
            (expected,),
            pass_msg,
            fail_msg,
        )

    # 49-53. source mutations (raw probe, RuntimeProbe, lifecycle, old-root decoys)
    expect_mut(
        *run_sources_mut(
            {
                "ENGINE_SOURCE": root_src.replace(
                    "let observed = fresh.engine.erase_source(",
                    "let _raw_probe = incident_ladder_raw_checkpoint;\n        let observed = fresh.engine.erase_source(",
                )
            }
        ),
        (
            "direct-Rust actual-checkpoint control has no raw TRUNCATE probe (unexpected: incident_ladder_raw_checkpoint)",
        ),
        "mutation proves raw-probe exclusion is load-bearing",
        "mutation did not fail raw-probe exclusion",
    )
    expect_mut(
        *run_sources_mut(
            {
                "ENGINE_SOURCE": root_src.replace(
                    "let observed = fresh.engine.erase_source(",
                    "let _runtime_probe = RuntimeProbeConnection;\n        let observed = fresh.engine.erase_source(",
                )
            }
        ),
        (
            "direct-Rust actual-checkpoint control has no RuntimeProbe (unexpected: RuntimeProbe)",
        ),
        "mutation proves RuntimeProbe exclusion is load-bearing",
        "mutation did not fail RuntimeProbe exclusion",
    )
    expect_mut(
        *run_sources_mut(
            {
                "WAL_RUNTIME_SOURCE": wal.replace(
                    "RuntimeProbeRegistration", "ProbeLifecycleRegistrationRemoved"
                )
            }
        ),
        ("source retains RuntimeProbeRegistration (missing: RuntimeProbeRegistration)",),
        "mutation proves runtime-probe lifecycle assertion is load-bearing",
        "mutation did not fail runtime-probe lifecycle assertion",
    )
    expect_mut(
        *run_sources_mut(
            {
                "ENGINE_SOURCE": root_src + "\nstruct RuntimeConnectionInventoryRequest;\n",
                "WAL_RUNTIME_SOURCE": wal.replace(
                    "pub(crate) struct RuntimeConnectionInventoryRequest",
                    "pub(crate) struct RemovedRuntimeConnectionInventoryRequest",
                ),
            }
        ),
        (
            "WAL runtime owns both distinct inventory request carriers (missing: pub(crate) struct RuntimeConnectionInventoryRequest)",
        ),
        "mutation proves old-root decoy cannot replace the WAL inventory owner",
        "mutation accepted missing WAL inventory owner with old-root decoy",
    )
    expect_mut(
        *run_sources_mut(
            {
                "ENGINE_SOURCE": root_src
                + "\nfn report_runtime_connection_inventory_for_test() {}\n",
                "PROJECTION_WORKER_SOURCE": base_texts["PROJECTION_WORKER_SOURCE"].replace(
                    "fn report_runtime_connection_inventory_for_test(",
                    "fn removed_runtime_connection_inventory_for_test(",
                ),
            }
        ),
        (
            "projection worker owns both connection-thread inventory reply arms (missing: fn report_runtime_connection_inventory_for_test(",
        ),
        "mutation proves old-root decoy cannot replace the projection worker inventory arm",
        "mutation accepted missing projection worker inventory arm with old-root decoy",
    )

    # 54-65. remaining workflow & ordering mutations
    for mut_ci_val, expected, pass_msg, fail_msg in (
        (
            sed_delete_lines(ci_text, r"current_wheel_sha256="),
            "job records current wheel digest (missing: current_wheel_sha256=)",
            "mutation proves current-wheel identity assertion is load-bearing",
            "mutation did not fail current-wheel identity assertion",
        ),
        (
            sed_delete_lines(ci_text, r"current_wheel_path="),
            "job records the resolved current wheel path (missing: current_wheel_path=)",
            "mutation proves current-wheel resolved-path assertion is load-bearing",
            "mutation did not fail current-wheel resolved-path assertion",
        ),
        (
            ci_text.replace("${{ github.workspace }}/dist-slice65-test", "dist-slice65-test"),
            "job builds the disposable wheel at an explicit workspace-absolute path (missing: args: --release --out ${{ github.workspace }}/dist-slice65-test -i python3.11 --features pyo3/extension-module,test-hooks)",
            "mutation proves workspace-absolute wheel build path is load-bearing",
            "mutation did not fail workspace-absolute wheel build path assertion",
        ),
        (
            sed_delete_lines(
                ci_text, r'\$currentWheelDir = Join-Path \$env:GITHUB_WORKSPACE "dist-slice65-test"'
            ),
            'job derives the current wheel directory from the workspace (missing: $currentWheelDir = Join-Path $env:GITHUB_WORKSPACE "dist-slice65-test")',
            "mutation proves workspace-derived wheel directory is load-bearing",
            "mutation did not fail workspace-derived wheel directory assertion",
        ),
        (
            ci_text.replace(
                "Get-ChildItem -LiteralPath $currentWheelDir",
                "Get-ChildItem -Path $currentWheelDir",
            ),
            'job discovers the disposable current wheel only beneath the resolved workspace directory (missing: $currentWheelCandidates = @(Get-ChildItem -LiteralPath $currentWheelDir -Filter "*.whl" -File))',
            "mutation proves literal current-wheel lookup is load-bearing",
            "mutation did not fail literal current-wheel lookup assertion",
        ),
        (
            sed_delete_lines(ci_text, r"OBSERVED_EXPECTED_ERASURE_INCOMPLETE"),
            "job emits the typed released failure observation (missing: OBSERVED_EXPECTED_ERASURE_INCOMPLETE)",
            "mutation proves typed released baseline observation is load-bearing",
            "mutation did not fail typed released baseline observation assertion",
        ),
        (
            sed_delete_lines(ci_text, r"OBSERVED_CLEAN_SERIAL_COMPLETION"),
            "job emits the clean released completion observation (missing: OBSERVED_CLEAN_SERIAL_COMPLETION)",
            "mutation proves clean released baseline observation is load-bearing",
            "mutation did not fail clean released baseline observation assertion",
        ),
        (
            sed_delete_lines(ci_text, r"\$releasedSerialExit -eq 66"),
            "job accepts only the clean baseline observation exit (missing: $releasedSerialExit -eq 66)",
            "mutation proves clean baseline exit pairing is load-bearing",
            "mutation did not fail clean baseline exit-pair assertion",
        ),
        (
            sed_delete_lines(
                ci_text,
                r"\$artifact -SimpleMatch .*python_binding_completion_ack reader_autocommit=1 collector=idle",
            ),
            "job requires the binding completion acknowledgement in the retained artifact (missing: $artifact -SimpleMatch 'slice65_wal python_binding_completion_ack reader_autocommit=1 collector=idle')",
            "mutation proves retained artifact binding-completion assertion is load-bearing",
            "mutation did not fail retained artifact binding-completion assertion",
        ),
    ):
        expect_mut(*run_workflow_mut(mut_ci_val), (expected,), pass_msg, fail_msg)

    expect_mut(
        *run_sources_mut(
            {"ENGINE_SOURCE": sed_delete_lines(root_src, r"fresh_writer_connection_open=")}
        ),
        ("source records the live fresh writer connection fact (missing: fresh_writer_connection_open=)",),
        "mutation proves live fresh writer fact is load-bearing",
        "mutation did not fail live fresh writer fact assertion",
    )

    for mut_ci_val, expected, pass_msg, fail_msg in (
        (
            sed_delete_lines(ci_text, r"--control binding --wheel-version"),
            "installed serial control runs before the binding diagnostic (expected --control serial before --control binding)",
            "mutation proves installed serial-to-binding ordering is load-bearing",
            "mutation did not fail installed serial-to-binding ordering assertion",
        ),
        (
            sed_delete_lines(ci_text, r"--control retained --wheel-version"),
            "installed binding diagnostic runs before retained-result control (expected --control binding before --control retained)",
            "mutation proves installed binding-to-retained ordering is load-bearing",
            "mutation did not fail installed binding-to-retained ordering assertion",
        ),
        (
            ci_text.replace(
                "workers:1(auto=1,txn=none,busy=0,received=1)",
                "workers:1(native-state-role-removed)",
            ),
            "job requires every managed role to be direct-native idle (missing: workers:1(auto=1,txn=none,busy=0,received=1))",
            "mutation proves native-state role fact is load-bearing",
            "mutation did not fail native-state role fact assertion",
        ),
        (
            sed_delete_lines(
                ci_text, r"python_binding_native_state control=binding_sampler phase=before"
            ),
            "job requires binding sampler native state before each checkpoint (missing: python_binding_native_state control=binding_sampler phase=before)",
            "mutation proves native-state before marker is load-bearing",
            "mutation did not fail native-state before marker assertion",
        ),
    ):
        expect_mut(*run_workflow_mut(mut_ci_val), (expected,), pass_msg, fail_msg)

    expect_mut(
        *run_sources_mut(
            {
                "PY_CONTROL": base_texts["PY_CONTROL"].replace(
                    "test_hooks._arm_actual_checkpoint_observation_for_test()",
                    "test_hooks._arm_binding_native_state_observation_for_test()\n                test_hooks._arm_actual_checkpoint_observation_for_test()",
                )
            }
        ),
        (
            "installed Python serial never arms the binding-only native-state observer (unexpected: _arm_binding_native_state_observation_for_test)",
        ),
        "mutation proves normal-serial exclusion is load-bearing",
        "mutation did not fail normal-serial exclusion assertion",
    )
    expect_mut(
        *run_sources_mut(
            {
                "WAL_RUNTIME_SOURCE": wal.replace(
                    "let runtime = self.projection_runtime.report_runtime_connection_inventory_for_test();",
                    "let runtime = self.projection_runtime.report_runtime_native_state_inventory_for_test();",
                )
            }
        ),
        (
            "normal actual observer cannot request runtime native facts (unexpected: report_runtime_native_state_inventory_for_test)",
        ),
        "mutation proves normal actual observer cannot reach native state",
        "mutation did not fail normal actual/native-state isolation",
    )
    expect_mut(
        *run_sources_mut(
            {
                "RUNTIME_SOURCE": base_texts["RUNTIME_SOURCE"].replace(
                    "recv_timeout(Duration::from_secs(2))",
                    "recv_timeout(Duration::from_millis(250))",
                )
            }
        ),
        (
            "normal actual/post-commit runtime inventory retains its two-second timeout (missing: Duration::from_secs(2))",
        ),
        "mutation proves normal runtime timeout is load-bearing",
        "mutation did not fail normal runtime timeout assertion",
    )

    for selector, guard in (
        ("direct", "close-boundary direct checkpoint control selected zero tests"),
        ("fresh-open", "close-boundary fresh-open control selected zero tests"),
        ("read-get", "close-boundary read-get control selected zero tests"),
        ("neighbors", "close-boundary neighbors control selected zero tests"),
    ):
        expect_mut(
            *run_workflow_mut(sed_delete_lines(ci_text, re.escape(guard))),
            (f"job rejects zero selected {selector} close-boundary tests",),
            f"mutation proves {selector} close-boundary zero-test guard is load-bearing",
            f"mutation did not fail {selector} close-boundary zero-test guard",
        )


def main() -> int:
    env = os.environ
    ci_path = Path(env.get("CI_YML", REPO_ROOT / ".github/workflows/ci.yml"))
    hook_contract = Path(
        env.get("HOOK_CONTRACT", REPO_ROOT / "scripts/release/smoke/python-test-hooks-v1.json")
    )
    engine_src_dir = REPO_ROOT / "src/rust/crates/fathomdb-engine/src"
    path_map = {
        "SOURCE_TEST": Path(
            env.get(
                "SOURCE_TEST",
                REPO_ROOT / "src/rust/crates/fathomdb-engine/tests/erasure_completeness.rs",
            )
        ),
        "ENGINE_SOURCE": Path(env.get("ENGINE_SOURCE", engine_src_dir / "lib.rs")),
        "SLICE20_FIX1_SOURCE": Path(
            env.get("SLICE20_FIX1_SOURCE", engine_src_dir / "unit_tests/slice20_fix1_tests.rs")
        ),
        "WAL_RUNTIME_SOURCE": Path(
            env.get("WAL_RUNTIME_SOURCE", engine_src_dir / "wal_runtime.rs")
        ),
        "CONNECTION_SOURCE": Path(
            env.get("CONNECTION_SOURCE", engine_src_dir / "connection_runtime.rs")
        ),
        "OPEN_SOURCE": Path(env.get("OPEN_SOURCE", engine_src_dir / "open.rs")),
        "PROJECTION_COMMIT_SOURCE": Path(
            env.get("PROJECTION_COMMIT_SOURCE", engine_src_dir / "projection_commit.rs")
        ),
        "READ_API_SOURCE": Path(env.get("READ_API_SOURCE", engine_src_dir / "read_api.rs")),
        "WAL_ATTRIBUTION_SOURCE": Path(
            env.get("WAL_ATTRIBUTION_SOURCE", engine_src_dir / "wal_attribution.rs")
        ),
        "READER_POOL_SOURCE": Path(
            env.get("READER_POOL_SOURCE", engine_src_dir / "reader_pool.rs")
        ),
        "RUNTIME_SOURCE": Path(
            env.get("RUNTIME_SOURCE", engine_src_dir / "projection_runtime.rs")
        ),
        "PROJECTION_WORKER_SOURCE": Path(
            env.get("PROJECTION_WORKER_SOURCE", engine_src_dir / "projection_worker.rs")
        ),
        "ERASURE_SOURCE": Path(env.get("ERASURE_SOURCE", engine_src_dir / "erasure.rs")),
        "PY_SOURCE": Path(
            env.get("PY_SOURCE", REPO_ROOT / "src/rust/crates/fathomdb-py/src/lib.rs")
        ),
        "PY_ENGINE_SOURCE": Path(
            env.get("PY_ENGINE_SOURCE", REPO_ROOT / "src/rust/crates/fathomdb-py/src/engine.rs")
        ),
        "PY_TEST_SUPPORT_SOURCE": Path(
            env.get(
                "PY_TEST_SUPPORT_SOURCE",
                REPO_ROOT / "src/rust/crates/fathomdb-py/src/test_support.rs",
            )
        ),
        "PY_CONTROL": Path(
            env.get(
                "PY_CONTROL",
                REPO_ROOT / "src/python/tests/test_slice65_wal_attribution_installed.py",
            )
        ),
        "ENGINE_CARGO_TOML": REPO_ROOT / "src/rust/crates/fathomdb-engine/Cargo.toml",
    }

    ci_text = ci_path.read_text(encoding="utf-8")
    base_texts = {k: p.read_text(encoding="utf-8") for k, p in path_map.items()}
    base_inventory = source_inventory(
        engine_src_dir,
        overrides={
            OWNER_KEY_TO_REL[k]: path_map[k]
            for k in OWNER_KEY_TO_REL
            if k in env
        },
    )

    rec = Recorder(emit=True)
    cache = BodyCache()
    check_workflow(ci_text, rec)
    if run_hook_inventory(hook_contract):
        rec.pass_("installed-wheel hook contract is complete")
    else:
        rec.fail("installed-wheel hook contract is complete")
    check_sources(base_texts, cache, rec)
    check_managed_owners(base_inventory, {}, rec)

    if env.get("WINDOWS_WAL_ATTRIBUTION_FIXTURE", "0") != "1":
        run_mutations(ci_text, base_texts, base_inventory, cache, rec)

    print(f"{rec.passed} passed, {rec.failed} failed")
    return 0 if rec.failed == 0 else 1


if __name__ == "__main__":
    raise SystemExit(main())
