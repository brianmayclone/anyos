#!/usr/bin/env python3
"""Boot a fresh anyOS UEFI disk, exercise WXE and Debian LXE, then cold-boot it again.

Run after ninja -C build image. Requires QEMU, OVMF, LLVM, a C compiler, static libxcb/libXau/libXdmcp, Debian mirror
access and about 5 GiB free. Uses the stock 1024x768 guest and DE keymap.
Logs and screenshots stay in a unique folder under build, never in sysroot.
"""
import argparse
import contextlib
import os
from pathlib import Path
import re
import secrets
import shutil
import socket
import subprocess
import tempfile
import time
import threading

try:
    from .serial_log import serial_log, stage_log_control
    from .serial_exit import bound_exit, launcher, launches
except ImportError:  # not imported as a part of the package
    from serial_log import serial_log, stage_log_control
    from serial_exit import bound_exit, launcher, launches

HERE = Path(__file__).resolve().parent
HELD_TIME = 1700000000  # Last change of the file in the test packages.


def stage_image(output, builder, *args):
    """Only publish a complete image. Keep the staging area on the same filesystem."""
    final = output / "guest.img"
    check(not final.exists() and not final.is_symlink(), "Use a fresh output directory for installation")
    with tempfile.TemporaryDirectory(dir=output, prefix=".image-") as tmp:
        work = Path(tmp)
        disk = work / "guest.img"
        builder(work / "sysroot", disk, *args)
        # Otherwise the first flush of the guest waits for the whole new image
        # and runs into the timeout of its disk driver on a busy host.
        with disk.open("rb") as image:
            os.fsync(image.fileno())
        # A concurrent installer must not replace another caller's disk.
        final.hardlink_to(disk)
    return final


def make_disk(build, work, pressure=False, self_host=None, xml_probe=False, tools=False):
    return stage_image(work, _build_disk, build, pressure, self_host, xml_probe, tools)


def _build_disk(root, disk, build, pressure, self_host, xml_probe=False, tools=False):
    work = disk.parent
    shutil.copytree(build / "sysroot", root, symlinks=True)
    subprocess.run([HERE / "build-pe.sh", root / "System/bin/hello.exe"], check=True)
    subprocess.run([HERE / "build-pe32.sh", root / "System/bin/i386.exe"], check=True)
    subprocess.run([HERE / "build-pe-faults.sh", root / "System/bin"], check=True)
    subprocess.run([HERE / "build-pe-locks.sh", root / "System/bin/locks32.exe",
                    root / "System/bin/locks64.exe"], check=True)
    subprocess.run(["bash", HERE / "build-pe-pipe-wait.sh", root / "System/bin/pipes64.exe",
                    root / "System/bin/pipes32.exe"], check=True)
    subprocess.run(["bash", HERE / "build-pe-timer-wait.sh", root / "System/bin/timers64.exe",
                    root / "System/bin/timers32.exe"], check=True)
    drive = root / "System/var/wxe/drive_c"
    drive.mkdir(parents=True, exist_ok=True)
    subprocess.run(["bash", HERE / "build-pe-coreclr.sh", drive / "coreclr.exe"], check=True)
    subprocess.run(["bash", HERE / "build-pe-released.sh", drive / "released.exe"], check=True)
    subprocess.run(["bash", HERE / "build-pe-late-library.sh", drive / "late.exe"], check=True)
    if xml_probe:
        subprocess.run([HERE / "build-pe-xml.sh", root / "System/bin/xml.exe",
                        root / "System/bin/xml64.exe"], check=True)
    opt = root / "System/var/lxe/rootfs/opt"
    opt.mkdir(parents=True, exist_ok=True)
    # Two versions of a package whose file is in use during the update.
    for version, fill in ((1, b"a"), (2, b"b")):
        with tempfile.TemporaryDirectory() as folder:
            package = Path(folder)
            package.chmod(0o755)
            (package / "DEBIAN").mkdir()
            (package / "DEBIAN/control").write_text(
                f"Package: anyos-held\nVersion: {version}\nArchitecture: amd64\n"
                "Maintainer: anyOS\nDescription: test\n")
            (package / "opt/held").mkdir(parents=True)
            (package / "opt/held/data").write_bytes(fill * (3 << 20))
            os.utime(package / "opt/held/data", (HELD_TIME, HELD_TIME))
            subprocess.run(["dpkg-deb", "--root-owner-group", "-Zxz", "--build", package,
                            opt / f"held{version}.deb"], check=True, stdout=subprocess.DEVNULL)
    shutil.copyfile(HERE / "linux.sh", opt / "check.sh")
    shutil.copyfile(HERE / "tools.sh", opt / "tools.sh")
    shutil.copyfile(HERE / "planned_tasks.sh", opt / "planned_tasks.sh")
    shutil.copyfile(HERE / "linux_restart.sh", opt / "linux_restart.sh")
    shutil.copyfile(HERE / "linux_case_names.pl", opt / "linux_case_names.pl")
    (opt / "case-found").mkdir()  # as another program of anyOS leaves it
    (opt / "case-found/foo.~0~").write_text("L")
    subprocess.run(["cc", "-static", "-O2", HERE / "x11.c", "-lxcb", "-lXau",
                    "-lXdmcp", "-o", opt / "x11"], check=True)
    for name in ("linux_x11_fullscreen", "linux_x11_embed"):
        subprocess.run(["cc", "-static", "-O2", HERE / f"{name}.c", "-lxcb", "-lXau",
                        "-lXdmcp", "-o", opt / name], check=True)
    for app in ("events", "swap", "cow", "sched", "readcache", "exitgroup", "ptwalk",
                "linux_exec_shared", "linux_spawn_registers", "linux_crash_wait", "linux_crash_writers", "linux_foreground", "linux_terminal_keys", "linux_tty_nonblock", "linux_kill_fs", "linux_kill_group", "linux_wait_group",
                "linux_wait_signal", "linux_signal_sleep", "linux_itimer", "linux_posix_timer", "linux_rt_signal", "linux_epoll_edge", "linux_wakeups", "linux_user_folders", "linux_net_wakeups", "linux_proc_counters", "linux_thread_name",
                "linux_blocking_socket", "linux_connect_closed", "linux_reuse_address", "linux_socket_type", "linux_unix_datagram", "linux_sendfile", "linux_folder_rights", "linux_odd_names", "linux_path_race", "linux_rename_race", "linux_held_file", "linux_dual_stack", "linux_large_reserve", "linux_hard_link",
                "linux_sysv", "linux_shared_files", "linux_shared_view", "linux_shared_kill", "linux_release", "linux_random", "linux_bytes_left", "linux_proc_threads", "linux_heap_end", "linux_proc_signals", "linux_restart_io", "linux_socket_rename", "linux_nice", "linux_proc_command", "linux_proc_kinds", "linux_proc_fd_stat", "linux_nameless", "lxe_loopback", "linux_service", "linux_clock", "linux_rusage", "linux_pipe_size", "linux_replace_open", "linux_kept_file", "linux_shared_folder", "linux_short_waits", "linux_terminal_input", "linux_mlock", "linux_dontneed", "linux_unmap_race", "linux_pi_mutex", "linux_futex_wait", "linux_fork_priority", "linux_protection", "linux_sigfault", "linux_readdir_remove", "linux_memfd_private", "linux_userns_root", "linux_sandbox", "linux_no_access", "linux_open_truncate", "linux_main_stack", "linux_program_pages", "linux_write_apart", "linux_write_beside", "linux_append_apart", "linux_pwrite_shared", "linux_kvm_interrupts", "linux_kvm_memory",
                "linux_socket_names", "linux_many_sockets", "linux_fork_threads", "linux_fork_swap", "linux_fork_order", "linux_fork_snapshot", "linux_fork_dontneed",
                "linux_chown", "linux_record_lock", "linux_job_control", "linux_exit_leader", "linux_exit_threads", "linux_many_threads", "linux_vector_state",
                "linux_table_registers", "linux_fork_storm", "linux_dontfork", "linux_open_limit", "linux_case_new"):
        subprocess.run(["cc", "-static", "-O2", "-pthread", HERE / (app + ".c"), "-o", opt / app], check=True)
    # The memory layout of position-independent programs is another one.
    subprocess.run(["cc", "-static-pie", "-fPIE", "-O2", "-pthread", HERE / "linux_sysv.c",
                    "-o", opt / "linux_sysv_pie"], check=True)
    subprocess.run(["cc", "-static-pie", "-fPIE", "-O2", HERE / "linux_program_pages.c",
                    "-o", opt / "linux_program_pages_pie"], check=True)
    subprocess.run(["cc", "-static", "-no-pie", "-O2", HERE / "linux_large_heap.c",
                    "-o", opt / "linux_large_heap"], check=True)
    subprocess.run(["cc", "-m32", "-static", "-O2", "-nostdlib", "-ffreestanding", "-fno-pie", "-no-pie",
                    "-fno-stack-protector", HERE / "linux_wait_signal32.c", "-o", opt / "linux_wait_signal32"], check=True)
    subprocess.run(["cc", "-m32", "-static", "-O2", "-nostdlib", "-ffreestanding", "-fno-pie", "-no-pie",
                    "-fno-stack-protector", HERE / "linux_record_lock32.c", "-o", opt / "linux_record_lock32"], check=True)
    subprocess.run(["cc", "-m32", "-static", "-O2", "-nostdlib", "-ffreestanding", "-fno-pie", "-no-pie",
                    "-fno-stack-protector", HERE / "linux_open_limit32.c", "-o", opt / "linux_open_limit32"], check=True)
    for bits in ("", "32"):
        subprocess.run(["cc", *(["-m32"] if bits else []), "-static", "-O2", "-nostdlib", "-ffreestanding", "-fno-pie",
                        "-no-pie", "-fno-stack-protector", "-fno-builtin", HERE / "linux_shared_unmap.c",
                        "-o", opt / ("linux_shared_unmap" + bits)], check=True)
    repo = HERE.parents[1]
    for detailed, name in enumerate(("quiet", "loud")):
        stage_log_control(root, work, name, detailed)
    for bits in (32, 64):
        (root / f"System/etc/quiet-locks{bits}").write_text(
            f"quiet\nwxe run /System/bin/locks{bits}.exe > /tmp/locks{bits} && echo locks passed >> /tmp/locks{bits}\n"
            f"loud\ncat /tmp/locks{bits}\n")
    if pressure:
        # This guest has no network and so no Linux base with these folders.
        for folder in ("tmp", "var/tmp"):
            (opt.parent / folder).mkdir(parents=True, exist_ok=True)
        for name in ("swap", "shm", "private", "serial", "event", "pipe"):
            subprocess.run(["clang", "-O2", "-ffreestanding", "-fno-stack-protector", "-fno-pie",
                            "-mno-red-zone", "-I", repo / "include", "-c", HERE / f"native-{name}.c",
                            "-o", work / "native.o"], check=True)
            subprocess.run(["ld.lld", "-T", repo / "libs/stdlib/link.ld", "--oformat=binary",
                            work / "native.o", "-o", root / f"System/bin/{name}test"], check=True)
    if self_host:
        subprocess.run(["python3", HERE / "selfhost/stage.py", root], check=True)
    subprocess.run([HERE.parents[1] / "examples/compat/mosaic/build.sh", work / "mosaic"], check=True)
    shutil.copyfile(work / "mosaic/mosaic.exe", root / "System/bin/mosaic.exe")
    shutil.copyfile(work / "mosaic/mosaic", opt / "mosaic")
    with (work.parent / "mkimage.log").open("w") as log:
        subprocess.run([build / "buildsystem/mkimage", "--uefi", "--bootloader",
                        build / "bootx64.efi", "--kernel",
                        build / "kernel/x86_64-anyos/release/anyos_kernel.elf",
                        "--output", disk, "--image-size", "12288" if self_host else "8192" if tools else "6144",
                        "--sysroot", root],
                       stdout=log, check=True)


def terminal_input(guest):
    """The guest repeats a key if a busy host lets the desktop stand still
    before the release. Only then type everything again."""
    for attempt in range(3):
        start = guest.log.stat().st_size
        try:
            return type_terminal_input(guest)
        except TimeoutError:
            with guest.log.open("rb") as log:
                log.seek(start)
                stalls = re.findall(rb"\[compositor/input\] wait (\d+) ms before", log.read())
            if attempt == 2 or not any(int(ms) >= 300 for ms in stalls):
                raise
            print("typed again after the desktop stood still", stalls, flush=True)
            guest.enter("")
            time.sleep(5)


def type_terminal_input(guest):
    """Size of the window, whole lines, single keys and Ctrl+D."""
    def step(name):
        text = guest.wait(b"KEYS " + name.encode() + b"\r?\n", 30)
        time.sleep(.5)
        return text

    guest.enter("lxe run /opt/linux_terminal_input")
    size = re.search(rb"KEYS size (\d+) (\d+)", step("line"))
    check(size and size.groups() != (b"80", b"25"), "a program knows the size of the Terminal")
    guest.enter("ab")
    for name, key in (("enter", "ret"), ("raw-eof", "ctrl-d"), ("eof", "ctrl-d")):
        step(name)
        guest.key(key)
    step("done")
    # Nobody reads this until the program has ended.
    guest.enter("ls /tmp")
    guest.wait(b"linux_terminal_input: PASS", 20)
    guest.wait(guest.done, 20)
    guest.wait(guest.done, 20)  # of ls
    time.sleep(.65)


# These use programs of the Debian base, which the small guest does not install.
NEEDS_DEBIAN = ("linux_socket_rename", "linux_shared_folder")


def hidden_input(guest):
    """What a program in a Linux shell reads hidden never shows up."""
    def picture():
        path = guest.log.with_name("hidden-input.ppm")
        try:
            guest.send(f'screendump "{path}"')
            header, _, pixels = path.read_bytes().partition(b"\n255\n")
            check(header == b"P6\n1024 768", "the stock desktop shows the Terminal")
            # Right of the first column, where the cursor blinks
            return [pixels[3 * (1024 * y + 208):3 * (1024 * y + 820)] for y in range(250, 600)]
        finally:
            path.unlink(missing_ok=True)

    guest.enter("lxe run /bin/bash -c 'echo HIDDEN ready; read -s x; echo HIDDEN $x'")
    guest.wait(rb"HIDDEN ready\r?\n", 30)
    time.sleep(1)
    before = picture()
    guest.text("abcdef")
    time.sleep(1)
    check(picture() == before, "the Terminal shows hidden input")
    guest.key("ret")
    guest.wait(rb"HIDDEN abcdef\r?\n", 20)
    guest.wait(guest.done, 20)
    time.sleep(.65)


def check(condition, message):
    if not condition:
        raise RuntimeError(message)


def history_sizes(out, done):
    """Match direct writes and the shell's temporary file during replacement."""
    shell = re.search(rb"parent=(\d+) ", done)
    sizes = []
    directory = None
    for folder, name, pid, raw, read in re.findall(
            rb"path=(/[^\r\n]*?/|/)(\.anysh_history|\.copy-(\d+)-\d+) "
            rb"size=(\d+) (entry_dirty=false)?", out):
        size = int(raw)
        if name == b".anysh_history":
            # A replacement reads the old history before writing a sibling.
            directory = folder if read else None
        elif not shell or pid != shell[1] or folder != directory:
            continue
        elif size:
            directory = None
        if size:
            sizes.append(size)
    return sizes


class GuestLost(RuntimeError):
    """The guest ended or its kernel stopped, so nothing more can be checked."""


class Guest:
    def __init__(self, process, monitor, log, tcg):
        self.failures = []
        self.process, self.monitor, self.log = process, monitor, log
        self.delay = 0.18 if tcg else 0.105
        self.offset = 0
        self.history = 0  # size of the shell's saved commands
        self.monitor_lock = threading.RLock()
        self.response()

    def response(self):
        data = b""
        while not data.endswith(b"(qemu) "):
            chunk = self.monitor.recv(8192)
            check(chunk, "monitor disconnected")
            data += chunk
        return data

    def send(self, command):
        with self.monitor_lock:
            self.monitor.sendall((command + "\n").encode())
            return self.response()

    def start_preview(self):
        if __package__:
            from . import vm_preview
        else:
            import vm_preview
        vm_preview.start(self)

    def _check_panic(self, data):
        if re.search(rb"KERNEL PANIC|END PANIC|panicked at kernel/src/", data):
            raise GuestLost(f"kernel panic in {self.log}")

    def wait(self, pattern, timeout=90):
        deadline = time.monotonic() + timeout
        # A full self-hosting run can generate hundreds of MiB of serial
        # output. Scan only new data, retaining a tail for split markers.
        scan = self.offset
        while time.monotonic() < deadline:
            if self.process.poll() is not None:
                raise GuestLost("guest stopped")
            with self.log.open("rb") as f:
                f.seek(scan)
                buf = f.read()
                match = re.search(pattern, buf)
                end = match.end() if match else len(buf)
                self._check_panic(buf[:end])
                if match:
                    start = self.offset
                    self.offset = scan + end
                    f.seek(start)
                    return f.read(self.offset - start)
                scan += max(0, len(buf) - 1024)
            time.sleep(.2)
        raise TimeoutError(f"{pattern!r} in {self.log}")

    def key(self, key):
        self.send("sendkey " + key + " 50")
        # QEMU presses and releases one after the other, 50 ms each. If more keys
        # come than that, they wait, and with 1024 steps waiting it drops some:
        # after enough capital letters, Shift stays pressed.
        time.sleep(self.delay * (key.count("-") + 1))

    def allow(self):
        """Answer the question for the rights of an app. "Don't Allow" is
        selected, and nothing counts in the first half second."""
        time.sleep(1)
        self.key("tab")
        self.key("ret")

    def enter(self, text):
        self.text(text)
        if getattr(self, "_submitting", False):
            # Typing may take seconds. No spawn before Return belongs to it.
            self._skip_unread()
        self.key("ret")

    def text(self, text):
        keys = {"@": "alt_r-q", "{": "alt_r-7", "}": "alt_r-0", " ": "spc", ".": "dot", "/": "shift-7", "-": "slash", "_": "shift-slash",
                "+": "bracket_right", ":": "shift-dot", ";": "shift-comma", ",": "comma", "'": "shift-backslash", "|": "alt_r-less", "~": "alt_r-bracket_right", "[": "alt_r-8", "]": "alt_r-9", "\\": "alt_r-minus", "#": "backslash", "*": "shift-bracket_right", "?": "shift-minus", "=": "shift-0", "&": "shift-6", "!": "shift-1", "$": "shift-4", "%": "shift-5", "(": "shift-8", ")": "shift-9", '"': "shift-2", ">": "shift-less", "<": "less", "y": "z", "z": "y"}
        for char in text:
            self.key("shift-" + keys.get(char.lower(), char.lower()) if char.isascii() and char.isupper() else keys.get(char, char))

    def wait_login_ready(self, timeout=90):
        # The picker and returning-user panel share the fullscreen surface.
        # Neither an avatar colour nor its position is a stable signal. Use
        # first presentation for older images or interleaved COM1 messages.
        self.wait(rb"login: ui ready|first_present tid=[\s\S]{0,256}?\d+ win=\d+ size=1024x768", timeout)

    def login(self, reboot, *, boot_keys=("v",), standard_user=False):
        self.wait(rb"\[UEFI\] Framebuffer:")
        time.sleep(1)
        for key in boot_keys:
            self.key(key)
        self.wait_login_ready()
        time.sleep(.6)
        if not reboot:
            if standard_user:
                # The first Down focuses root, the second selects UID 1000.
                self.key("down")
                self.key("down")
            self.key("right")
            time.sleep(.5)
        # Startup logs can interleave with the first compositor message.
        done = (rb"(?:authentication complete, uid=|identity switched to uid=|authenticated as \w+\(uid=)1000\b" if standard_user else
                rb"authenticated as root|authentication complete, uid=0|dock: screen_size=")
        # The login ignores Enter until the field is in place, on a busy host for seconds.
        for attempt in range(3):
            self.key("ret")
            try:
                self.wait(done, 12 if attempt < 2 else 60)
                break
            except TimeoutError:
                if attempt == 2:
                    raise
        self.start_preview()
        time.sleep(3.5)
        if not standard_user:
            self.open_terminal()

    def open_terminal(self, attempts=8):
        # Runner scans the installed applications before creating its input
        # field. On a busy guest that takes seconds. Wait for the first frame
        # and tolerate interleaved kernel output on the shared serial port.
        # The desktop misses the key while it sets up its very first session.
        # Runner clamps the screen width minus 40 to 240..580 pixels.
        # The display can change after login (e.g. 320x200 on the GPU model).
        size = rb"\bsize=(?:2[4-9]\d|[34]\d\d|5[0-7]\d|580)x64\b"
        field = rb"first_present tid=[\s\S]{0,256}?" + size
        for attempt in range(attempts):
            self.key("alt-r")
            try:
                self.wait(field, 15)
                break
            except TimeoutError:
                if attempt == attempts - 1:
                    raise
        time.sleep(.2)
        # The field can appear before it has the keyboard. Type again then.
        # Two processors can write into the line of the kernel at once. The
        # session host then still names the thread.
        started = (rb"(?:spawn: '/Applications/Terminal\.app(?:/Terminal)?' -> T"
                   rb"|\[sessionhost/launch\] done tid=)(\d+)[ \r\n]")
        for attempt in range(3):
            # A window of the first session that opens later takes the keyboard,
            # and the field closes. This happens while the disk is slow.
            shown = re.findall(rb"create_window tid=(\d+) win=\d+ " + size, self.log.read_bytes())
            if attempt and shown and rb"lxe exit: tid=" + shown[-1] + rb" " in self.log.read_bytes():
                self.key("alt-r")
                time.sleep(3)
            elif attempt:
                self.key("ctrl-a")
            self.enter("terminal")
            try:
                result = self.wait(started, 10 if attempt < 2 else 40)
                break
            except TimeoutError:
                if attempt == 2:
                    raise
        tid = re.search(started, result)[1]
        try:
            self.wait(rb"first_present tid=" + tid + rb"\b|win=\d+ size=640x400", 5)
        except TimeoutError:
            # Kernel and compositor sometimes print interleaved fragments of
            # first_present. Verify the 640x400 terminal background directly.
            ppm = self.log.with_name("terminal-ready.ppm")
            try:
                for _ in range(60):
                    self.send(f'screendump "{ppm}"')
                    frame = ppm.read_bytes()
                    if (frame.startswith(b"P6\n1024 768\n255\n")
                            and frame.count(bytes((30, 30, 40))) > 180000):
                        break
                    time.sleep(.25)
                else:
                    raise
            finally:
                ppm.unlink(missing_ok=True)
        self.done = rb"lxe exit: tid=\d+ parent=" + tid + rb" code=0 "
        time.sleep(1)

    def finish_windows(self, expected, timeout=90):
        """Wait for the end of a Windows program. The shell gets its result."""
        out = self.wait(self.done.replace(b"code=0 ", rb"code=\d+ "), timeout)
        check(re.search(rb"wxe run: process \d+ exited with %d\b" % expected, out)
              and re.search(self.done.replace(b"code=0 ", b"code=%d " % expected), out),
              f"the program or wxe run did not end with {expected}, see {self.log}")
        return out

    def _skip_unread(self):
        """Discard stale output without losing a kernel panic."""
        try:
            start = self.log.stat().st_size
        except FileNotFoundError:
            if self.offset:
                raise
            start = 0  # Some serial writers create the file on the first write.
        if start > self.offset:
            with self.log.open("rb") as stream:
                stream.seek(self.offset)
                self._check_panic(stream.read(start - self.offset))
            self.offset = start

    def _command_exit(self, command, finished, timeout, repeated=None):
        """Keep the original serial bytes and consume only through this exit."""
        line, program = launcher(command)
        spawn = launches(program)
        self._skip_unread()
        self._submitting = True
        try:
            self.enter(line)
        finally:
            self._submitting = False
        start = self.offset
        deadline = time.monotonic() + timeout
        pattern = finished + b"|" + repeated if repeated else finished
        out = b""
        try:
            while True:
                block = self.wait(pattern, deadline - time.monotonic())
                if repeated and re.search(repeated, block):
                    break
                out += block
                result = bound_exit(out, spawn, finished, self.log)
                if result:
                    return out, result[0], False, result[2] if line == command else 0
        except TimeoutError:
            with self.log.open("rb") as stream:
                stream.seek(start)
                data = stream.read()
            self._check_panic(data)
            recovered = bound_exit(data, spawn, finished, self.log, recover=True)
            if recovered is None:
                raise
            status, end, begin = recovered
            self.offset = start + end
            print("interrupted launcher exit, status", status, flush=True)
            return data[:end], status, True, begin if line == command else 0

        print("typed again:", command, flush=True)
        time.sleep(1)
        return self._command_exit(command, finished, timeout)

    def command(self, command, timeout=90, *, expected_status=None):
        print(command, flush=True)
        finished = self.done.replace(b"code=0 ", rb"code=(\d+) ")
        # On a busy host the release of a key can come so late that the guest
        # repeats it. Then there is no such command, or another path than the
        # wanted one is missing.
        name = command.split()[0]
        windows = command.rsplit("&& ")[-1].startswith("wxe run ")
        repeated = rf"sys_spawn: FAILED path='/System/bin/(?!{re.escape(name)}')".encode() \
            + b"".join(re.escape(char).encode() + b"+" for char in name) + b"'"
        out, status, recovered, begin = self._command_exit(command, finished, timeout, repeated)
        path = command.split()[2] if command.startswith("lxe run /") else None
        missing = re.compile(rb"lxe run: cannot read '([^']*)'").search(out, begin) if path else None
        if not recovered and path and missing and not missing[1].endswith(b"/rootfs" + path.encode()):
            print("typed again:", command, flush=True)
            time.sleep(1)
            out, status, recovered, begin = self._command_exit(command, finished, timeout)
        # The shell saves what it was given. A longer history than expected
        # proves that a key arrived twice.
        sizes = history_sizes(out, self.done)
        before = sizes[-2] if len(sizes) > 1 else self.history
        extra = sizes[-1] - before - len(launcher(command)[0].encode()) - 1 if sizes and before else 0
        if (not recovered and status != (expected_status or 0) and extra > 0
                and not (windows and out.find(b"exited with", begin) >= 0)):
            print(f"typed again ({extra} keys too many):", command, flush=True)
            time.sleep(1)
            out, status, recovered, begin = self._command_exit(command, finished, timeout)
            sizes = history_sizes(out, self.done) or sizes
        self.history = sizes[-1] if sizes else 0
        # A late WXE report or error before the launch is stale as well.
        if windows and "&& " in command:
            # A failed cd skips wxe. Never use an old program's status
            # as the expected result of the shell's status reporter.
            stage = launches("wxe").search(out)
            windows = stage is not None
            if stage:
                begin = stage.start()
        # A Windows program names its result, and the shell has to get the
        # same one. The caller checks whether it is the right result.
        ended = re.compile(rb"wxe run: process \d+ exited with (\d+)").findall(out, begin) \
            if windows and expected_status is None else []
        expected_status = int(ended[-1]) if ended else expected_status or 0
        check(status == expected_status,
              f"{command} returned {status}, expected {expected_status}, see {self.log}")
        if status == 0 or ended:
            check(out.find(b"[FATAL]", begin) < 0 and out.find(b"[ERROR]", begin) < 0,
                  f"{command} failed, see {self.log}")
        time.sleep(.65)
        return out

    @contextlib.contextmanager
    def step(self, what):
        """One check. A failure is noted for the end, and the run goes on."""
        try:
            yield
        except GuestLost:
            raise
        except (RuntimeError, TimeoutError) as error:
            self.failures.append(f"{what}: {error}")
            print(f"FAILED {what}: {error}", flush=True)
            if isinstance(error, TimeoutError):
                self.open_terminal()  # The old one still waits for the program.
            time.sleep(1)

    def passes(self, marker, command, what, timeout=90, **options):
        with self.step(what):
            check(marker in self.command(command, timeout, **options), f"{command}: no {marker.decode()}, see {self.log}")

    def linux_status(self):
        out = self.command("lxe run /opt/missing_test+y", expected_status=1)
        check(b"failed to start" in out and b"missing_test+y" in out, "missing ELF launch")
        out = self.command("lxe run /opt/missing_test+y 2>/tmp/lxe-errors", expected_status=1)
        check(b"failed to start" not in out and b"cannot read" not in out, "lxe writes errors to the output")
        # The exec replacement in exitgroup.c exits with 70 + EXEC.
        out = self.command("lxe run /opt/exitgroup replaced", expected_status=75)
        check(b"exited with status 75" in out, "Linux child status")

    def windows(self):
        # Programs begin in their own folder, and nobody writes to /System/bin.
        out = self.command("cd /System/var/wxe/drive_c && wxe run /system/bin/hello.exe")
        marker = re.search(rb"WXE_OK pid=(\d+)", out)
        status = re.search(rb"wxe run: process (\d+) exited with 37", out)
        check(marker and status and int(marker[1]) == int(status[1]), "PE test failed")
        for abi in (32, 64):
            check(f"WXE{abi}_DEBUG_A".encode() in out and f"WXE{abi}_DEBUG_W_Ω".encode() in out,
                  f"PE{abi} ANSI or Unicode debug output missing from verbose serial log")
        dll = self.command("wxe run /system/bin/tls.exe")
        check(re.search(rb"wxe run: process \d+ exited with 43", dll), "DLL/TLS/event test failed")
        for arg, expected in (("", 57), ("unhandled", 0xE0123456),
                              ("noncontinuable", 0xC0000025), ("cpp", 0xE06D7363),
                              ("delay", 0xC06D007F), ("module", 0xC06D007E),
                              ("ordinal", 0xC06D007F), ("badptr", 0xC06D007F),
                              ("path", 0xC06D007F), ("forged", 0xE06D7363)):
            eh = self.command(("wxe run /system/bin/exceptions.exe " + arg).rstrip())
            result = re.search(rb"wxe run: process \d+ exited with (\d+)", eh)
            check(result and int(result[1]) == expected, f"Win64 exception test {arg!r} failed")
            if expected != 57:
                check(f"WXE64: unhandled exception {expected:#x}".encode() in eh,
                      f"missing Win64 exception status for {arg}")
            if arg in ("cpp", "forged"):
                check(b" C++ stage " in eh, f"missing C++ failure stage for {arg}")
            if arg == "cpp":
                check(b" C++ type .H\n" in eh.replace(b"\r", b""), "missing integer throw type")
            elif arg == "forged":
                check(b" C++ type " not in eh, "malformed C++ metadata in diagnostics")
            detail = {"delay": b"example.dll!LoadIt", "module": b"example.dll",
                      "ordinal": b"example.dll!#218"}.get(arg)
            if detail:
                check(b" delay import " + detail + b"\n" in eh.replace(b"\r", b""),
                      f"missing Win64 delay import for {arg}")
            else:
                check(b" delay import " not in eh, f"unexpected Win64 import name for {arg}")
        # The last fault is deliberate and must still end the process.
        for bits in (64, 32):
            faults = self.command(f"wxe run /system/bin/faults{bits}.exe")
            if b"faults passed" not in faults:
                # A line of the log can stand in the middle of the words.
                faults = self.command(f"wxe run /system/bin/faults{bits}.exe")
            result = re.search(rb"wxe run: process \d+ exited with (\d+)", faults)
            check(b"faults passed" in faults and result and int(result[1]) == 0xC0000005,
                  f"PE{bits} processor exception or stack overflow test failed")
        for bits in (32, 64):
            # The detailed log goes through the serial port, and the picture of
            # the machine stops that for up to a tenth of a second. The test
            # measures waits, so it runs without the log. In a file there is only
            # what the program says, and `&&` stands for its result.
            locks = self.command(f"sh /System/etc/quiet-locks{bits}")
            check(b"cannot start" not in locks, "the detailed log could not be turned off and on")
            check(re.search(rb"\nlate 0\r?\nlocks passed\r?\n", locks), f"PE{bits} locks and waits failed")
            pipes = self.command(f"wxe run /system/bin/pipes{bits}.exe")
            check(re.search(rb"wxe run: process \d+ exited with 0\b", pipes), f"PE{bits} pipes failed")
        released = self.command("wxe run /System/var/wxe/drive_c/released.exe")
        check(b"released memory passed" in released and re.search(rb"wxe run: process \d+ exited with 0\b", released),
              "memory that threads give back failed")
        services = self.command("wxe run /System/var/wxe/drive_c/coreclr.exe")
        check(b"coreclr services passed" in services and re.search(rb"wxe run: process \d+ exited with 0\b", services),
              "services of CoreCLR and the .NET SDK failed")
        late = self.command("wxe run /System/var/wxe/drive_c/late.exe")
        check(b"late library passed" in late and re.search(rb"wxe run: process \d+ exited with 0\b", late),
              "a large library that is loaded page by page failed")
        pe32 = self.command("wxe run /system/bin/i386.exe alpha beta")
        check(b"WXE32_I386_OK" in pe32 and re.search(rb"wxe run: process \d+ exited with 32", pe32),
              "PE32 compatibility mode, TLS or runtime test failed")
        surfaces = self.command("wxe run /system/bin/i386.exe multi")
        check(re.search(rb"wxe run: process \d+ exited with 79\b", surfaces),
              "PE32 UI thread isolation, focus, deferred layout or teardown failed")
        labels = self.command("wxe run /system/bin/i386.exe labels")
        check(re.search(rb"wxe run: process \d+ exited with 90\b", labels),
              "PE32 SysLink measurement, text or item query failed")
        labels64 = self.command("wxe run /system/bin/hello.exe labels")
        check(re.search(rb"wxe run: process \d+ exited with 90\b", labels64),
              "Win64 SysLink measurement, metadata or control lifetime failed")
        with self.log.open("rb") as boot_log:
            firmware = re.search(rb"SMBIOS: installed system memory (\d+) KiB", boot_log.read(512 * 1024))
        memory = re.search(rb"WXE32_RAM_KIB=([0-9a-f]{16})", pe32)
        if firmware:
            check(memory and int(memory[1], 16) == int(firmware[1]), "PE32 installed RAM differs from SMBIOS")
        # The guest's own httpd serves a known missing path. Check response
        # status, header sizes and body framing without an external endpoint.
        # The web server is off until someone starts it.
        self.command("svc start httpd")
        for executable in ("i386", "hello"):
            http = self.command(f"wxe run /system/bin/{executable}.exe http")
            check(re.search(rb"wxe run: process \d+ exited with 0\b", http),
                  f"{executable} WinHTTP loopback exchange failed")
        lifetime = self.command("wxe run /system/bin/lifetime.exe")
        check(re.search(rb"wxe run: process \d+ exited with 63\b", lifetime),
              "Win64 child lifetime or inherited directory test failed")
        return int(marker[1])

    def screenshot(self, name):
        time.sleep(.65)
        path = self.log.with_name(f"{self.log.stem}-{name}.png")
        self.send(f'screendump "{path}" -f png')
        check(path.is_file(), f"missing screenshot {path}")

    def check_windows_dock(self, custom):
        # Stock desktop at 100%. The number of other running apps may
        # vary, so locate the tile by its interior and allow the bounce
        # animation to finish. Do not depend on the icon's absolute slot.
        path = self.log.with_name("windows-dock.ppm")
        try:
            for _ in range(12):
                self.send(f'screendump "{path}"')
                header, _, pixels = path.read_bytes().partition(b"\n255\n")
                check(header == b"P6\n1024 768" and len(pixels) == 1024 * 768 * 3,
                      "unexpected WXE Dock framebuffer")

                def rgb(x, y):
                    start = 3 * (1024 * y + x)
                    return pixels[start:start + 3]

                if custom:
                    # The PE32 template paints two adjacent 18x16 swatches
                    # through separate GDI+ contexts. Check both writes
                    # survived presentation, independently of dialog position.
                    # The stock hollow brush must preserve both interiors.
                    pen = b"\xef\x78\x16"
                    row = pen + b"\x14\x6d\xb4" * 18 + b"\x22\xc4\x85" * 18 + pen
                    if pixels.count(row) < 16:
                        time.sleep(.2)
                        continue
                for x in range(12, 1012):
                    if custom:
                        if (rgb(x + 10, 715) == b"\x00\x80\xff" and
                                rgb(x - 10, 736) == b"\x00\xff\x00" and
                                rgb(x + 10, 736) == b"\x12\x34\x56"):
                            return
                    # The stock icon: a light window with a blue square on the
                    # left and a darker title bar.
                    elif (min(rgb(x, 736)) > 190 and min(rgb(x + 18, 725)) > 190 and
                          rgb(x - 10, 736)[2] > 200 and rgb(x - 10, 736)[0] < 60 and
                          max(rgb(x, 712)) < 150):
                        return
                time.sleep(.2)
            if custom and pixels.count(row) < 16:
                raise AssertionError("missing PE32 GDI+ client pixels")
            raise AssertionError("missing PE icon" if custom else "missing WXE Dock tile")
        finally:
            path.unlink(missing_ok=True)

    def windows_dialogs(self):
        print("WXE MessageBoxW / MessageBoxA", flush=True)
        self.enter("wxe run /system/bin/dialog.exe")
        for key in ["ret", "esc"]:
            self.wait(rb"first_present tid=\d+ win=\d+ size=432x126")
            self.screenshot("windows-" + key)
            self.check_windows_dock(custom=False)
            self.key(key)
        self.finish_windows(42)  # both button numbers
        time.sleep(.75)
        print("WXE i386 MessageBoxW", flush=True)
        self.enter("wxe run /system/bin/i386.exe dialog")
        self.wait(rb"first_present tid=\d+ win=\d+ size=432x126")
        self.screenshot("windows-i386")
        self.check_windows_dock(custom=False)
        self.key("esc")
        self.finish_windows(33)
        time.sleep(.75)
        print("WXE i386 dialog resources and controls", flush=True)
        self.enter("wxe run /system/bin/i386.exe template")
        self.wait(rb"first_present tid=\d+ win=\d+ size=456x176")
        self.screenshot("windows-i386-template")
        self.check_windows_dock(custom=True)
        self.key("esc")
        out = self.finish_windows(34)
        check(re.search(rb"first_present tid=\d+ win=\d+ size=360x124", out),
              "incorrect standard or extended PE32 dialog result")

    def gui(self, lxe_only=False):
        if not lxe_only:
            self.windows_dialogs()
        time.sleep(.75)
        print("LXE XCB", flush=True)
        self.enter("lxe gui /opt/x11")
        self.wait(rb"first_present tid=\d+ win=\d+ size=432x232")
        self.screenshot("linux-before")
        self.key("ret")
        self.screenshot("linux-after")
        self.key("spc")
        out = self.wait(self.done)
        check(b"XCB_OK" in out and b"[ERROR]" not in out, "X11 client failed")
        time.sleep(.75)
        # The exit status says that it passed. Kernel messages can interrupt
        # the text on the serial line.
        self.passes(b"x11-embed: PASS", "lxe gui /opt/linux_x11_embed", "windows inside those of other connections")
        out = self.command("lxe gui /opt/linux_x11_fullscreen")
        check(b"Crash Report" not in out,
              "closing a full-screen window failed")
        time.sleep(.75)

        for platform, command, path in [
                ("windows", "wxe run /system/bin/mosaic.exe", b"wxe/drive_c/mosaic.bmp"),
                ("linux", "lxe gui /opt/mosaic", b"lxe/rootfs/tmp/mosaic.bmp")]:
            if lxe_only and platform == "windows":
                continue
            print(command, flush=True)
            self.enter(command)
            self.wait(rb"first_present tid=\d+ win=\d+ size=800x552")
            time.sleep(1.5)
            self.screenshot("editor-" + platform)
            self.key("g")
            time.sleep(1)
            self.key("s")
            self.wait(re.escape(path) + rb" size=20022 ")
            self.screenshot("saved-" + platform)
            self.key("esc")
            out = self.wait(self.done)
            if platform == "windows":
                check(re.search(rb"wxe run: process \d+ exited with 0", out), "PE editor failed")
            else:
                check(b"MOSAIC_EXIT" in out and b"[ERROR]" not in out, "X11 editor failed")
            time.sleep(.8)

    def bootstrap(self):
        print("lxe init", flush=True)
        self.enter("lxe init")
        out = self.wait(rb"New password:", 1800)
        # wget can recover an interrupted package transfer. Check the completed
        # bootstrap and the actual loader cache, independently of prior retries.
        after = out.partition(b"bootstrap complete")[2]
        check(b"ld.so.cache~" in after and b"exited with status" not in after,
              "Debian bootstrap or ldconfig failed")
        # Password is for this disposable Linux rootfs only.
        password = secrets.token_hex(10)
        self.enter(password)
        self.wait(rb"Retype new password:")
        self.enter(password)
        check(b"root password configured" in self.wait(self.done), "passwd failed")
        time.sleep(1)


def boot(args, disk, reboot, *, swap_error_lba=None, built_image=False):
    name = "selfhost-boot" if built_image else ("reboot" if reboot else "install")
    log = disk.parent / (name + ".log")
    errors, failures = _boot(args, disk, reboot, name, log, swap_error_lba, built_image)
    # The earlier snapshot deliberately excludes crash probes. A spin timeout
    # is never expected, even during those probes or while draining the UART.
    if b"SPIN TIMEOUT" not in errors:
        with log.open("rb") as lines:
            if any(_spin_timeout(line) for line in lines):
                errors.append(b"SPIN TIMEOUT")
    if not built_image:
        print(f"{name} functional checks: {len(failures)} failed, diagnostics {errors!r}", flush=True)
    return errors + [f"{name}: {failure}" for failure in failures]


def _boot(args, disk, reboot, name, log, swap_error_lba, built_image):
    with tempfile.TemporaryDirectory() as tmp, serial_log(log) as serial:
        path = str(Path(tmp) / "monitor")
        cpu = (["-cpu", "qemu64,+sse3,+ssse3,+sse4.1,+sse4.2,+popcnt"] if args.tcg
               else ["-enable-kvm", "-cpu", "host"])
        mem = "768M" if args.pressure else ("6144M" if args.self_host and not built_image else "4096M")
        drive = str(disk)
        if swap_error_lba is not None:
            # One transient EIO in each direction on a known private page.
            # Only the disposable pressure disk is wrapped in blkdebug.
            cfg = disk.parent / "swap-faults.cfg"
            cfg.write_text("".join(
                f'[inject-error]\nevent = "{op}_aio"\nerrno = "5"\n'
                f'sector = "{swap_error_lba}"\nonce = "on"\nimmediately = "off"\n\n'
                for op in ("write", "read")))
            drive = f"blkdebug:{cfg}:{disk},werror=report,rerror=report"
        cmd = [args.qemu, *cpu, "-m", mem, "-smp", "4", "-display", "none", "-vga", "std",
               "-drive", f"if=pflash,format=raw,readonly=on,file={args.ovmf}",
               # A guest flush would wait for all other writes of the host. The
               # data survives the guest, though not a power cut of the host.
               "-drive", f"id=disk0,if=none,format=raw,cache=unsafe,file={drive}",
               *(["-device", "nvme,drive=disk0,serial=anyos"] if args.nvme else
                 ["-device", "ahci,id=ahci0", "-device", "ide-hd,drive=disk0,bus=ahci0.0"]),
               "-netdev", "user,id=n0" + (",restrict=on" if reboot or args.pressure or built_image else ""),
               "-device", "virtio-net-pci,netdev=n0", "-no-reboot", "-serial", serial,
               "-monitor", f"unix:{path},server=on,wait=off"]
        if built_image:
            cmd.append("-snapshot")
        with subprocess.Popen(cmd) as proc, socket.socket(socket.AF_UNIX) as sock:
            try:
                sock.settimeout(8)
                for _ in range(100):
                    if Path(path).exists() or proc.poll() is not None:
                        break
                    time.sleep(.1)
                sock.connect(path)
                guest = Guest(proc, sock, log, args.tcg)
                guest.login(reboot)
                if built_image:
                    output = guest.command("/system/bin/uname -a")
                    check(b".anyOS" in output and b"x86_64 4 CPU(s)" in output,
                          "self-hosted userland and SMP detection")
                    guest.screenshot("uname")
                    print("SELFHOST_BOOT_OK", flush=True)
                    return guest_diagnostics(log.read_bytes()), []
                if args.pressure:
                    for _ in range(2):
                        check(b"NATIVE_SHM_OK" in guest.command("shmtest"), "shared mappings")
                        check(b"NATIVE_PRIVATE_OK" in guest.command("privatetest"), "memory and messages of others")
                    output = guest.command("eventtest")
                    timing = re.search(rb"NATIVE_EVENT_OK poll=(\d+) queued=(\d+) ping=(\d+)", output)
                    check(timing, "native event send, wait and wake")
                    print(timing[0].decode(), flush=True)
                    output = guest.command("pipetest")
                    timing = re.search(rb"NATIVE_PIPE_OK (\d+) (\d+) (\d+) (\d+)", output)
                    check(timing, "native named pipe boundaries, FIFO and atomic writes")
                    print(timing[0].decode(), flush=True)
                    output = guest.command("serialtest")
                    elapsed = re.search(rb"SERTX_OK elapsed_ms=(\d+)", output)
                    check(elapsed, "concurrent serial writers")
                    for i in range(4):
                        prefix = f"SERTX:{i}:".encode()
                        payload = bytes([ord('a') + i]) * 84
                        rows = re.findall(prefix + rb"([0-9a-f]{2}):" + payload + rb"\r?\n", output)
                        check([int(n, 16) for n in rows] == list(range(256)),
                              f"serial writer {i} complete records: {len(rows)}/256")
                    print(f"SERIAL_OK frames=1024 elapsed_ms={int(elapsed[1])}", flush=True)
                    check(b"NATIVE_SWAP_OK" in guest.command("swaptest"), "native page faults")
                    out = guest.command("lxe run /opt/swap pressure", 180)
                    check(b"PRESSURE_OK" in out, "LXE pressure")
                elif not reboot:
                    if not args.lxe_only:
                        check(b"generated WXE PE DLL" in guest.command("wxe init"), "wxe init")
                    if args.xml_probe:
                        for bits, exe in [(32, "xml.exe"), (64, "xml64.exe")]:
                            xml = guest.command("wxe run /system/bin/" + exe)
                            check(re.search(rb"wxe run: process \d+ exited with 0\b", xml),
                                  f"WXE{bits} XMLDOM activation, local file loading or DOM query failed")
                            print(f"WXE{bits}_XML_OK", flush=True)
                    if not args.lxe_only:
                        check(guest.windows() != guest.windows(), "Windows PIDs did not change")
                    guest.bootstrap()
                elif not args.lxe_only:
                    persisted = guest.command("wxe run /system/bin/i386.exe verify")
                    check(re.search(rb"wxe run: process \d+ exited with 67", persisted),
                          "registry did not persist across reboot")
                    guest.windows()
                if not args.pressure:
                    out = guest.command("lxe run /sbin/ldconfig -p")
                    check(b"libs found in cache" in out and b"libc.so.6" in out, "ld.so.cache")
                    out = guest.command("lxe run /usr/bin/ldd /bin/bash")  # A script
                    check(b"libc.so.6" in out, "lxe run does not start a script")
                    out = guest.command("lxe run /bin/bash /opt/check.sh", 300)
                    check(b"LXE_OK" in out and b"exited with status" not in out, "Linux commands")
                    if b"NO_COMPILER" in out:
                        print("C compiler not checked: the base system has none", flush=True)
                with guest.step("exit status of Linux programs"):
                    guest.linux_status()
                guest.passes(b"EVENTS_OK", "lxe run /opt/events", "epoll/eventfd")
                guest.passes(b"EXIT_GROUP_OK rounds=64", "lxe run /opt/exitgroup",
                             "exit_group with a running sibling", 240)
                guest.passes(b"EXIT_GROUP_EXTRA_OK", "lxe run /opt/exitgroup extra",
                             "exit_group and exec with running, waiting and writing siblings", 120)
                guest.passes(b"PT_WALK_OK rounds=16", "lxe run /opt/ptwalk",
                             "concurrent first faults on recycled page tables", 120)
                guest.passes(b"SWAP_OK", "lxe run /opt/swap", "pageout and fault-in")
                guest.passes(b"COW_OK", "lxe run /opt/cow", "fork CoW")
                guest.passes(b"SCHED_DONE", "lxe run /opt/sched", "fork/yield/wait")
                if not args.pressure:
                    guest.passes(b"READCACHE_OK", "lxe run /opt/readcache", "positional read coherence")
                    with guest.step("windows of Linux programs"):
                        guest.gui(args.lxe_only)
                if args.tools:
                    if not reboot:
                        guest.command("lxe apt install -y nodejs gh rustc cargo", 1800)
                        guest.command("lxe ldconfig")
                    out = guest.command("lxe run /bin/bash /opt/tools.sh", 1200)
                    for marker in (b"NODE_OK=42", b"GH_OK", b"RUST_OK=42", b"TOOLS_OK"):
                        check(marker in out, f"missing {marker!r}")
                if args.self_host:
                    if not reboot:
                        guest.command("lxe apt install -y cmake ninja-build nasm clang lld make mawk", 2400)
                        guest.command("lxe ldconfig")
                    # Check the unpacked workspace again without network on reboot.
                    target = "check" if reboot else args.self_host
                    out = guest.command("lxe run /bin/bash /opt/selfhost/build.sh " + target, 10800)
                    check(b"SELFHOST_WORKSPACE_OK" in out, "cargo metadata")
                    if target != "check":
                        check(b"SELFHOST_BUILD_OK " + target.encode() in out, "LXE build")
                guest.command("sync")
                time.sleep(3.5)
                check(b"disk0:" in guest.send("info blockstats"), "missing disk")
                data = log.read_bytes()
                if swap_error_lba is not None:
                    for command in ("0x35", "0x25"):  # WRITE / READ DMA EXT
                        retry = f"AHCI: retrying command (cmd={command}, lba={swap_error_lba},"
                        check(data.count(retry.encode()) == 1, f"expected one {retry}")
                    print(f"SWAP_RECOVERY_OK lba={swap_error_lba}", flush=True)
                guest.passes(b"linux_foreground: PASS", "lxe run /opt/linux_foreground",
                             "foreground process group of the terminal")
                guest.passes(b"linux_terminal_keys: PASS", "lxe run /opt/linux_terminal_keys",
                             "LXE keys that send signals")
                guest.passes(b"linux_tty_nonblock: PASS", "lxe run /opt/linux_tty_nonblock",
                             "reading /dev/tty without waiting")
                guest.passes(b"linux_kill_group: PASS", "lxe run /opt/linux_kill_group",
                             "signals for a process group")
                guest.passes(b"linux_wait_group: PASS", "lxe run /opt/linux_wait_group",
                             "waiting for a process group")
                guest.passes(b"linux_wait_signal: PASS", "lxe run /opt/linux_wait_signal",
                             "signals during wait4 and waitid")
                guest.passes(b"linux_signal_sleep: PASS", "lxe run /opt/linux_signal_sleep",
                             "sleeping until a signal")
                # The programs after this also show that the kernel thread for the
                # timers does not depend on the program that started it.
                guest.passes(b"linux_itimer: PASS", "lxe run /opt/linux_itimer", "alarm and interval timers")
                guest.passes(b"linux_posix_timer: PASS", "lxe run /opt/linux_posix_timer",
                             "timer_create and CPU time timers")
                guest.passes(b"linux_rt_signal: PASS", "lxe run /opt/linux_rt_signal",
                             "queued real-time signals")
                guest.passes(b"linux_epoll_edge: PASS", "lxe run /opt/linux_epoll_edge",
                             "edge-triggered epoll after a drained buffer")
                if args.pressure:
                    # The kernel stacks of 600 threads take 300 MiB, too much for
                    # the small guest (300 threads just fit at times). That ends one program, and all after it
                    # have the memory again (#2390).
                    with guest.step("too many threads for the memory"):
                        out = guest.command("lxe run /opt/linux_wakeups over", expected_status=1)
                        check(b"failed: pthread_create" in out, "ended for another reason")
                guest.passes(b"linux_wakeups OK", "lxe run /opt/linux_wakeups" + (" few" if args.pressure else ""),
                             "waiting threads wake for every change")
                folders = "lxe run --user /opt/linux_user_folders root"
                guest.passes(b"USER FOLDERS PASS", folders + (" --pressure" if args.pressure else ""),
                             "the folders of the account in the Linux home folder")
                # The first account gets the number 1000.
                for command in ("adduser brian", "mkdir -p /Users/brian", "chown 1000 /Users/brian", "chmod 700 /Users/brian"):
                    guest.command(command)
                for step in range(1, 5):
                    guest.passes(b"USER ACCOUNTS PASS",
                                 f"lxe run {'--user ' if step % 2 else ''}/opt/linux_user_folders accounts {step}",
                                 "accounts are kept apart in /Users")
                guest.passes(b"NET WAKEUPS PASS", "lxe run /opt/linux_net_wakeups",
                             "waiting threads wake for sockets, files and signals")
                guest.passes(b"PASS", "lxe run /opt/linux_proc_counters", "what system monitors read")
                if not args.pressure:
                    guest.passes(b"LARGE HEAP PASS", "lxe run /opt/linux_large_heap", "a large heap in one piece")
                guest.passes(b"linux_thread_name OK", "lxe run /opt/linux_thread_name", "names of threads")
                # An environment from before the service made the private folders.
                if not args.pressure:
                    with guest.step("private home folders"):
                        # Linux programs cannot remove the folders of the user in it.
                        guest.command("rm -rf /System/var/lxe/rootfs/home/lxe-0")
                        guest.command("lxe run /bin/chmod 755 /home")
                        guest.command("lxe run --user /usr/bin/test -O /home/lxe-0")
                    # Other programs ask for write access before they save.
                    with guest.step("access to files of native programs"):
                        folder = "/System/var/lxe/rootfs/mnt/native"
                        # The same steps run again after the restart.
                        guest.command(f"rm -rf {folder}")
                        guest.command(f"mkdir -p {folder}")
                        guest.command(f"touch {folder}/file")
                        guest.command("lxe run --user /usr/bin/test -w /mnt/native")
                        guest.command("lxe run --user /usr/bin/test -w /mnt/native/file")
                        guest.command("lxe run --user /bin/touch /mnt/native/new")
                        guest.command("lxe run /bin/mkdir -m 755 /mnt/native/strict")
                        guest.command("lxe run --user /usr/bin/test -w /mnt/native/strict", expected_status=1)
                        # In a folder that everybody shares, only the owner changes a file.
                        guest.command("touch /System/var/lxe/rootfs/tmp/own")
                        guest.command("lxe run --user /usr/bin/test -r /tmp/own")
                        guest.command("lxe run --user /usr/bin/test -O /tmp/own")
                        guest.passes(b"MODE=644", "lxe run --user /usr/bin/stat -c MODE=%a /tmp/own",
                                     "A shared file can be changed by others")
                guest.passes(b"linux_folder_rights: PASS", "lxe run --user /opt/linux_folder_rights /tmp",
                             "Linux programs changed a folder without permission")
                guest.passes(b"linux_path_race: PASS", "lxe run /opt/linux_path_race /tmp/race",
                             "a new folder was not found after a lookup at the same time", 180)
                guest.passes(b"linux_rename_race: PASS", "lxe run /opt/linux_rename_race /tmp/rename",
                             "programs that replace the same file at the same time", 180)
                guest.passes(b"linux_odd_names: PASS", "lxe run /opt/linux_odd_names /tmp/odd",
                             "file names with characters that exFAT forbids")
                guest.passes(b"linux_sendfile: PASS", "lxe run /opt/linux_sendfile",
                             "sendfile into sockets and pipes")
                guest.passes(b"linux_blocking_socket: PASS", "lxe run /opt/linux_blocking_socket",
                             "blocking sockets and their time limits")
                guest.passes(b"linux_connect_closed: PASS", "lxe run /opt/linux_connect_closed",
                             "connections that the server closes at once")
                guest.passes(b"linux_dual_stack: PASS", "lxe run /opt/linux_dual_stack",
                             "IPv4 connections on IPv6 sockets")
                guest.passes(b"linux_large_reserve: PASS", "lxe run /opt/linux_large_reserve",
                             "reserved space reads as zeros and does not stop other programs", 180)
                guest.passes(b"linux_many_sockets: PASS", "lxe run /opt/linux_many_sockets",
                             "more than 256 sockets at once")
                for app in ("linux_record_lock", "linux_record_lock32"):
                    guest.passes(app.encode() + b": PASS", "lxe run /opt/" + app,
                                 "file locks between processes: " + app)
                for app in ("linux_open_limit", "linux_open_limit32"):
                    guest.passes(app.encode() + b": PASS", "lxe run /opt/" + app,
                                 "limit of open files: " + app)
                for app in ("linux_shared_unmap", "linux_shared_unmap32"):
                    guest.passes(app.encode() + b": PASS", "lxe run /opt/" + app,
                                 "a shared file mapping that another thread takes away: " + app)
                guest.passes(b"linux_job_control: PASS", "lxe run /opt/linux_job_control",
                             "stopping and continuing processes")
                # The base has directories and headers that differ only in letter case.
                if not args.pressure:
                    guest.passes(b"linux_case_names.pl: PASS", "lxe run /usr/bin/perl /opt/linux_case_names.pl",
                                 "directories that differ in letter case")
                guest.passes(b"linux_exit_leader: PASS", "lxe run --user /opt/linux_exit_leader",
                             "worker outlives the leader and publishes the group exit status")
                guest.passes(b"linux_exit_threads: PASS", "lxe run /opt/linux_exit_threads",
                             "wait after the end of a program with threads")
                guest.passes(b"linux_chown: PASS", "lxe run /opt/linux_chown", "only root gives files away")
                guest.passes(b"linux_fork_storm: PASS", "lxe run /opt/linux_fork_storm",
                             "programs that start and end in quick succession")
                guest.passes(b"linux_dontfork: PASS", "lxe run /opt/linux_dontfork",
                             "memory that a program keeps from its children")
                guest.passes(b"linux_fork_threads: PASS", "lxe run /opt/linux_fork_threads 4",
                             "memory of a program with threads that forks")
                guest.passes(b"linux_fork_swap: PASS", "lxe run /opt/linux_fork_swap 10",
                             "a fork while pages come back from the swap file")
                guest.passes(b"linux_fork_order: PASS", "lxe run /opt/linux_fork_order 4",
                             "all threads see a write to a page copied after a fork")
                guest.passes(b"linux_fork_dontneed: PASS", "lxe run /opt/linux_fork_dontneed 4",
                             "a write to a page that another thread gives back")
                guest.passes(b"linux_fork_snapshot: PASS", "lxe run /opt/linux_fork_snapshot 4",
                             "the child of a fork sees one moment of all threads")
                if args.pressure:
                    guest.passes(b"linux_fork_snapshot: PASS", "lxe run /opt/linux_fork_snapshot 4 60",
                                 "many short copies of a program with little memory left")
                for app in ("linux_sysv", "linux_sysv_pie", "linux_shared_files", "linux_shared_view", "linux_release", "linux_random", "linux_bytes_left", "linux_proc_threads", "linux_heap_end", "linux_proc_signals", "linux_socket_rename", "linux_nice", "linux_proc_command", "linux_proc_kinds", "linux_proc_fd_stat", "linux_nameless", "lxe_loopback", "linux_clock", "linux_rusage", "linux_pipe_size", "linux_replace_open", "linux_kept_file", "linux_shared_folder", "linux_short_waits", "linux_mlock", "linux_dontneed", "linux_unmap_race", "linux_pi_mutex", "linux_futex_wait", "linux_fork_priority", "linux_protection", "linux_sigfault", "linux_readdir_remove", "linux_memfd_private", "linux_userns_root", "linux_sandbox", "linux_no_access", "linux_open_truncate", "linux_main_stack", "linux_program_pages", "linux_program_pages_pie", "linux_write_apart", "linux_write_beside", "linux_append_apart", "linux_pwrite_shared", "linux_reuse_address", "linux_socket_type", "linux_unix_datagram", "linux_kvm_interrupts", "linux_kvm_memory"):
                    # They return 0 only on success. Kernel messages can split
                    # the printed result on the shared serial port.
                    if args.pressure and app in NEEDS_DEBIAN:
                        continue
                    with guest.step(app):
                        # Each step of the heap writes a line to the slow serial port.
                        guest.command("lxe run /opt/" + app, 400 if app == "linux_heap_end" else 90)
                for action in ("start", "check", "stop"):
                    with guest.step("a service outlives its command: " + action):
                        guest.command("lxe run /opt/linux_service " + action)
                with guest.step("keys for a program that reads the terminal"):
                    terminal_input(guest)
                    if not args.pressure:
                        hidden_input(guest)
                # Installing does not wait until no Linux program runs.
                with guest.step("installing next to a running program"):
                    debs = "lxe pkg install /System/var/lxe/rootfs/opt/held"
                    guest.command("rm -f /System/var/lxe/rootfs/tmp/held-end")
                    guest.command(debs + "1.deb")
                    guest.enter("lxe run /opt/linux_held_file /opt/held/data /tmp/held-end &")
                    guest.wait(b"linux_held_file: READY")
                    time.sleep(.65)
                    guest.command(debs + "2.deb", 60)
                    guest.enter("touch /System/var/lxe/rootfs/tmp/held-end")
                    guest.wait(b"linux_held_file: PASS", 60)
                    guest.wait(guest.done, 30)
                    # touch and the program end in any order. The next command
                    # must not take the second end for its own.
                    time.sleep(2)
                    guest.offset = guest.log.stat().st_size
                # Guile compiles its library again if a source is newer than its result.
                if not args.pressure:
                    guest.passes(str(HELD_TIME).encode(), "lxe run /usr/bin/stat -c %Y /opt/held/data",
                                 "files keep the time from their package")
                    guest.command("touch /System/var/lxe/rootfs/opt/held/data")
                    with guest.step("touch sets the time of an existing file"):
                        guest.command("lxe run /usr/bin/test /opt/held/data -nt /usr/bin/bash")
                # A large IDE has hundreds of threads. Tools and services list all of them.
                # Their kernel stacks take 256 MiB, too much for the small guest.
                if not args.pressure:
                    with guest.step("500 threads"):
                        guest.enter("lxe run /opt/linux_many_threads 40 &")
                        guest.wait(b"linux_many_threads: running")
                        check(guest.command("ps vax").count(b"linux_many_threads") >= 500, "ps next to 500 threads")
                        guest.passes(b"crontab: removed", "crontab -r", "settings next to 500 threads")
                        guest.passes(b"No process found", "killall no_such_program", "killall next to 500 threads")
                        guest.wait(b"linux_many_threads: PASS", 90)
                        guest.wait(guest.done, 30)
                        time.sleep(.65)
                # The second boot also reads what the first one stored.
                hard_links = ["check /var/tmp keep"] if reboot else ["run /var/tmp", "keep /var/tmp keep"]
                for mode in hard_links:
                    guest.passes(b"linux_hard_link: PASS", "lxe run /opt/linux_hard_link " + mode,
                                 "hard links: " + mode)
                if not args.pressure:
                    guest.passes(b"linux_case_new: PASS", "lxe run /opt/linux_case_new" + (" again" if reboot else ""),
                                 "files whose names differ only in letter case")
                    if not reboot:
                        guest.passes(b"linux_case_new: PASS user", "lxe run --user /opt/linux_case_new user",
                                     "the same for files of an ordinary user")
                        guest.passes(b"linux_case_new: PASS found", "lxe run /opt/linux_case_new found /opt/case-found",
                                     "a file that was there with the name of a second one")
                    guest.passes(b"linux_restart: PASS", "lxe run /bin/sh /opt/linux_restart.sh " + ("check" if reboot else "leave"),
                                 "temporary files and process numbers after a restart")
                # It returns 0 only on success. Leaves the file for the next boot.
                with guest.step("changes of a mapped file from a killed program"):
                    guest.command("lxe run /opt/linux_shared_kill /var/tmp" + (" after" if reboot else ""))
                guest.command("sync")
                guest.passes(b"linux_socket_names: PASS", "lxe run /opt/linux_socket_names",
                             "bound sockets in directory listings")
                guest.passes(b"linux_vector_state: PASS", "lxe run /opt/linux_vector_state",
                             "vector registers across threads and signals")
                guest.passes(b"linux_table_registers: PASS", "lxe run /opt/linux_table_registers",
                             "fixed answers instead of table addresses")
                guest.passes(b"exited with status 32", "lxe run /opt/linux_wait_signal32",
                             "signals during waitpid on i386", expected_status=32)
                errors = guest_diagnostics(data, swap_error_lba)
                # The next command hangs if a killed process kept a file system lock.
                with guest.step("killed programs with a file system lock"):
                    for _ in range(4):
                        guest.command("lxe run /opt/linux_kill_fs orphan")
                guest.passes(b"linux_kill_fs: PASS", "lxe run /opt/linux_kill_fs",
                             "SIGKILL during file system calls")
                # These crash children on purpose, so run them after the log check.
                # Twelve copies of a program of 77 MiB start at once.
                if not args.pressure:
                    guest.passes(b"linux_exec_shared: PASS", "lxe run /opt/linux_exec_shared",
                                 "processes of one program share its file pages")
                if not reboot:
                    guest.passes(b"planned_tasks: PASS", "sh /System/var/lxe/rootfs/opt/planned_tasks.sh",
                                 "planned tasks are replaced, start at once and get all arguments", 150)
                guest.passes(b"linux_spawn_registers: PASS", "lxe run /opt/linux_spawn_registers",
                             "programs that are linked with musl start others")
                guest.passes(b"linux_crash_wait: PASS", "lxe run /opt/linux_crash_wait",
                             "wait4, waitid and SIGCHLD for a crashed child")
                guest.passes(b"linux_crash_writers: PASS", "lxe run /opt/linux_crash_writers",
                             "programs that crash while they write files")
                return errors, guest.failures
            finally:
                if proc.poll() is None:
                    try:
                        sock.sendall(f'screendump "{disk.parent / name}.png" -f png\nquit\n'.encode())
                        proc.wait(timeout=5)
                    except (OSError, subprocess.TimeoutExpired):
                        proc.kill()


def _spin_timeout(data):
    # Serial output from another CPU can split the prefix of report_wait.
    # Require its complete numeric suffix on one line as fallback evidence.
    return b"SPIN TIMEOUT" in data or (b"irq_on_entry=" in data and re.search(
            rb"(?<!\S)wait_ms=[0-9]+ owner_changes=[0-9]+ irq_on_entry=[01](?!\S)", data) is not None)


def guest_diagnostics(data, swap_error_lba=None):
    if swap_error_lba is not None:
        # The write and the read that --swap-recovery lets fail, once each.
        for command in (b"0x35", b"0x25"):
            data = re.sub(rb"AHCI: command timeout(?= \(slot=\d+, cmd=%s, lba=%d,)" % (command, swap_error_lba),
                          b"", bytes(data), count=1)
    # faults64.exe ends with a fault that nothing handles, on purpose.
    data = re.sub(rb'EXCEPTION:(?=(?:[^\n]*\n){1,30}[^\n]*Name: +"faults64\.exe")', b"", bytes(data))
    errors = [error for error in (b"AHCI: command timeout", b"AHCI flush failed",
            b"PANIC", b"vfs-writeerr", b"saved size mismatch", b"EXCEPTION:",
            b"HEAP_LOCK TIMEOUT", b"SER_LOCK TIMEOUT") if error in data]
    if _spin_timeout(data):
        errors.append(b"SPIN TIMEOUT")
    return errors


def verify_built_image(args, disk):
    from selfhost.extract import extract
    result = disk.parent / "selfhost-uefi.img"
    source = "/System/var/lxe/rootfs/opt/selfhost/build/anyos-uefi.img"
    try:
        size = extract(disk, source, result)
        print(f"Extracted {size} bytes to {result}", flush=True)
        return boot(args, result, False, built_image=True)
    finally:
        if not args.keep_image:
            result.unlink(missing_ok=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--build", type=Path, default=HERE.parents[1] / "build")
    parser.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    parser.add_argument("--qemu", default="qemu-system-x86_64")
    parser.add_argument("--tcg", action="store_true", help="run without KVM")
    parser.add_argument("--tools", action="store_true", help="also install and run Node.js, gh, rustc and cargo")
    parser.add_argument("--xml-probe", action="store_true", help="also run the offline PE32 and PE32+ XMLDOM tests")
    parser.add_argument("--nvme", action="store_true", help="use an NVMe disk, as most PCs have, instead of SATA")
    parser.add_argument("--lxe-only", action="store_true", help="skip the Windows programs")
    parser.add_argument("--pressure", action="store_true",
                        help="offline 768 MiB guest for native and Linux paging, CoW and event tests")
    parser.add_argument("--swap-recovery", action="store_true",
                        help="run --pressure, inspect /swap and reboot with one write and read EIO")
    parser.add_argument("--self-host", choices=["check", "kernel", "image", "bios-image"],
                        help="stage sources and Rust nightly, then run the chosen build in LXE")
    parser.add_argument("--keep-image", action="store_true")
    args = parser.parse_args()
    if args.swap_recovery:
        args.pressure = True
    if args.lxe_only and args.xml_probe:
        parser.error("--xml-probe runs Windows programs")
    if args.pressure and (args.tools or args.self_host or args.xml_probe):
        parser.error("--pressure requires a separate small guest")
    args.build = args.build.resolve()
    work = Path(tempfile.mkdtemp(dir=args.build, prefix="compat-"))
    print(work, flush=True)
    disk = make_disk(args.build, work, args.pressure, args.self_host, args.xml_probe, args.tools)
    try:
        errors = boot(args, disk, False)
        if args.swap_recovery:
            from check_swap import verify
            first_sector = verify(disk)
            # Slot 200 is reached by the native pressure test and lies
            # beyond any speculative read-ahead from neighboring files.
            errors.extend(boot(args, disk, True, swap_error_lba=first_sector + 200 * 8))
            check(verify(disk) == first_sector, "swap extent moved across reboot")
        elif not args.pressure:
            errors.extend(boot(args, disk, True))
        if args.self_host == "image":
            errors.extend(verify_built_image(args, disk))
        for error in errors:
            print("FAILED", error, flush=True)
        check(not errors, f"{len(errors)} checks failed in {work}")
    finally:
        if not args.keep_image:
            disk.unlink()
