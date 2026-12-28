#!/usr/bin/env python3
"""The folder for Linux programs of an administrator changes its user while the
power fails again and again. --build has to hold the system to test."""
import contextlib
import random
import re
import shutil
import threading
import time
from pathlib import Path

import linux_gui
from linux_admin_user import prepare
from linux_gui import boot, parser
from run import GuestLost, check

# Many small files, some with a second name in the folder or outside.
FILL = """set -e
cd /home/lxe-0
mkdir -p /var/tmp/names
d=0
while [ $d -lt FOLDERS ]; do
  mkdir -p many/$((d / 50))/$d
  (cd many/$((d / 50))/$d; seq 1 100 | split -l 1 -a 3 - f)
  if [ $((d % 20)) = 0 ]; then
    ln many/$((d / 50))/$d/faaa many/$((d / 50))/$d/again
    ln many/$((d / 50))/$d/faab /var/tmp/names/$d
  fi
  d=$((d + 1))
done
chown -Rh 1000:1000 .
chmod 700 .
sync
echo filled
"""
STATE = """cd /home/lxe-0 || exit 1
echo old $(find . -uid 1000 | wc -l)
echo files $(find many -type f | wc -l)
echo sum $(find many -type f | sort | xargs cat | sha256sum)
echo rights $(stat -c %u:%a .)
"""


def state(guest):
    text = guest.command("lxe run /bin/sh /opt/state.sh", 900).replace(b"\r", b"")
    return {name: re.search(rf"\n{name} ([^\n]*)".encode(), text)[1].decode() for name in ("old", "files", "sum", "rights")}


def main():
    cli = parser()
    cli.add_argument("--folders", type=int, default=100, help="with 100 files each")
    cli.add_argument("--cuts", type=int, default=6)
    cli.add_argument("--seed", type=int, default=1)
    args = cli.parse_args()
    scripts = {"fill": FILL.replace("FOLDERS", str(args.folders)), "state": STATE}
    disk = prepare(args, scripts)
    log = args.output / "verify.log"
    machine = []
    original = linux_gui.vm_process

    @contextlib.contextmanager
    def noticed(*values, **names):
        with original(*values, **names) as process:
            machine[:] = [process]
            yield process
    linux_gui.vm_process = noticed

    with boot(args, disk, fresh=True) as guest:
        guest.open_terminal()
        guest.command("lxe run --user /bin/true")
        check(b"filled" in guest.command("lxe run /bin/sh /opt/fill.sh", 3000), "the files are missing")
        before = state(guest)
        guest.command("sync")
    print("before", before, flush=True)
    check(before["old"] != "0", "nothing to change")

    filled = args.output / "filled.qcow2"
    shutil.copy(disk, filled)

    def start_and(delay):
        """Start the computer and cut the power this long after the start of
        lxed. Returns the seconds until the change ended, or None after a cut."""
        log.unlink(missing_ok=True)
        ended = []

        def watch():
            while not log.exists() or b"lxed: started" not in log.read_bytes():
                time.sleep(.005)
            start = time.monotonic()
            while delay is None or time.monotonic() < start + delay:
                if b"has its own user now" in log.read_bytes():
                    ended.append(time.monotonic() - start)
                    return
                time.sleep(.005)
            machine[0].kill()

        thread = threading.Thread(target=watch, daemon=True)
        thread.start()
        try:
            with boot(args, disk) as guest:
                thread.join(900)
                check(ended, "the change does not end")
                verify(guest)
        except (GuestLost, RuntimeError, OSError):
            thread.join(10)
            if ended or delay is None or machine[0].poll() is None:
                raise
        return ended[0] if ended else None

    def verify(guest):
        guest.command("lxe run --user /bin/true", 1800)
        after = state(guest)
        check(after["old"] == "0" and after["rights"] == "59999:700", f"not finished: {after}")
        check((after["files"], after["sum"]) == (before["files"], before["sum"]), f"files changed: {after}")

    whole = start_and(None)
    print(f"PASS {before['files']} files in {whole:.2f} s", flush=True)
    chance = random.Random(args.seed)
    shutil.copy(filled, disk)
    cuts = 0
    while cuts < args.cuts:
        delay = chance.uniform(0, whole)
        if start_and(delay) is None:
            cuts += 1
            print(f"cut {cuts} after {delay:.2f} s", flush=True)
        else:
            print("PASS the rest was finished before the next cut, all files are right", flush=True)
            shutil.copy(filled, disk)
    print(f"PASS the end after {cuts} cuts, {start_and(None):.2f} s", flush=True)


if __name__ == "__main__":
    main()
