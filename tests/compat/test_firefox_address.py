# SPDX-License-Identifier: MIT
"""Host checks for the Firefox address input and saved clipboard evidence."""
from pathlib import Path
from unittest import TestCase
from unittest.mock import Mock, call, patch

from firefox_address import ADDRESS, Keyboard, verify, verify_load, verify_overlap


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


class CopyOverlap(TestCase):
    start = b"spawn: '/System/bin/cp' -> T42 (flat, 1 pages)\n"
    end = b"lxe exit: tid=42 parent=123 code=0 waiter=123\n"

    def trace(self, middle):
        pair = self.start + self.end
        log = b"boot\n"
        windows = {}
        for case, data in (("fixed", pair.replace(b"42", b"41")),
                           ("weighted", middle),
                           ("frames", pair.replace(b"42", b"44"))):
            windows[case] = (len(log), len(log) + len(data))
            log += data + b"pause\n"
        return log, windows

    def test_completed_copies_per_window(self):
        pair = self.start + self.end
        log, windows = self.trace(pair + pair.replace(b"42", b"43"))
        self.assertEqual(verify_overlap(log, windows, b"123"),
                         {"fixed": 1, "weighted": 2, "frames": 1})

    def test_requires_matching_successful_child(self):
        pair = self.start + self.end
        for bad in (b"no copies\n", self.start, self.end, self.end + self.start,
                    pair + self.end, pair.replace(b"/cp'", b"/cp2'"),
                    pair.replace(b"parent=123", b"parent=1234"),
                    pair.replace(b"tid=42", b"tid=420"), pair.replace(b"code=0", b"code=1")):
            log, windows = self.trace(bad)
            with self.subTest(bad=bad), self.assertRaises(RuntimeError):
                verify_overlap(log, windows, b"123")

    def test_both_events_must_be_inside_the_window(self):
        log, windows = self.trace(self.start + self.end)
        begin, end = windows["weighted"]
        split = begin + len(self.start)
        for bounds in ((begin, split), (split, end)):
            with self.subTest(bounds=bounds), self.assertRaises(RuntimeError):
                verify_overlap(log, dict(windows, weighted=bounds), b"123")
        del windows["weighted"]
        with self.assertRaises(RuntimeError):
            verify_overlap(log, windows, b"123")

    @patch("firefox_address.COPY_COUNT", 4)
    def test_load_between_streams(self):
        def event(program, tid):
            return (self.start.replace(b"cp", program) + self.end).replace(b"42", tid)

        def cycle(cp, sleep):
            return event(b"cp", cp) + event(b"sleep", sleep)

        gap = cycle(b"45", b"46")
        first = cycle(b"41", b"47")
        second = cycle(b"42", b"43")
        last = cycle(b"44", b"48")
        log = first + gap + second + last
        middle = len(first + gap)
        windows = {"fixed": (0, len(first)), "weighted": (middle, middle + len(second)),
                   "frames": (middle + len(second), len(log))}
        self.assertEqual(verify_load(log, windows, b"123"),
                         {"fixed": 1, "weighted": 1, "frames": 1})
        for bad in (gap.replace(b"code=0", b"code=1", 1), gap.replace(b"45", b"46"),
                    gap.replace(b"cp", b"sh"), gap.replace(b"parent=123", b"parent=321"),
                    gap.replace(b"T45", b"T49"), gap.replace(b"sleep", b"other")):
            with self.subTest(bad=bad):
                changed = log.replace(gap, bad)
                verify_overlap(changed, windows, b"123")
                with self.assertRaises(RuntimeError):
                    verify_load(changed, windows, b"123")
