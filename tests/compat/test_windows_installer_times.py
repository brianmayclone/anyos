"""Small serial log fixtures for the three installer probes."""
from contextlib import redirect_stdout
import hashlib
from io import StringIO
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

import windows_inno_start as inno
import windows_installshield_start as shield
import windows_nsis_probe as nsis
from windows_setup_frame import region


def spawn(ms, path, tid):
    return f"[{ms}] wxe spawn: '{inno.DRIVE}{path}' -> T{tid} (pe32, 1 pages)\n".encode()


def ended(ms, tid):
    return f"[{ms}] lxe exit: tid={tid} parent=0 code=0 waiter=0\n".encode()


class InstallerTimes(unittest.TestCase):
    def test_shield_requires_script_after_second_start(self):
        first = spawn(10, "Disc/setup.exe", 1)
        second = spawn(13, "Disc/setup.exe", 2)
        script = b"[17] wxe file: open 'C:\\Disc\\setup.inx' error 0\n"
        with redirect_stdout(StringIO()) as output:
            shield.report(first + second + script + ended(20, 21))
        self.assertIn("guest ms to second start 3 guest ms to script open 7", output.getvalue())
        for log in (first + script, first + script + second, first + second + script + ended(20, 2)):
            with self.subTest(log=log), self.assertRaises(RuntimeError):
                shield.report(log)

    def test_inno_frame_distinguishes_titles_and_ignores_caret(self):
        from PIL import Image

        with TemporaryDirectory() as folder:
            path = Path(folder) / "screen.png"
            screen = Image.new("RGB", (1024, 768))
            screen.save(path)
            expected = region(path, inno.INNO_BOX)
            screen.putpixel((260, 283), (255, 255, 255))
            screen.save(path)
            self.assertEqual(region(path, inno.INNO_BOX), expected)
            screen.putpixel((512, 142), (255, 255, 255))
            screen.save(path)
            self.assertTrue(region(path, inno.INNO_BOX) != expected)

    def test_inno_same_tick_still_requires_launcher_first(self):
        launcher = spawn(10, "startprobe.exe", 1)
        child = spawn(10, "Temp/is-X.tmp/startprobe.tmp", 2)
        with redirect_stdout(StringIO()):
            self.assertEqual(inno.report(launcher + child), (b"1", b"2"))
            with self.assertRaises(RuntimeError):
                inno.report(child + launcher)

    def test_inno_cancel_checks_the_spawned_file_and_installer(self):
        installer = inno.DRIVE + "startprobe.exe"
        name = "Users/Default/AppData/Local/Temp/is-ABC.tmp/startprobe.tmp"
        log = spawn(10, name, 2)
        digest = hashlib.sha256(b"setup").digest()
        work = (inno.DRIVE + name).rsplit("/", 1)[0]
        temp = work.rsplit("/", 1)[0]
        with patch.object(inno, "read") as read, patch.object(inno, "entry_types") as kinds, redirect_stdout(StringIO()):
            kinds.return_value = {temp: "directory", work: None}
            read.return_value = {installer: b"setup"}
            inno.check_cleanup("disk", log, digest)
            read.assert_called_once_with("disk", [installer, inno.DRIVE + name])
            kinds.assert_called_once_with("disk", [temp, work])
            for parent, child in ((None, None), ("file", None), ("directory", "file"), ("directory", "directory")):
                kinds.return_value = {temp: parent, work: child}
                with self.subTest(parent=parent, child=child), self.assertRaises(RuntimeError):
                    inno.check_cleanup("disk", log, digest)
            kinds.reset_mock()
            for files in ({}, {installer: b"changed"},
                          {installer: b"setup", inno.DRIVE + name: b""}):
                read.return_value = files
                with self.subTest(files=files), self.assertRaises(RuntimeError):
                    inno.check_cleanup("disk", log, digest)
            kinds.assert_not_called()
            read.reset_mock()
            for bad in (b"", log + log, log.replace(inno.DRIVE.encode(), b"/other/")):
                with self.subTest(log=bad), self.assertRaises(RuntimeError):
                    inno.check_cleanup("disk", bad, digest)
            read.assert_not_called()

    def test_nsis_removal_reports_temporary_worker_separately(self):
        temp = nsis.DRIVE + "Users/Default/AppData/Local/Temp"
        work = temp + "/~nsu2.tmp"
        worker = work + "/Un.exe"
        install = nsis.DRIVE + "NsProbe"
        log = spawn(1, worker[len(nsis.DRIVE):], 2)
        with patch.object(nsis, "entry_types") as lookup:
            for directory, exe in (("directory", "file"), ("directory", None), (None, None)):
                lookup.return_value = {install: None, temp: "directory", work: directory, worker: exe}
                self.assertEqual(nsis.removal_paths("disk", log)[worker], exe)
                lookup.assert_called_with("disk", [install, temp, work, worker])
            for installed, parent in (("directory", "directory"), ("file", "directory"), (None, None)):
                lookup.return_value = {install: installed, temp: parent, work: None, worker: None}
                with self.assertRaises(RuntimeError):
                    nsis.removal_paths("disk", log)
            lookup.reset_mock()
            for bad in (b"", log + log, log.replace(nsis.DRIVE.encode(), b"/other/")):
                with self.assertRaises(RuntimeError):
                    nsis.removal_paths("disk", bad)
            lookup.assert_not_called()

    def test_nsis_counts_only_matching_rename_records(self):
        log = spawn(1, "Users/Default/AppData/Local/Temp/~nsu2.tmp/Un.exe", 2)
        work = rb"NUL=C:\Users\Default\AppData\Local\Temp\~nsu2.tmp"
        worker = work + rb"\Un.exe"
        pair = work + b"\r\n" + worker + b"\r\n"
        self.assertIsNone(nsis.deletion_counts(log, None))
        self.assertEqual(nsis.deletion_counts(log, b""), {"directory": 0, "worker": 0})
        ini = (pair + b"[Rename]\r\n" + pair * 2 + worker + b".old\n" +
               pair.replace(b"nsu2", b"nsu1") + b"[Other]\n" + pair)
        self.assertEqual(nsis.deletion_counts(log, ini), {"directory": 2, "worker": 2})
        self.assertEqual(nsis.deletion_counts(log, b"[Rename]\n" + worker),
                         {"directory": 0, "worker": 1})
        with self.assertRaises(RuntimeError):
            nsis.deletion_counts(log + log, ini)

    def test_nsis_markers_without_serial_output(self):
        phases = b"init 1\r\ninstall 2\r\ninstalled 5\r\nuninit 9\r\nremove 10\r\nremoved 10\r\n"
        self.assertEqual(nsis.section_times(phases), {"install_section": 3, "delete_section": 0})
        for bad in (phases + phases, phases[8:], phases.replace(b"5", b"0"),
                    phases.replace(b"10", b"4294967296"), phases.replace(b"removed", b"remove"),
                    phases.replace(b"9", b"?")):
            with self.subTest(records=bad), self.assertRaises(RuntimeError):
                nsis.section_times(bad)

    def test_dialog_region_ignores_background_only(self):
        from PIL import Image

        with TemporaryDirectory() as folder:
            path = Path(folder) / "screen.png"
            screen = Image.new("RGB", (1024, 768))
            box = (302, 321, 722, 470)
            screen.save(path)
            expected = region(path, box)
            screen.putpixel((280, 350), (255, 255, 255))
            screen.save(path)
            self.assertEqual(region(path, box), expected)
            screen.putpixel((664, 443), (255, 255, 255))
            screen.save(path)
            self.assertTrue(region(path, box) != expected)
            screen.crop((0, 0, 800, 600)).save(path)
            with self.assertRaises(RuntimeError):
                region(path, box)

    def test_nsis_installed_program(self):
        phases = b"init 1\ninstall 2\ninstalled 5\nuninit 15\nremove 16\nremoved 17\n"
        setup = spawn(1, nsis.SETUP, 1) + ended(6, 1)
        program = spawn(7, nsis.PROGRAM, 2) + ended(11, 2)
        remove = spawn(12, nsis.REMOVE, 3) + ended(13, 3) + spawn(14, "Un.exe", 4) + ended(18, 4)
        log = setup + program + remove
        entry = (10).to_bytes(4, "little")
        result = nsis.timings(log, phases, entry)
        self.assertEqual(result.pop("launch_to_entry"), 3)
        self.assertEqual(result.pop("launch_total"), 4)
        self.assertEqual(result, nsis.timings(setup + remove, phases))
        for bad in (b"", entry[:3], entry * 2, (6).to_bytes(4, "little"), (12).to_bytes(4, "little")):
            with self.subTest(entry=bad), self.assertRaises(RuntimeError):
                nsis.timings(log, phases, bad)
        for bad in (b"", program * 2, program.replace(b"code=0", b"code=1"),
                    spawn(5, nsis.PROGRAM, 2) + ended(11, 2),
                    spawn(7, nsis.PROGRAM, 2) + ended(13, 2)):
            with self.subTest(program=bad), self.assertRaises(RuntimeError):
                nsis.timings(setup + bad + remove, phases, entry)

    def test_nsis_service_records_between_spawns(self):
        launcher = spawn(1, nsis.REMOVE, 1)
        worker = spawn(1, "Un.exe", 2)
        registry = b"[1] wxe svc 0x0336 rip=0x1\n"
        language = b"[1] wxe svc 0x0322 rip=0x2\n"
        other = b"[1] wxe svc 0x02a8 rip=0x3\n"
        before = registry + launcher + ended(1, 1)
        after = worker + language + ended(1, 2)
        self.assertIsNone(nsis.removal_services(before + after))
        self.assertEqual(nsis.removal_services(before + other + after),
                         {"total": 1, "registry": 0, "language": 0})
        records = registry * 2 + language + other + b"wxe svc 0x03360 invalid\n"
        self.assertEqual(nsis.removal_services(before + records + after),
                         {"total": 4, "registry": 2, "language": 1})
        with self.assertRaises(RuntimeError):
            nsis.removal_services(after + before)

    def test_nsis_worker_timing_is_independent_of_launcher_exit(self):
        phases = b"init 1\ninstall 2\ninstalled 3\nuninit 35\nremove 36\nremoved 37\n"
        start = spawn(1, nsis.SETUP, 1) + ended(4, 1) + spawn(10, nsis.REMOVE, 2)
        worker = spawn(30, "Un.exe", 3) + ended(40, 3)
        for tail, total in ((ended(12, 2) + worker, 30), (worker + ended(45, 2), 35)):
            times = nsis.timings(start + tail, phases)
            self.assertEqual(times["uninstall_to_worker"], 20)
            self.assertEqual(times["worker_to_init"], 5)
            self.assertEqual(times["uninstall_to_init"], 25)
            self.assertEqual(times["uninstall_total"], total)
        with self.assertRaises(RuntimeError):
            nsis.timings(start + ended(12, 2) + worker, phases.replace(b"35", b"29"))

    def test_nsis_process_order_within_one_tick(self):
        phases = b"init 1\ninstall 1\ninstalled 1\nuninit 1\nremove 1\nremoved 1\n"
        entry = (1).to_bytes(4, "little")
        setup = spawn(1, nsis.SETUP, 1) + ended(1, 1)
        program = spawn(1, nsis.PROGRAM, 2) + ended(1, 2)
        remove = spawn(1, nsis.REMOVE, 3)
        child = spawn(1, "Un.exe", 4) + ended(1, 4)
        for tail in (ended(1, 3) + child, child + ended(1, 3)):
            times = nsis.timings(setup + program + remove + tail, phases, entry)
            self.assertEqual(set(times.values()), {0})
        for log in (program + setup + remove + child,
                    setup + remove + program + child,
                    setup + program + child + remove):
            with self.subTest(log=log), self.assertRaises(RuntimeError):
                nsis.timings(log + ended(1, 3), phases, entry)
        with self.assertRaises(RuntimeError):
            nsis.timings(remove + setup + child + ended(1, 3), phases)

    def test_nsis_rejects_exit_before_start(self):
        start = spawn(20, nsis.REMOVE, 7)
        proc = nsis.process(start + ended(20, 7), nsis.REMOVE)
        self.assertEqual((proc.start, proc.end), (20, 20))
        for log in (start + ended(19, 7), ended(20, 7) + start, start):
            with self.subTest(log=log), self.assertRaises(RuntimeError):
                nsis.process(log, nsis.REMOVE)


if __name__ == "__main__":
    unittest.main()
