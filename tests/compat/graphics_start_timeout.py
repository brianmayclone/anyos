# SPDX-License-Identifier: MIT
"""The model's Windows service sleeps instead of registering a driver."""
import re
import time

from run import check


def exercise(guest, worker, moving, gears):
    command = "lxe gui --user /usr/bin/glxinfo -B"
    first = guest.command(command, expected_status=0, timeout=160)
    check(b"OpenGL renderer string: llvmpipe" in first, "first caller needs software GL")
    started = re.search(rb"\[(\d+)\] " + re.escape(worker) + rb" -> T(\d+) ", first)
    check(started, "the sleeping Windows service never started")
    client = re.search(rb"\[(\d+)\] lxe linux execve: tid=\d+ linux='/usr/bin/glxinfo'", first)
    check(client and 0 <= int(client[1]) - int(started[1]) < 20000, "caller blocked on service startup")
    print("first client after", int(client[1]) - int(started[1]), "ms", flush=True)
    data = guest.wait(rb"Graphics service: Vulkan is ready", timeout=85)
    exit_line = re.search(rb"\[(\d+)\] lxe exit: tid=" + started[2] + rb" parent=\d+ code=1 ", data)
    check(exit_line, "the sleeping service did not exit with status 1")
    elapsed = int(exit_line[1]) - int(started[1])
    check(29000 <= elapsed < 40000, f"startup cancellation after {elapsed} ms")
    check(b"the Windows driver does not work" in data[exit_line.end():],
          "no processor service after the failure")
    print("PASS cancelled Windows startup", started[2], elapsed, "ms", flush=True)
    guest.enter("lxe gui --user /usr/bin/glxgears -info")
    end = time.monotonic() + 80
    pixels = moving(guest, "cpu-after-timeout", lambda: end - time.monotonic(), gears)
    frames = guest.wait(rb"\d+ frames in [\d.]+ seconds", 50)
    guest.key("esc")
    guest.wait(guest.done, 30)
    check(b"llvmpipe" in frames and b"zink (" not in frames, "expected software GL")
    check(guest.log.read_bytes().count(worker) == 1, "unexpected retry of Windows service")
    print("PASS software gears", pixels, "changed pixels", flush=True)
