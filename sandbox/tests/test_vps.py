import argparse
import os
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

from open_sandbox import vps


class VpsTests(unittest.TestCase):
    def test_service_caps(self):
        command = vps.service_command("prototype:web", 5, 8080)
        for setting in ("MemoryMax=128M", "MemorySwapMax=0", "DynamicUser=yes",
                        "CPUQuota=50%", "TasksMax=16", "RuntimeMaxSec=60"):
            self.assertIn("--property=" + setting, command)
        self.assertIn("--unit=open-sandbox-vps.service", command)
        self.assertTrue(any("size=256M" in arg for arg in command))

    def test_minimal_web(self):
        with tempfile.TemporaryDirectory() as folder:
            page = Path(vps.prototype("prototype:web", Path(folder) / "site"))
            self.assertEqual(list(page.parent.iterdir()), [page])
            self.assertLess(page.stat().st_size, 64)

    @unittest.skipUnless(sys.platform == "linux", "Linux only")
    def test_elf_fixture(self):
        with tempfile.TemporaryDirectory() as folder:
            exe = Path(vps.prototype("prototype:elf", Path(folder) / "app"))
            self.assertEqual(exe.read_bytes(), Path("/usr/bin/true").read_bytes())
            self.assertTrue(os.access(exe, os.X_OK))

    def test_reservations_and_cleanup(self):
        from open_sandbox import admission
        stats = dict(MemAvailable=2048*vps.MIB, SwapFree=0, SwapTotal=0,
                     diskAvailable=20*1024**3, groupHeadroom=None)
        with tempfile.TemporaryDirectory() as folder, patch.object(admission, "lock_root", return_value=Path(folder) / "locks"), \
                patch.object(admission, "measure", return_value=stats), \
                patch.object(admission, "budget", return_value={"parallelism": 2}):
            def claim(name):
                return admission.reserve(folder, managed=True, resource=name)
            with claim("first") as (_, first):
                self.assertEqual(first["slot"], 0)
                with claim("first") as (_, conflict):
                    self.assertEqual(conflict["constraints"], ["resource"])
                with claim("second") as (_, second):
                    self.assertEqual(second["slot"], 1)
                    with claim("third") as (_, blocked):
                        self.assertEqual(blocked["constraints"], ["parallelism"])
            with claim("first") as (_, again):
                self.assertEqual(again["activeJobs"], 0)

    def test_admission_budget(self):
        from open_sandbox.admission import budget
        stats = dict(MemAvailable=768*vps.MIB, SwapFree=0, SwapTotal=0,
                     diskAvailable=20*1024**3, groupHeadroom=None)
        self.assertEqual(min(budget(stats, True, 4).values()), 2)
        self.assertEqual(min(budget(stats, True, 1).values()), 1)
        self.assertEqual(min(budget(dict(stats, groupHeadroom=640*vps.MIB), True, 8).values()), 1)
        self.assertLessEqual(min(budget(dict(stats, SwapTotal=1024**3), True, 8).values()), 0)
        self.assertLessEqual(min(budget(dict(stats, diskAvailable=1), True, 8).values()), 0)

    @unittest.skipUnless(sys.platform == "linux", "Linux controller")
    def test_low_memory_rejects_before_launch(self):
        from open_sandbox import admission
        args = argparse.Namespace(target="prototype:web", run=True, timeout=120, port=8080)
        with tempfile.TemporaryDirectory() as folder, patch.object(os, "geteuid", return_value=0), \
                patch.object(admission, "lock_root", return_value=Path(folder) / "locks"), \
                patch.object(admission, "measure") as measure, patch.object(vps.subprocess, "run") as run:
            measure.return_value = dict(MemAvailable=1024, SwapFree=0, SwapTotal=0,
                                        diskAvailable=20*1024**3, groupHeadroom=None)
            self.assertEqual(vps.handle(args), 75)
            run.assert_not_called()
            self.assertEqual(args.timeout, 5)
