import argparse
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

from open_sandbox import auto_target as auto, toolchains as tools


def args(*argv):
    parser = argparse.ArgumentParser()
    auto.options(parser)
    return parser.parse_args(argv)


class SelectionTests(unittest.TestCase):
    @patch.object(auto.subprocess, "run")
    def test_vps_staged_archive(self, run):
        for value in ("relative", "/srv/../app", "/srv/app;exit", ""):
            with self.assertRaises(ValueError):
                auto.dispatch(args("prototype:elf", "--vps", "host", "--vps-prefix", value, "--run"))
        with self.assertRaises(ValueError):
            auto.dispatch(args("prototype:elf", "--vps-prefix", "/srv/app", "--run"))
        run.assert_not_called()
        run.return_value.returncode = 75
        self.assertEqual(auto.dispatch(args("prototype:elf", "--vps", "host",
                                           "--vps-prefix", "/srv/app/", "--run")), 75)
        self.assertTrue(run.call_args.args[0][-1].startswith("/srv/app/bin/open-sandbox vps "))

    @patch.object(auto.shutil, "which", return_value="wsl.exe")
    @patch.object(auto, "probe", return_value="* Other Running 2\nUbuntu-F Stopped 2")
    @patch.object(auto, "wsl_ready", return_value=False)
    @patch.object(auto.subprocess, "run")
    def test_local_wsl_first_and_no_remote_fallback(self, run, ready, listing, which):
        target = "https://example.com"
        with self.assertRaisesRegex(ValueError, "No ready WSL2"):
            auto.wsl(args(target, "--run"), "url")
        self.assertEqual([c.args[1] for c in ready.call_args_list], ["Ubuntu-F", "Other"])
        run.assert_not_called()

    @patch.object(auto.subprocess, "run")
    def test_explicit_remote_prototype(self, run):
        run.return_value.returncode = 75
        self.assertEqual(auto.dispatch(args("prototype:elf", "--vps", "host", "--run")), 75)
        run.assert_called_once()
        self.assertIn("open-sandbox vps prototype:elf --timeout 5", run.call_args.args[0][-1])

    @patch.object(auto, "sdk_tool", return_value="adb")
    @patch.object(auto, "probe", side_effect=["phone device", "tv", "", "", "other.package/.Main"])
    @patch.object(auto.subprocess, "run")
    def test_unexpected_activity_never_launches(self, run, probe, sdk):
        with self.assertRaisesRegex(ValueError, "launcher activity"):
            auto.dispatch(args("android:org.example", "--run"))
        run.assert_not_called()

    @patch.object(auto.shutil, "which", return_value="wsl")
    @patch.object(auto, "probe", return_value="* first stopped 2\nlegacy stopped 1\nsecond running 2")
    @patch.object(auto.subprocess, "check_output", return_value="/mnt/f/app")
    @patch.object(auto.subprocess, "run")
    def test_wsl_preflight_only_retries_before_launch(self, run, convert, probe, which):
        target = "https://example.com"
        auto.wsl(args(target), "url")
        run.assert_not_called()
        run.side_effect = [auto.subprocess.CompletedProcess([], rc) for rc in (1, 0, 7)]
        self.assertEqual(auto.wsl(args(target, "--run"), "url"), 7)
        self.assertEqual([c.args[0][2] for c in run.call_args_list], ["first", "second", "second"])
        self.assertIn("curl", run.call_args_list[0].args[0])
        run.reset_mock()
        run.side_effect = [auto.subprocess.TimeoutExpired("wsl", 60)]
        with self.assertRaises(ValueError):
            auto.wsl(args(target, "--run", "--distro", "first"), "url")
        run.assert_called_once()

    @patch.object(auto, "sdk_tool")
    def test_invalid_options_rejected_before_device_probe(self, sdk):
        for flag, value in (("--serial", ""), ("--distro", "Ubuntu"), ("--port", "8888")):
            with self.assertRaises(ValueError):
                auto.dispatch(args("android:org.example", flag, value))
        sdk.assert_not_called()

    @patch.object(auto, "sdk_tool", return_value="adb")
    @patch.object(auto, "probe", return_value="emulator-5554 device\nphone device\nphone device\nold offline")
    @patch.object(auto.subprocess, "run")
    def test_device_preference_and_explicit_emulator(self, run, probe, sdk):
        listing = probe.return_value
        probe.side_effect = [listing, "phone", "", "", "org.example/.Main", listing, "tablet", "", "", "org.example/.Main",
                             "phone device\nsecond device"]
        run.return_value.returncode = 0
        run.return_value.stdout = "Status: ok\n"
        run.return_value.stderr = ""
        self.assertEqual(auto.dispatch(args("android:org.example", "--run")), 0)
        self.assertEqual(run.call_args.args[0][2], "phone")
        run.return_value.stdout = "Status: timeout\n"
        self.assertEqual(auto.dispatch(args("android:org.example", "--run", "--serial", "emulator-5554")), 1)
        self.assertEqual(run.call_args.args[0][2], "emulator-5554")
        with self.assertRaises(ValueError):
            auto.dispatch(args("android:org.example", "--run"))
        self.assertEqual(run.call_count, 2)

    @patch.object(auto, "sdk_tool", return_value="adb")
    @patch.object(auto, "probe")
    @patch.object(auto.subprocess, "run")
    def test_android_launch_categories(self, run, probe, sdk):
        for tags, features, kind in [
            ("phone", "", "phone"), ("tablet,nosdcard", "", "tablet"),
            ("tv", "", "tv"), ("default", "feature:android.software.leanback", "tv"),
            ("tablet", "feature:android.hardware.type.television", "tv"),
            ("", "", "unknown"),
        ]:
            with self.subTest(tags=tags, features=features):
                self.assertEqual(auto.android_form_factor(tags, features), kind)
                probe.side_effect = ["first device\nchosen device", tags, features, "", "org.example/.Main"]
                auto.dispatch(args("android:org.example", "--serial", "chosen"))
                command = probe.call_args.args
                self.assertEqual(command[2], "chosen")
                category = "LEANBACK_LAUNCHER" if kind == "tv" else "LAUNCHER"
                self.assertIn("android.intent.category." + category, command)
        self.assertEqual(auto.android_form_factor("emulator", "", "en-sw600dp-land"), "tablet")
        self.assertEqual(auto.android_form_factor("default", "", "en-sw599dp-port"), "phone")
        self.assertEqual(auto.android_form_factor("tv", "", "en-sw720dp-land"), "tv")
        run.assert_not_called()

    @patch.object(auto.subprocess, "run")
    def test_remote_plan_does_not_connect(self, run):
        auto.dispatch(args("/srv/site/", "--vps", "host"))
        run.assert_not_called()
        with self.assertRaises(ValueError):
            auto.dispatch(args("/srv/app", "--vps=-bad"))

    @patch.object(tools.subprocess, "run")
    def test_upstream_versions_are_numeric_and_prereleases_excluded(self, run):
        run.return_value.returncode = 0
        run.return_value.stdout = "a refs/tags/v1.9.0\nb refs/tags/v1.10.0\nc refs/tags/v2.0.0-rc1"
        self.assertEqual(tools.latest("React"), "1.10.0")
        run.return_value.returncode = 1
        self.assertIsNone(tools.latest("React"))

    @patch.object(tools, "toolchain", return_value={})
    @patch.object(tools, "latest")
    def test_offline_project_detection(self, latest, toolchain):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "package.json").write_text('{"dependencies":{"react":"^19"}}')
            (root / "requirements.txt").write_text("fastapi")
            (root / "Cargo.toml").write_text('[dependencies]\naxum = "0.8"')
            report = tools.inspect_project(root)
            self.assertTrue({"Python", "Rust", "React", "FastAPI", "Node.js", "Axum"} <= report.keys())
            self.assertIsNone(report["React"]["installed"])
            latest.assert_not_called()

