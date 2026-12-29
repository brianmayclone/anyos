# SPDX-License-Identifier: MIT
"""Run the WXE byte transfer loop against simulated file handles."""
from pathlib import Path
import subprocess
import tempfile
import unittest


class CopyLoop(unittest.TestCase):
    def test_short_io_progress_and_failures(self):
        source = Path(__file__).with_name("windows_copy_host.c")
        with tempfile.TemporaryDirectory() as work:
            tool = Path(work) / "copy-host"
            subprocess.run([
                "cc", "-std=c11", "-O1", "-g", "-Wall", "-fshort-wchar",
                "-ffunction-sections", "-fdata-sections", "-Wl,--gc-sections",
                "-fsanitize=address,undefined", "-fno-sanitize-recover", "-no-pie",
                source, "-o", tool,
            ], check=True)
            subprocess.run([tool], check=True)
