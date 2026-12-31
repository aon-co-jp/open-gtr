import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from open_sandbox.plugins import PluginError, install_plugin, list_plugins
from open_sandbox.sessions import SessionError, create_session, list_sessions, run_in_session, stop_session


class PluginSessionTests(unittest.TestCase):
    def test_registry_and_multiple_isolated_session_runs(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            workspace = root / "workspace"
            workspace.mkdir()
            manifest = root / "plugin.json"
            manifest.write_text(json.dumps({"schema": "open-sandbox.plugin", "name": "sample",
                                            "command": ["sample.exe"], "network": False}), encoding="utf-8")
            plugin_store, session_store = root / "plugins", root / "sessions"
            install_plugin(manifest, plugin_store)
            self.assertEqual(list_plugins(plugin_store)[0]["name"], "sample")
            session = create_session("app", workspace, session_store)
            with patch("open_sandbox.sessions.run_plugin", return_value={"exitCode": 0}) as runner:
                first = run_in_session(session_store, session["id"], plugin_store / "sample.json")
                second = run_in_session(session_store, session["id"], plugin_store / "sample.json")
            self.assertNotEqual(first["runId"], second["runId"])
            self.assertEqual(runner.call_count, 2)
            self.assertEqual(list_sessions(session_store)[0]["runCount"], 2)

    def test_completion_preserves_stop_and_other_run(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            store = root / "sessions"
            workspace = root / "workspace"
            workspace.mkdir()
            manifest = root / "plugin.json"
            manifest.write_text(json.dumps({"schema": "open-sandbox.plugin", "name": "sample",
                                            "command": ["sample.exe"]}), encoding="utf-8")
            sid = create_session("app", workspace, store)["id"]

            def finish_last(*args):
                with patch("open_sandbox.sessions.run_plugin", return_value={"exitCode": 0}):
                    run_in_session(store, sid, manifest)
                stop_session(store, sid)
                return {"exitCode": 0}

            with patch("open_sandbox.sessions.run_plugin", side_effect=finish_last):
                run_in_session(store, sid, manifest)
            record, = list_sessions(store)
            self.assertEqual((record["state"], record["runCount"]), ("stopped", 2))
            with self.assertRaises(SessionError):
                run_in_session(store, sid, manifest)

    def test_network_requires_session_and_manifest_permission(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            workspace = root / "workspace"
            workspace.mkdir()
            manifest = root / "network.json"
            manifest.write_text(json.dumps({"schema": "open-sandbox.plugin", "name": "net",
                                            "command": ["net.exe"], "network": True}), encoding="utf-8")
            session = create_session("offline", workspace, root / "sessions")
            with self.assertRaises(SessionError):
                run_in_session(root / "sessions", session["id"], manifest)

    def test_stopped_session_rejects_runs(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            workspace = root / "workspace"
            workspace.mkdir()
            manifest = root / "plugin.json"
            manifest.write_text(json.dumps({"schema": "open-sandbox.plugin", "name": "sample",
                                            "command": ["sample.exe"]}), encoding="utf-8")
            session = create_session("app", workspace, root / "sessions")
            stop_session(root / "sessions", session["id"])
            with self.assertRaises(SessionError):
                run_in_session(root / "sessions", session["id"], manifest)

    def test_duplicate_plugin_registration_requires_replace(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            manifest = root / "plugin.json"
            manifest.write_text(json.dumps({"schema": "open-sandbox.plugin", "name": "sample",
                                            "command": ["sample.exe"]}), encoding="utf-8")
            store = root / "plugins"
            install_plugin(manifest, store)
            with self.assertRaises(PluginError):
                install_plugin(manifest, store)


if __name__ == "__main__":
    unittest.main()
