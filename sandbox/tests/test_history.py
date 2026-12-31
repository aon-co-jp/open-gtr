import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

from open_sandbox.history import SnapshotError, create_snapshot, list_snapshots, restore_snapshot


class WorkspaceHistoryTests(unittest.TestCase):
    def test_snapshot_lists_restores_and_preserves_replaced_workspace(self):
        with tempfile.TemporaryDirectory() as temp:
            base = Path(temp)
            workspace = base / "workspace"
            workspace.mkdir()
            (workspace / "main.txt").write_text("before", encoding="utf-8")
            store = base / "history"
            snap = create_snapshot(workspace, store, "web-1", "before edit")
            self.assertEqual(len(list_snapshots(store, "web-1")), 1)
            (workspace / "main.txt").write_text("after", encoding="utf-8")
            with self.assertRaises(SnapshotError):
                restore_snapshot(store, "web-1", snap["id"], workspace)
            result = restore_snapshot(store, "web-1", snap["id"], workspace, replace=True)
            self.assertEqual((workspace / "main.txt").read_text(encoding="utf-8"), "before")
            previous = Path(result["preservedPreviousWorkspace"])
            self.assertEqual((previous / "main.txt").read_text(encoding="utf-8"), "after")

    def test_cli_snapshot_history_restore_roundtrip(self):
        with tempfile.TemporaryDirectory() as temp:
            base = Path(temp)
            workspace = base / "workspace"
            workspace.mkdir()
            (workspace / "app.txt").write_text("v1", encoding="utf-8")
            store = base / "history"
            def cli(*args):
                result = subprocess.run([sys.executable, "-m", "open_sandbox.diagnostics", *args], text=True, capture_output=True, check=True)
                return json.loads(result.stdout)
            snap = cli("snapshot", "--session", "app-1", "--workspace", str(workspace), "--store", str(store), "--label", "first")
            self.assertEqual(cli("history", "--session", "app-1", "--store", str(store))[0]["id"], snap["id"])
            (workspace / "app.txt").write_text("v2", encoding="utf-8")
            restored = cli("restore", "--session", "app-1", "--id", snap["id"], "--store", str(store), "--destination", str(workspace), "--replace")
            self.assertEqual((workspace / "app.txt").read_text(encoding="utf-8"), "v1")
            self.assertTrue(Path(restored["preservedPreviousWorkspace"]).is_dir())
    def test_rejects_unsafe_session_and_symlink(self):
        with tempfile.TemporaryDirectory() as temp:
            base = Path(temp)
            workspace = base / "workspace"
            workspace.mkdir()
            (workspace / "file.txt").write_text("x", encoding="utf-8")
            with self.assertRaises(SnapshotError):
                create_snapshot(workspace, base / "history", "../unsafe")
            try:
                (workspace / "link").symlink_to(base / "outside")
            except (OSError, NotImplementedError):
                self.skipTest("symlink creation is unavailable on this host")
            with self.assertRaises(SnapshotError):
                create_snapshot(workspace, base / "history", "web-2")


if __name__ == "__main__":
    unittest.main()
