"""Runner shrinks when the display changes modes during a graphics test."""
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import run


class RunnerTerminal(unittest.TestCase):
    @patch("run.time.sleep", return_value=None)
    def test_closed_runner_reopens_at_current_width(self, _sleep):
        for width in (580, 280, 240, 472):
            with self.subTest(width=width), tempfile.TemporaryDirectory() as folder:
                guest = object.__new__(run.Guest)
                guest.log = Path(folder) / "verify.log"
                # An earlier Runner at the login resolution has gone away.
                guest.log.write_bytes("create_window tid=7 win=1 size=580x64 flags=0x8277\n"
                                      f"create_window tid=10 win=2 size={width}x64 flags=0x8277\n".encode())
                keys = []
                replies = iter([
                    f"first_present tid=10 win=2 size={width}x64\n".encode(),
                    None,
                    b"spawn: '/Applications/Terminal.app' -> T12 (flat)\n",
                    b"first_present tid=12 win=4 size=640x400\n",
                ])

                def wait(pattern, timeout):
                    line = next(replies)
                    if line is None:
                        # Runner closed before it could launch the terminal.
                        with guest.log.open("ab") as log:
                            log.write(b"lxe exit: tid=10 parent=0 code=0 \n")
                        raise TimeoutError
                    self.assertRegex(line, pattern)
                    return line

                guest.key, guest.wait, guest.enter = keys.append, wait, keys.append
                guest.open_terminal()
                self.assertEqual(keys, ["alt-r", "terminal", "alt-r", "terminal"])
                self.assertRegex(b"lxe exit: tid=20 parent=12 code=0 ", guest.done)


if __name__ == "__main__":
    unittest.main()
