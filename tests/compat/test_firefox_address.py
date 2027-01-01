# SPDX-License-Identifier: MIT
"""Host checks for the Firefox address input and saved clipboard evidence."""
from pathlib import Path
from unittest import TestCase
from unittest.mock import Mock, call, patch

from firefox_address import ADDRESS, Keyboard, verify


class FirefoxAddress(TestCase):
    def test_key_map_and_pauses(self):
        keys = "h t t p s shift-dot shift-7 shift-7 slash shift-slash".split()
        for case in ("fixed", "weighted"):
            with self.subTest(case=case), patch("firefox_address.time.sleep") as sleep:
                guest = Mock()
                guest.send.return_value = b"(qemu) "
                keyboard = Keyboard(guest, case)
                keyboard.text("https://-_")
                self.assertEqual(guest.send.call_args_list, [call(f"sendkey {k} 50") for k in keys])
                self.assertEqual([event[0] for event in keyboard.events], keys)
                pauses = [.07] * 5 + [.14] * 3 + [.07, .14] if case == "weighted" else [.07] * 10
                self.assertEqual(sleep.call_args_list, [call(p) for p in pauses])

    def test_frames_after_http_and_scheme(self):
        guest = Mock(log=Path("verify.log"))
        guest.send.return_value = b"(qemu) "
        with patch("firefox_address.time.sleep") as sleep, patch.object(Path, "is_file", return_value=True):
            Keyboard(guest, "frames").text("https://a")
        frames = [(i, c.args[0]) for i, c in enumerate(guest.send.call_args_list)
                  if c.args[0].startswith("screendump")]
        self.assertEqual(frames, [(4, 'screendump "prefix-4.png" -f png'),
                                  (9, 'screendump "prefix-8.png" -f png')])
        self.assertEqual(sleep.call_args_list, [call(.07)] * 9)

    def test_monitor_error(self):
        guest = Mock()
        guest.send.return_value = b"Invalid parameter"
        with self.assertRaises(RuntimeError):
            Keyboard(guest, "fixed").key("h")

    def test_only_exact_document_passes(self):
        document = ("control\n" + ADDRESS + "\n" + ADDRESS + "\n" + ADDRESS).encode()
        with patch("builtins.print"):
            verify(document)
        for bad in (b"http", b"httpx", b"control", b"control\n" + ADDRESS.encode(),
                    ADDRESS.upper().encode(), b""):
            with self.subTest(bad=bad), self.assertRaises(RuntimeError):
                verify(document.replace(ADDRESS.encode(), bad, 1))
        with self.assertRaises(RuntimeError):
            verify(document.rsplit(b"\n", 1)[0])
