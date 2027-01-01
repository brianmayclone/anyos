# SPDX-License-Identifier: MIT
"""One model boot, first graphics service registration, no other clients."""
import re
import time

from run import check


def waited_for_probe(data, program):
    session = re.search(rb"lxe linux execve: tid=(\d+) linux='/usr/local/bin/lxe-tray-session'", data)
    check(session, "session helper did not start")
    launch = b"lxe linux execve: tid=" + session[1] + b" linux='" + program + b"'"
    before, found, _ = data[session.end():].partition(launch)
    check(found, "missing client exec")
    # Sound and tray are independent children. Only the probe is waited for.
    return b"wait4: ok tid=" + session[1] + b" child=" in before


def exercise(guest, output, worker, moving, gears):
    def info(label, command, expected):
        data = guest.command(command, expected_status=0, timeout=185)
        (output / (label + ".log")).write_bytes(data)
        check(b"OpenGL renderer string: " + expected in data, f"wrong renderer in {label}")
        return data

    def animate(label, via_card):
        guest.enter("lxe gui --user /usr/bin/glxgears -info")
        cutoff = time.monotonic() + 65
        pixels = moving(guest, label, lambda: cutoff - time.monotonic(), gears)
        frames = guest.wait(rb"\d+ frames in [\d.]+ seconds", 40)
        guest.key("esc")
        guest.wait(guest.done, 30)
        if via_card:
            check(b"zink (Virtio-GPU Venus (" in frames, "gears after restart")
        else:
            check(b"llvmpipe" in frames and b"zink (" not in frames and worker not in frames,
                  "expected software gears with no service work")
        print(label, pixels, "changed pixels", flush=True)

    normal = "lxe gui --user /usr/bin/glxinfo -B"
    # Register the model service without warming the GL session cache.
    vulkan = guest.command("lxe vulkan", expected_status=0, timeout=160)
    check(b"Graphics service: Vulkan is ready" in vulkan, "no initial registration")
    # Only the probe sees the stalling libGL. Remove the alternate search
    # path before executing glxinfo.
    deadline = info("deadline",
                    "lxe gui --user --software /usr/bin/env -u LIBGL_ALWAYS_SOFTWARE "
                    "LXE_GL_ONLY=1 LXE_TRY_ZINK=1 LXE_ZINK_SERVICE=1 LD_LIBRARY_PATH=/opt/stuck "
                    "/usr/local/bin/lxe-tray-session /usr/local/bin/lxe-tray-session "
                    "/usr/bin/env -u LD_LIBRARY_PATH /usr/bin/glxinfo -B",
                    b"llvmpipe")
    check(b"PROBE_STUCK" in deadline and b"Zink unavailable" in deadline, "missing stall")
    # The private libGL must not poison the normal cache. Exercise a
    # failed context separately using an unavailable X display.
    failure = guest.command("lxe gui --user --software /usr/bin/env -u LIBGL_ALWAYS_SOFTWARE "
                            "LXE_GL_ONLY=1 LXE_TRY_ZINK=1 LXE_ZINK_SERVICE=1 DISPLAY=:999 "
                            "/usr/local/bin/lxe-tray-session "
                            "/bin/sleep 0", expected_status=0)
    check(b"Zink unavailable" in failure, "no separate check after private libGL")
    cached = info("cached", normal, b"llvmpipe")
    check(b"Zink unavailable" not in cached and worker not in cached, "unnecessary retry")
    check(not waited_for_probe(cached, b"/usr/bin/glxinfo"), "repeated failed probe")
    animate("cached-gears", False)
    # The kernel retires the idle service after 120 seconds of guest time.
    for cycle in (1, 2):
        log = guest.log.read_bytes()
        starts = log.split(b"Graphics service: starts with the Windows driver")
        check(len(starts) == cycle + 1, "unexpected service count")
        pid = re.search(re.escape(worker) + rb" -> T(\d+) ", starts[-1])
        check(pid, "missing Windows service process")
        guest.command("lxe run --user /bin/sleep 124", timeout=420, expected_status=0)
        check(b"lxe exit: tid=" + pid[1] + b" " in guest.log.read_bytes()[len(log):],
              "idle service did not exit")
        restarted = info(f"restart{cycle}", normal, b"zink")
        check(b"Graphics service: Vulkan is ready" in restarted, "no service restart")
        check(waited_for_probe(restarted, b"/usr/bin/glxinfo"), "no new probe")
        repeated = info(f"repeated{cycle}", normal, b"zink")
        check(not waited_for_probe(repeated, b"/usr/bin/glxinfo"), "repeated successful probe")
        print("PASS idle restart", cycle, "after exit of", int(pid[1]), flush=True)
    animate("restarted-gears", True)
    print("PASS service lifetime", flush=True)
