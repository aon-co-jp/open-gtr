import unittest
from unittest.mock import patch

from open_sandbox import diagnostics


class DiagnosticTests(unittest.TestCase):
    def test_iphone_is_guided_to_mac_host_on_windows(self):
        with patch.object(diagnostics.platform, "system", return_value="Windows"):
            report = diagnostics.diagnose("iphone")
        self.assertEqual(report["status"], "host-required")
        self.assertIn("Mac", report["recommendations"][0])

    def test_android_without_adb_reports_install_guidance(self):
        with patch("open_sandbox.setup_guide.sdk_tool", return_value=None):
            report = diagnostics.android_target(None)
        self.assertEqual(report["status"], "unavailable")
        self.assertIn("Platform Tools", report["recommendations"][0])

    def test_windows_host_uses_read_only_native_diagnostic(self):
        payload = '{"platform":"windows","changesMade":false}'
        with patch.object(diagnostics.platform, "system", return_value="Windows"), \
             patch.object(diagnostics, "command", return_value=payload):
            report = diagnostics.diagnose("host")
        self.assertEqual(report["platform"], "windows")
        self.assertFalse(report["changesMade"])

    @unittest.skipUnless(diagnostics.platform.system() == "Linux", "Linux host probe")
    def test_linux_report_distinguishes_kvm_device_from_operational_api(self):
        report = diagnostics.linux_host()
        self.assertIn("kvmDevice", report["virtualization"])
        self.assertIn("kvmOperational", report["virtualization"])
        self.assertIn("virtualCpuCreation", report["virtualization"])
        self.assertIsInstance(report["memoryMB"]["total"], int)


if __name__ == "__main__":
    unittest.main()

