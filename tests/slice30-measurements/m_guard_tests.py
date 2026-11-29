"""Explicit live control: real controller/nested child failure retains actual shared time."""

import json
import os
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

from m_guard import guard


class GuardianAccountingTests(unittest.TestCase):
    """The guardian remains outside the killed controller's owned boundary."""

    def test_controller_death_recovers_active_cell_and_keeps_block(self):
        task = Path(os.environ["S30_TASK"])
        with tempfile.TemporaryDirectory(
            prefix="m-guardian-", dir=task / "tmp"
        ) as temporary:
            allocation = Path(temporary)
            ledger = allocation / "g-budget.json"
            ledger.write_text(
                json.dumps(
                    {
                        "schema": "slice30-gd-budget/v1",
                        "used_ns": 123,
                        "inflight": None,
                        "cell_used_ns": {},
                    }
                )
            )
            controller = """
import json,os,pathlib,signal,subprocess,sys,time
p=pathlib.Path(sys.argv[1]); b=json.loads(p.read_text())
b['inflight']={'cell':'M-source-interrupted','started_monotonic_ns':time.monotonic_ns()}
p.write_text(json.dumps(b))
child=subprocess.Popen([sys.executable,'-c','import time; time.sleep(60)'],start_new_session=True)
time.sleep(.1)
os.kill(os.getpid(),signal.SIGTERM)
"""
            profile = {
                "schema": "slice30-m-budget/v1",
                "status": "APPROVED",
                "ledger": str(ledger),
                "whole_cell_ns": 900 * 10**9,
                "total_shared_ns": 60 * 10**9,
                "total_shared_retained_bytes": 1024**3,
            }
            result = guard(
                [sys.executable, "-c", controller, str(ledger)],
                allocation=allocation,
                profile=profile,
                root=allocation / "results",
                task=task,
            )
            self.assertFalse(result["cleanup_uncertain"])
            self.assertTrue(result["boundary"]["removed_exact_empty_boundary"])
            final = json.loads(ledger.read_text())
            self.assertGreater(
                final["cell_used_ns"].get("M-source-interrupted", 0),
                0,
                "active cell time was misclassified or lost after controller death",
            )
            self.assertEqual(final["inflight"]["status"], "guardian_stopped")
            self.assertEqual(
                final["used_ns"] - 123,
                final["cell_used_ns"]["M-source-interrupted"]
                + final["common_used_ns"]["M"],
            )
            self.assertIsNone(final["m_guardian"])

    def test_other_work_reservation_blocks_actual_controller_start(self):
        task = Path(os.environ["S30_TASK"])
        with tempfile.TemporaryDirectory(
            prefix="m-reserved-", dir=task / "tmp"
        ) as temporary:
            allocation = Path(temporary)
            ledger = allocation / "g-budget.json"
            ledger.write_text(
                json.dumps(
                    {
                        "schema": "slice30-gd-budget/v1",
                        "used_ns": 1,
                        "inflight": None,
                        "cell_used_ns": {},
                    }
                )
            )
            marker = allocation / "started"
            profile = {
                "schema": "slice30-m-budget/v1",
                "status": "APPROVED",
                "ledger": str(ledger),
                "whole_cell_ns": 900 * 10**9,
                "total_shared_ns": 60 * 10**9,
                "total_shared_retained_bytes": 1024**3,
                "reserved_other_work_ns": 60 * 10**9,
                "reserved_other_work_bytes": 0,
            }
            child = (
                f"import pathlib;pathlib.Path({str(marker)!r}).write_text('started')"
            )
            with self.assertRaisesRegex(RuntimeError, "reserve"):
                guard(
                    [sys.executable, "-c", child],
                    allocation=allocation,
                    profile=profile,
                    root=allocation / "results",
                    task=task,
                )
            self.assertFalse(marker.exists())

    def test_successful_controller_with_live_detached_work_is_incomplete(self):
        task = Path(os.environ["S30_TASK"])
        with tempfile.TemporaryDirectory(
            prefix="m-survivor-", dir=task / "tmp"
        ) as temporary:
            allocation = Path(temporary)
            ledger = allocation / "g-budget.json"
            ledger.write_text(
                json.dumps(
                    {
                        "schema": "slice30-gd-budget/v1",
                        "used_ns": 0,
                        "inflight": None,
                        "cell_used_ns": {},
                    }
                )
            )
            marker = allocation / "started"
            controller = """
import pathlib,subprocess,sys,time
marker=pathlib.Path(sys.argv[1])
child='import pathlib,time;pathlib.Path('+repr(str(marker))+').write_text("started");time.sleep(60)'
subprocess.Popen([sys.executable,'-c',child],start_new_session=True)
until=time.monotonic()+2
while not marker.exists() and time.monotonic()<until: time.sleep(.005)
"""
            profile = {
                "schema": "slice30-m-budget/v1",
                "status": "APPROVED",
                "ledger": str(ledger),
                "whole_cell_ns": 900 * 10**9,
                "total_shared_ns": 60 * 10**9,
                "total_shared_retained_bytes": 1024**3,
            }
            result = guard(
                [sys.executable, "-c", controller, str(marker)],
                allocation=allocation,
                profile=profile,
                root=allocation / "results",
                task=task,
            )
            self.assertTrue(marker.exists())
            self.assertNotEqual(
                result["exit"],
                0,
                "live work survived an allegedly successful controller",
            )
            self.assertFalse(result["cleanup_uncertain"])
            self.assertTrue(result["boundary"]["removed_exact_empty_boundary"])

    def test_busy_entry_runs_controller_and_preserves_observed_load(self):
        task = Path(os.environ["S30_TASK"])
        with tempfile.TemporaryDirectory(
            prefix="m-load-entry-", dir=task / "tmp"
        ) as temporary:
            allocation = Path(temporary)
            ledger = allocation / "g-budget.json"
            ledger.write_text(
                json.dumps(
                    {
                        "schema": "slice30-gd-budget/v1",
                        "used_ns": 0,
                        "inflight": None,
                        "cell_used_ns": {},
                    }
                )
            )
            marker = allocation / "started"
            profile = {
                "schema": "slice30-m-budget/v1",
                "status": "APPROVED",
                "ledger": str(ledger),
                "whole_cell_ns": 900 * 10**9,
                "total_shared_ns": 60 * 10**9,
                "total_shared_retained_bytes": 1024**3,
            }
            child = (
                f"import pathlib;pathlib.Path({str(marker)!r}).write_text('started')"
            )
            with patch("os.getloadavg", return_value=(99.0, 0.0, 0.0)):
                result = guard(
                    [sys.executable, "-c", child],
                    allocation=allocation,
                    profile=profile,
                    root=allocation / "results",
                    task=task,
                )
            self.assertTrue(marker.exists())
            self.assertEqual(result["exit"], 0)
            self.assertEqual(result["load"]["max_load"], 99.0)
            self.assertTrue(result["load"]["noisy"])

    def test_completed_phase_reports_observed_noise_without_discarding_success(self):
        task = Path(os.environ["S30_TASK"])
        with tempfile.TemporaryDirectory(
            prefix="m-load-phase-", dir=task / "tmp"
        ) as temporary:
            allocation = Path(temporary)
            ledger = allocation / "g-budget.json"
            ledger.write_text(
                json.dumps(
                    {
                        "schema": "slice30-gd-budget/v1",
                        "used_ns": 0,
                        "inflight": None,
                        "cell_used_ns": {},
                    }
                )
            )
            profile = {
                "schema": "slice30-m-budget/v1",
                "status": "APPROVED",
                "ledger": str(ledger),
                "whole_cell_ns": 900 * 10**9,
                "total_shared_ns": 60 * 10**9,
                "total_shared_retained_bytes": 1024**3,
            }
            observations = iter((2.0, 2.5001))
            with patch(
                "os.getloadavg",
                side_effect=lambda: (next(observations, 2.5001), 0.0, 0.0),
            ):
                result = guard(
                    [sys.executable, "-c", "print('actual harmless child')"],
                    allocation=allocation,
                    profile=profile,
                    root=allocation / "results",
                    task=task,
                )
            self.assertEqual(result["exit"], 0)
            self.assertEqual(
                result.get("load", {}).get("noisy"),
                True,
                "completed guardian phase lost actual observed noise facts",
            )
            self.assertEqual(result["load"]["max_load"], 2.5001)


if __name__ == "__main__":
    unittest.main()
