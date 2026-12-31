# SPDX-License-Identifier: MIT
"""Release setup checks without Microsoft media or a live guest."""
import shlex
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory
from contextlib import redirect_stderr
from io import StringIO
from unittest.mock import Mock, patch

import windows_visual_studio as vs


def result(name, tid):
    return (f"wxe spawn: '{vs.DRIVE}{name}' -> T{tid} (pe32, test)\n"
            f"lxe exit: tid={tid} parent=2 code=0 waiter=2 children_killed=0\n"
            f"wxe run: process {tid} exited with 0\n").encode()


class CommunitySetup(unittest.TestCase):
    def test_setup_order(self):
        guest = Mock()
        guest.command.side_effect = [b"", result("ndp48.exe", 7) + b"SPIN TIMEOUT\n", result("vs_community.exe", 10), b""]
        vs.install(guest)
        commands = [call.args[0] for call in guest.command.call_args_list]
        self.assertEqual(commands[0], "wxe setup")
        self.assertIn("ndp48.exe /q /norestart", commands[1])
        self.assertIn("vs_community.exe --quiet --wait", commands[2])
        # For this unquoted command anysh consumes one level of escapes.
        words = shlex.split(commands[2])
        self.assertEqual(words[words.index("--installPath") + 1], r"C:\VSProbe")
        self.assertIn("Microsoft.VisualStudio.Workload.ManagedDesktop", commands[2])
        self.assertEqual(commands[3], "sync")

    def test_wrong_launcher_stops_before_community(self):
        guest = Mock()
        guest.command.side_effect = [b"", result("other.exe", 7)]
        with self.assertRaisesRegex(RuntimeError, "installer process"):
            vs.install(guest)
        self.assertEqual(guest.command.call_count, 2)

    @patch("windows_visual_studio.read")
    def test_bootstrapper_success_alone_is_insufficient(self, read):
        image = bytearray(513)
        image[:2] = b"MZ"
        image[60] = 64
        image[64:66] = b"PE"
        image[70] = 1
        image[84] = 224
        image[88:90] = b"\x0b\x01"
        image[312+16] = 1
        image[312+21] = 2
        image = bytes(image)
        read.return_value = dict.fromkeys(vs.OUTPUTS, image)
        vs.verify("disk")
        for missing in vs.OUTPUTS:
            for data in (b"", b"MZ", image[:68], image[:-1]):
                with self.subTest(path=missing, length=len(data)), self.assertRaises(RuntimeError):
                    read.return_value = {**dict.fromkeys(vs.OUTPUTS, image), missing: data}
                    vs.verify("disk")

    @patch("windows_visual_studio.boot")
    def test_preconditions(self, boot):
        with TemporaryDirectory() as work:
            folder = Path(work)
            (folder / "manifest.json").write_text('{"commit":"test","flavor":"clean"}')
            (folder / "ndp48.exe").write_bytes(b"wrong media")
            args = ["probe", work, "--base", work, "--output", str(folder / "run")]
            with patch("sys.argv", args), redirect_stderr(StringIO()), self.assertRaises(SystemExit):
                vs.main()
            args.append("--authorized-online-install")
            with patch("sys.argv", args), self.assertRaisesRegex(RuntimeError, "unexpected ndp48"):
                vs.main()
            with patch("sys.argv", args), patch.object(vs, "media"), patch.object(vs, "overlay"), \
                    patch.object(vs, "entry_types", return_value={vs.ROOT_DIR: "directory"}), \
                    self.assertRaisesRegex(RuntimeError, "already exists"):
                vs.main()
            boot.assert_not_called()
