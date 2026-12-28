"""Pipelines in the graphical terminal: errors of every program are shown and
stay out of the input of the next one, Ctrl+C ends all programs, and no program
goes on when the next one has ended."""
import re
import subprocess
import time
from pathlib import Path

from common_base import DISK, ROOT, overlay
from linux_gui import boot, parser
from overlay_files import inject_esp_kernel
from run import check

PROGRAMS = ["Applications/Terminal.app/Terminal", "System/bin/sh", "System/bin/lxe", "System/bin/wxe",
            "System/bin/yes",
            "Libraries/libanyui.so", "Libraries/libcompositor.dlib", "System/compositor/compositor"]
FLOOD = b"""#!/bin/sh
i=0
while [ $i -lt 3000 ]; do
    echo "line $i of the errors, long enough to fill every pipe on the way, which holds 64 KiB or so" >&2
    i=$((i + 1))
done
echo output
"""
# Writers without an end, the second one asks for the error.
FOREVER = b"while :; do echo line; done\n"
IGNORES = b"trap '' PIPE\nwhile echo line; do :; done 2>/dev/null\necho stopped >&2\n"
# So many pipelines must not leave a pipe behind.
SHORT = 100
WINDOWS = "/System/var/wxe/drive_c/Users/Public/"


def main():
    args = parser().parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True)
    disk = args.output / "test.qcow2"
    files = [(args.build / "sysroot" / name, "/" + name) for name in PROGRAMS]
    for name, text in [("flood.sh", FLOOD), ("complain.sh", b"echo 'something is missing' >&2\n"),
                       ("forever.sh", FOREVER), ("ignores.sh", IGNORES),
                       ("where.sh", b"if [ -t 2 ]; then echo terminal; else echo file; fi >&2\n")]:
        script = args.output / name
        script.write_bytes(text)
        files.append((script, "/System/var/lxe/rootfs/opt/" + name))
    short = args.output / "short.sh"
    short.write_text("/System/bin/yes | /System/bin/head -n 1 > /dev/null\n" * SHORT)
    files.append((short, "/short.sh"))
    writers = [args.output / f"writer{bits}.exe" for bits in (64, 32)]
    subprocess.run([Path(__file__).with_name("build-pe-unread-output.sh"), *writers], check=True)
    files += [(writer, WINDOWS + writer.name) for writer in writers]
    base = (ROOT / "current").resolve(strict=True)
    if args.kernel:
        files.append((args.kernel.resolve(strict=True), "/System/kernel.bin"))
    overlay(base, disk, files)
    if args.kernel:
        inject_esp_kernel(base / DISK, disk, args.kernel)
    with boot(args, disk, fresh=True, online=False) as guest:
        def left():
            """Programs of a pipeline that still run"""
            guest.enter("/System/bin/ps ax")
            running = guest.wait(rb"TID +PPID[\s\S]*?\n *Total: \d+")
            return [line for line in running.splitlines()
                    if re.search(rb"(Blocked|Ready|Running) +(sleep|lxe|cat|yes|sh|dash|head)\b", line)]

        for what, writer in [("native", "/System/bin/yes line"), ("Linux", "lxe run /bin/sh /opt/forever.sh"),
                             ("Linux, without SIGPIPE,", "lxe run /bin/sh /opt/ignores.sh"),
                             ("second", "/System/bin/yes line | /System/bin/cat")]:
            # The Terminal stays, while `sh -c` would take its programs with it.
            guest.enter(f"{writer} | /System/bin/head -n 1")
            time.sleep(4)
            check(not left(), f"{what}: goes on without a reader: {left()}")
            print("PASS a", what, "program ends when nobody reads")
        guest.enter("lxe run /bin/sh /opt/ignores.sh 2> /stopped | /System/bin/head -n 1")
        time.sleep(4)
        guest.enter("/System/bin/cat /stopped")
        guest.wait(rb"\nstopped\r?\n[\s\S]*?lxe exit: ", 20)

        for bits in (64, 32):
            guest.enter(f"wxe run {WINDOWS}writer{bits}.exe 2> /writer{bits} | /System/bin/head -n 1")
            time.sleep(8)
            guest.enter(f"/System/bin/cat /writer{bits}")
            guest.wait(rb"\nwindows writer 0109\r?\n[\s\S]*?lxe exit: ", 20)
            print("PASS a", bits, "bit Windows program gets the error")

        def pipes():
            guest.enter("/System/bin/pipes")
            return int(re.search(rb"Total: (\d+) pipe", guest.wait(rb"Total: \d+ pipe[\s\S]*?lxe exit: "))[1])

        before = pipes()
        guest.enter("/System/bin/sh /short.sh; /System/bin/echo all are done")
        guest.wait(rb"\nall are done[\s\S]*?lxe exit: ", 180)
        after = pipes()
        check(after <= before, f"{SHORT} pipelines left {after - before} pipes")
        print("PASS pipelines leave no pipe behind")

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
        for where, target in [(b"terminal", ""), (b"file", "2> /where")]:
            shown = guest.command(f"/System/bin/sh -c 'lxe run /bin/sh /opt/where.sh | /System/bin/cat' {target}")
            shown = guest.command("/System/bin/cat /where") if target else shown
            check(where in [line.strip() for line in shown.splitlines()], f"errors in a {where.decode()} look different")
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
        check(not left(), f"still running after Ctrl+C: {left()}")
        print("PASS Ctrl+C ends every program")

        # A service is not a program of the pipeline: it writes into the void
        # after its Terminal, without an end. Without a network it reports a
        # failure again and again. This closes the Terminal, so it comes last.
        guest.command("/System/bin/svc stop ntpd")
        guest.enter("/System/bin/svc start ntpd")
        service = guest.wait(rb"spawn: '/System/bin/ntpd' -> T(\d+)[\s\S]*?ntpd: sync failed", 60)
        service = re.search(rb"/ntpd' -> T(\d+)", service)[1]
        guest.key("alt-f4")
        rest = guest.wait(rb"ntpd: sync failed", 120) + guest.wait(rb"ntpd: sync failed", 120)
        check(b"tid=" + service + b" " not in rest, "the service ended with its Terminal")
        print("PASS a service outlives the Terminal that started it")


if __name__ == "__main__":
    main()
