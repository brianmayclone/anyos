"""Pipelines in the graphical terminal: errors of every program are shown and
stay out of the input of the next one, and Ctrl+C ends all programs."""
import re
import time

from common_base import DISK, ROOT, overlay
from linux_gui import boot, parser
from overlay_files import inject_esp_kernel
from run import check

PROGRAMS = ["Applications/Terminal.app/Terminal", "System/bin/sh", "System/bin/lxe",
            "Libraries/libanyui.so", "Libraries/libcompositor.dlib", "System/compositor/compositor"]
FLOOD = b"""#!/bin/sh
i=0
while [ $i -lt 3000 ]; do
    echo "line $i of the errors, long enough to fill every pipe on the way, which holds 64 KiB or so" >&2
    i=$((i + 1))
done
echo output
"""


def main():
    args = parser().parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True)
    disk = args.output / "test.qcow2"
    files = [(args.build / "sysroot" / name, "/" + name) for name in PROGRAMS]
    for name, text in [("flood.sh", FLOOD), ("complain.sh", b"echo 'something is missing' >&2\n")]:
        script = args.output / name
        script.write_bytes(text)
        files.append((script, "/System/var/lxe/rootfs/opt/" + name))
    base = (ROOT / "current").resolve(strict=True)
    if args.kernel:
        files.append((args.kernel.resolve(strict=True), "/System/kernel.bin"))
    overlay(base, disk, files)
    if args.kernel:
        inject_esp_kernel(base / DISK, disk, args.kernel)
    with boot(args, disk, fresh=True, online=False) as guest:
        for what, failing in [("native", "/System/bin/cat /missing"), ("Linux", "lxe run /bin/sh /opt/complain.sh")]:
            # The status of a pipeline is the one of its last program.
            guest.command(f"/System/bin/sh -c '{failing} | /System/bin/wc -c' > /shown 2> /errors")
            lines = guest.command("/System/bin/cat /shown").splitlines()
            check(b"0" in [line.strip() for line in lines], f"{what}: errors got into the next program: {lines[-8:]}")
            lines = guest.command("/System/bin/cat /errors").splitlines()
            check(any(b"missing" in line and b"spawn" not in line for line in lines),
                  f"{what}: the error was not shown: {lines[-8:]}")
            print("PASS errors of a", what, "program")

        def count(line):
            """What `wc -c` at the end of a pipeline says"""
            guest.command(f"/System/bin/sh -c '{line}' > /shown")
            shown = guest.command("/System/bin/cat /shown").splitlines()
            return [int(part) for part in (piece.strip() for piece in shown) if part.isdigit()]

        failing = "/System/bin/cat /missing"
        check(count(f"{failing} 2>&1 | /System/bin/wc -c") > [0], "2>&1 did not send the errors on")
        check(count(f"{failing} 2>&1 >/output | /System/bin/wc -c") > [0], "2>&1 >file did not send the errors on")
        check(count("/System/bin/echo shown >&2 | /System/bin/wc -c") == [0], ">&2 sent the output on")
        check(count(f"{failing} 2>/errors | /System/bin/wc -c") == [0], "2>file: something got into the next program")
        check(b"missing" in guest.command("/System/bin/cat /errors"), "2>file: the file lacks the error")
        check(count(f"{failing} 2>/dev/null | /System/bin/wc -c") == [0], "2>/dev/null: something got through")
        print("PASS redirected errors in a pipeline")

        # What the shell itself gives: its output has no errors in it.
        value = "/System/bin/sh -c 'x=$(/System/bin/cat /missing); y=$(/System/bin/cat /missing | /System/bin/wc -c); /System/bin/echo =$x=$y='"
        check(re.search(rb"\n== *0 *=", guest.command(value)), "$(command) has errors in its value")
        guest.command("/System/bin/sh -c '/System/bin/echo $(/System/bin/echo x >> /ran; /System/bin/echo y)'")
        guest.command("/System/bin/sh -c '/System/bin/echo $(/System/bin/echo x >> /ran) | /System/bin/cat'")
        guest.command("/System/bin/sh -c 'cd $(/System/bin/echo x >> /ran; /System/bin/echo /System)'")
        ran = [line.strip() for line in guest.command("/System/bin/cat /ran").splitlines()].count(b"x")
        check(ran == 3, f"$(command) ran {ran} times in three lines")
        print("PASS $(command) runs once")
        guest.command(f"/System/bin/sh -c '{failing} | /System/bin/wc -c' > /only")
        check(b"missing" not in guest.command("/System/bin/cat /only"), "sh wrote errors to its output")
        print("PASS errors stay out of values and files")

        # The next program does not read, so only the way to the screen may fill up.
        guest.command("/System/bin/sh -c 'lxe run /bin/sh /opt/flood.sh | lxe run /bin/sleep 8' 2> /flood", 180)
        size = 3000 * len("line  of the errors, long enough to fill every pipe on the way, which holds 64 KiB or so") \
            + sum(len(str(i)) for i in range(3000))
        found = count("/System/bin/cat /flood | /System/bin/wc -c")
        check(found and found[-1] == size + 3000, f"flood: {found} bytes shown, {size + 3000} written")
        print("PASS many errors while the next program does not read")

        guest.enter("lxe run /bin/sleep 987 | /System/bin/cat")
        guest.wait(rb"spawn: '/System/var/lxe/rootfs/[a-z/]*sleep'")
        time.sleep(1)
        guest.key("ctrl-c")
        time.sleep(1)
        running = guest.command("/System/bin/ps")
        check(b"PPID" in running, "ps printed nothing")
        left = [line for line in running.splitlines() if re.search(rb"(Blocked|Ready|Running) +(sleep|lxe|cat)", line)]
        check(not left, f"still running after Ctrl+C: {left}")
        print("PASS Ctrl+C ends every program")


if __name__ == "__main__":
    main()
