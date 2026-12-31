# SPDX-License-Identifier: MIT
"""Check WinRT staging separately from the direct MSIX installer."""
from pathlib import Path
import subprocess
import tempfile
import unittest

from test_msix_install import BAD_BLOCK, NO_SIGNATURE, build, manifest, package

NOT_IMPL = "80004001"


class WinRTStage(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        tools = tempfile.TemporaryDirectory()
        cls.addClassCleanup(tools.cleanup)
        cls.probe = build(Path(tools.name), stage=True)

    def check_stage(self, data, expected, uri="file:///C:/Sample%20App.msix"):
        with tempfile.TemporaryDirectory() as tmp:
            drive = Path(tmp)
            source = drive / "Sample App.msix"
            source.write_bytes(data)
            result = subprocess.run([self.probe, drive, "stage", uri], check=True,
                                    stdout=subprocess.PIPE, text=True)
            self.assertEqual(result.stdout.split(), [NOT_IMPL, expected, "0", "0"])
            self.assertEqual(list(drive.iterdir()), [source])
            self.assertEqual(source.read_bytes(), data)

    def test_unsigned(self):
        self.check_stage(package([], sign=False), NO_SIGNATURE)

    def test_wrong_manifest_block(self):
        self.check_stage(package([], mapped=[("AppxManifest.xml", manifest(version="2.0.0.0"))]),
                         BAD_BLOCK)

    def test_verified_package_still_requires_staging(self):
        self.check_stage(package([]), "00000000", r"C:\Sample App.msix")

    def test_encoded_separator_is_rejected(self):
        self.check_stage(package([]), "80070057", "file:///C:/folder%2Fname.msix")

    def test_remote_uri_remains_unsupported(self):
        for scheme in ("http", "https"):
            with self.subTest(scheme=scheme):
                self.check_stage(package([], sign=False), NOT_IMPL, f"{scheme}://example.invalid/a.msix")

    def test_encoded_nul_is_rejected(self):
        self.check_stage(package([]), "80070057", "file:///C:/Sample%20App.msix%00suffix")


if __name__ == "__main__":
    unittest.main()
