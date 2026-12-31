import asyncio
import json
from pathlib import Path
import sys
import tempfile
import threading
import unittest
from unittest.mock import patch

from open_sandbox import batch


class BatchTests(unittest.IsolatedAsyncioTestCase):
    async def test_threads_and_completion_order(self):
        barrier = threading.Barrier(2, timeout=5)
        threads = set()
        done = asyncio.Event()

        def prepare(job, *_):
            threads.add(threading.get_ident())
            barrier.wait()
            return [job["id"]]

        async def launch(args):
            if args[0] == "slow":
                await asyncio.wait_for(done.wait(), 3)
            return {"status": "passed"}

        jobs = [{"id": label, "target": "test"} for label in ("slow", "fast")]
        with patch.object(batch, "prepare", prepare), patch.object(batch, "launch", launch):
            stream = batch.run_batch(jobs, workers=2, execute=True)
            self.assertEqual((await anext(stream))["id"], "fast")
            done.set()
            self.assertEqual((await anext(stream))["id"], "slow")
            await stream.aclose()
        self.assertEqual(len(threads), 2)

    async def test_invalid_batch_starts_nothing(self):
        with patch.object(batch, "launch") as launch:
            for names in (["a", "A"], ["../bad"], []):
                with self.assertRaises(ValueError):
                    jobs = [{"id": name, "target": "test"} for name in names]
                    _ = [r async for r in batch.run_batch(jobs, execute=True)]
            launch.assert_not_called()

    async def test_preview_is_read_only(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "page.html").write_text("hello")
            jobs = [{"id": "check", "target": "page.html"}]
            result = [r async for r in batch.run_batch(jobs, base=root)]
            self.assertEqual(result[0]["status"], "planned")
            self.assertFalse((root / "batch-output").exists())


class _Stream:
    def __init__(self, data):
        self.data = data

    async def read(self, _size):
        data, self.data = self.data, b""
        return data


class _Process:
    def __init__(self, code, out=b"", err=b""):
        self.returncode = code
        self.stdout, self.stderr = _Stream(out), _Stream(err)

    async def wait(self):
        return self.returncode


class DeferredTests(unittest.IsolatedAsyncioTestCase):
    async def _launch(self, code, out=b""):
        async def fake(*_args, **_kwargs):
            return _Process(code, out, b"")
        with patch("asyncio.create_subprocess_exec", fake):
            return await batch.launch(["auto", "x"])

    async def test_exit_75_without_result_is_deferred(self):
        self.assertEqual((await self._launch(75, b"{}\n"))["status"], "deferred")

    async def test_exit_75_with_application_exit_code_is_failed(self):
        out = json.dumps({"exitCode": 75}).encode() + b"\n"
        self.assertEqual((await self._launch(75, out))["status"], "failed")

    async def test_exit_zero_and_nonzero(self):
        ok = json.dumps({"exitCode": 0}).encode() + b"\n"
        self.assertEqual((await self._launch(0, ok))["status"], "passed")
        self.assertEqual((await self._launch(2, b"{}\n"))["status"], "failed")

    async def test_cli_exit_code_75_when_only_deferred(self):
        async def run_batch(*_a, **_k):
            yield {"id": "a", "status": "passed"}
            yield {"id": "b", "status": "deferred"}
        args = type("A", (), {"file": None, "output": Path("o"), "workers": 1, "run": True})()
        with tempfile.TemporaryDirectory() as directory:
            args.file = Path(directory) / "jobs.json"
            args.file.write_text("[]")
            with patch.object(batch, "run_batch", run_batch):
                self.assertEqual(await batch.cli(args), 75)
            async def mixed(*_a, **_k):
                yield {"id": "a", "status": "failed"}
                yield {"id": "b", "status": "deferred"}
            with patch.object(batch, "run_batch", mixed):
                self.assertEqual(await batch.cli(args), 1)
