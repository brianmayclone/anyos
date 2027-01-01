"""Host-only checks for VM ownership. No QEMU or guest image needed."""
import os
from pathlib import Path
import select
import signal
import subprocess
import sys
import tempfile
import time
from types import SimpleNamespace
import threading
import unittest
from unittest.mock import patch

from vm_process import _wait_for_kvm, vm_process

HERE = Path(__file__).resolve().parent
SLEEPER = """
import os, signal, sys, time
from pathlib import Path
if sys.argv[2] == 'ignore':
    signal.signal(signal.SIGTERM, signal.SIG_IGN)
p = Path(sys.argv[1])
tmp = p.with_suffix('.tmp')
tmp.write_text(str(os.getpid()))
tmp.rename(p)
time.sleep(15)
"""


@unittest.skipUnless(sys.platform == "linux", "Linux parent-death signal")
class VmProcessTests(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.ready = Path(work.name) / "guest pid"

    def command(self, mode="normal"):
        return [sys.executable, "-c", SLEEPER, str(self.ready), mode]

    def ready_pid(self):
        deadline = time.monotonic() + 5
        while not self.ready.exists():
            if time.monotonic() >= deadline:
                self.fail("test child did not reach exec")
            time.sleep(.01)
        return int(self.ready.read_text())

    def test_preview_pid_and_environment(self):
        label = "LXE/Test"
        with patch.dict(os.environ, ANYOS_VM_PREVIEW_LABEL=label):
            with vm_process(self.command()) as proc:
                self.assertEqual(self.ready_pid(), proc.pid)
                env = Path(f"/proc/{proc.pid}/environ").read_bytes().split(b"\0")
                self.assertIn(b"ANYOS_VM_PREVIEW_LABEL=LXE/Test", env)
        self.assertEqual(proc.returncode, -signal.SIGTERM)

    def test_failure_reaps_uncooperative_guest(self):
        with self.assertRaisesRegex(RuntimeError, "test failure"):
            with vm_process(self.command("ignore"), timeout=.5) as proc:
                self.assertEqual(self.ready_pid(), proc.pid)
                raise RuntimeError("test failure")
        self.assertEqual(proc.returncode, -signal.SIGKILL)

    def test_parent_already_gone(self):
        result = subprocess.run([sys.executable, "-I", "-S", HERE / "vm_process.py",
                                 "0", *self.command()], capture_output=True, timeout=5)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn(b"launcher exited", result.stderr)
        self.assertFalse(self.ready.exists())

    def test_early_exit_before_monitor(self):
        import linux_gui
        disk = self.ready.parent / "dummy.raw"
        disk.touch()
        args = SimpleNamespace(output=disk.parent, qemu="/bin/false", ovmf="unused")
        with patch("common_base.check_baseline"), self.assertRaisesRegex(
                RuntimeError, "exited before monitor connection .*status 1"):
            with linux_gui.boot(args, disk):
                self.fail("unexpected guest")

    @unittest.skipUnless(hasattr(os, "pidfd_open"), "requires pidfd monitoring")
    def test_killed_runner_stops_guest(self):
        script = """
import sys
from vm_process import vm_process
with vm_process(sys.argv[1:]) as child:
    child.wait()
"""
        with subprocess.Popen([sys.executable, "-c", script, *self.command("ignore")],
                              cwd=HERE) as runner:
            try:
                fd = os.pidfd_open(self.ready_pid())
                self.addCleanup(os.close, fd)
                runner.kill()
                runner.wait(timeout=3)
                # A pidfd signals exit even if PID 1 has not reaped the orphan.
                if not select.select([fd], [], [], 3)[0]:
                    signal.pidfd_send_signal(fd, signal.SIGKILL)
                    self.fail("guest survived its launcher")
            finally:
                runner.kill()


class KvmRightsTest(unittest.TestCase):
    def test_waits_until_the_rights_stay(self):
        with tempfile.NamedTemporaryFile() as device:
            def gap():
                time.sleep(.2)
                os.chmod(device.name, 0)
                time.sleep(.6)
                os.chmod(device.name, 0o600)
            thread = threading.Thread(target=gap)
            start = time.monotonic()
            thread.start()
            self.assertTrue(_wait_for_kvm(device.name))
            thread.join()
            self.assertGreaterEqual(time.monotonic() - start, 1.25)

    def test_gives_up_without_rights(self):
        self.assertFalse(_wait_for_kvm("/nowhere/kvm", longest=.2))


if __name__ == "__main__":
    unittest.main()
