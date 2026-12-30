#!/usr/bin/env python3
"""Exercise real Debian Xlib binaries on a disposable anyOS desktop."""
import os
import argparse
import json
from contextlib import contextmanager
from pathlib import Path
import re
import shutil
import socket
import subprocess
import sys
import tempfile
import time

from run import Guest, check, stage_image
from serial_log import serial_log
from vm_process import vm_process

MEMORY = int(os.environ.get("GUEST_MEMORY", 6144))  # MiB

HERE = Path(__file__).resolve().parent
RED = bytes.fromhex("e11525")
BLUE = bytes.fromhex("113bd4")
LIGHT = bytes.fromhex("f1f2f3")


def pictures(opt):
    opt.mkdir(parents=True, exist_ok=True)
    for name, color in [("red", RED), ("blue", BLUE)]:
        with (opt / f"{name}.ppm").open("wb") as stream:
            stream.write(b"P6\n448 256\n255\n")
            for y in range(256):
                stream.write(b"".join((color if (x + y // 64) % 2 else LIGHT) * 64
                                      for x in range(7)))


def stage(args, prepare=None):
    build = args.build.resolve()
    if (build / "manifest.json").is_file() and (build / "anyos-uefi.img").is_file():
        check(not args.kernel, "a shared base pins its kernel")
        args.build = build
        from retention import record
        disk = stage_image(args.output, _build_disk, args, prepare, True)
        record(disk, build / "anyos-uefi.img", disposable=True)
        return disk
    return stage_image(args.output, _build_disk, args, prepare)


def _build_disk(root, disk, args, prepare, shared=False):
    build = args.build.resolve()
    if not shared:
        shutil.copytree(build / "sysroot", root, symlinks=True)
    opt = root / "System/var/lxe/rootfs/opt"
    pictures(opt)
    for name, program in [("linux_mmap", "checkmmap"), ("inotify", "notify"), ("linux_namespace", "testns"),
                          ("linux_path_cache", "checkpaths"), ("linux_clone3_pidfd", "checkclone"),
                          ("linux_open_files", "checkfiles"), ("linux_readahead", "readhint"),
                          ("linux_pidfd_open", "pidcheck"),
                          ("linux_clone_detached", "checkdetached"),
                          ("linux_seqpacket", "checkseq"),
                          ("linux_nosignal", "checknosignal"), ("linux_adopt", "checkadopt"),
                          ("linux_opath", "opath"), ("linux_proc_maps", "maptest"),
                          ("linux_proc_exe", "exetest"), ("linux_execveat", "execat"),
                          ("linux_seccomp_tsync", "tsync"), ("linux_runtime_abi", "checkabi"), ("linux_devices", "devtest")]:
        subprocess.run(["cc", "-static", "-O2", "-pthread", *(["-DLXE_LIMIT_TEST"] if name == "linux_seqpacket" else []),
                        HERE / f"{name}.c", "-o", opt / program],
                       check=True)
    subprocess.run(["cc", "-O2", HERE / "elf_reserve.c", "-o", opt / "reserve"], check=True)
    if getattr(args, "startup_test", False):
        subprocess.run(["cc", "-O2", HERE / "linux_x11_startup.c", "-lxcb", "-o", opt / "xstart"],
                       check=True)
    if getattr(args, "sni_test", False):
        subprocess.run(["cc", "-O2", HERE / "linux_sni.c", "-l:libsystemd.so.0",
                        "-o", opt / "sni"], check=True)
    if getattr(args, "tray_test", False):
        subprocess.run(["cc", "-O2", "-static", HERE / "linux_x11_tray.c", "-lxcb", "-lXau",
                        "-lXdmcp", "-o", opt / "xtray"], check=True)
    if getattr(args, "bulk_test", False):
        subprocess.run(["cc", "-O2", HERE / "linux_x11_bulk.c", "-lxcb", "-o", opt / "xbulk"],
                       check=True)
    if getattr(args, "randr_test", False):
        subprocess.run(["cc", "-O2", HERE / "linux_x11_randr.c", "-lXrandr", "-lX11",
                        "-o", opt / "xrandrtest"], check=True)
    if getattr(args, "sqlite_test", False):
        subprocess.run(["cc", "-static", "-O2", "-pthread", HERE / "linux_sqlite.c",
                        "-lsqlite3", "-lm", "-ldl", "-o", opt / "sqltest"], check=True)
    if prepare:
        prepare(root, opt)
    if shared:
        from common_base import overlay
        overlay(build, disk, [(path, "/" + path.relative_to(root).as_posix())
                              for path in sorted(root.rglob("*")) if path.is_file()])
        return
    with (args.output / "mkimage.log").open("w") as log:
        subprocess.run([build / "buildsystem/mkimage", "--uefi", "--bootloader",
                        build / "bootx64.efi", "--kernel", args.kernel or
                        build / "kernel/x86_64-anyos/release/anyos_kernel.elf",
                        "--output", disk, "--image-size", str(getattr(args, "image_size", 4096)),
                        "--sysroot", root],
                       stdout=log, stderr=subprocess.STDOUT, check=True)


class SharedGuest(Guest):
    """EGL headless has no HMP screen. Read the actual anyOS scanout."""
    def send(self, command):
        with self.monitor_lock:
            return self._send_shared(command)

    def _send_shared(self, command):
        if not command.startswith("screendump "):
            return super().send(command)
        from graphics.shared_gpu import scanout
        path = Path(command.split('"')[1])
        if not self.framebuffer:
            # Login already consumed the mapping message. scanout() reads
            # the full boot log without advancing the command output cursor.
            self.framebuffer = scanout(self, self.ram)
        self.framebuffer().save(path)
        return b""


@contextmanager
def boot(args, disk, install=False, *, qmp=None, online=False, rdp_port=None,
         boot_keys=("v",), fresh=False, cpus=4, standard_user=False, scratch_partition=None,
         serial_timings=None):
    log = args.output / ("install.log" if install else "verify.log")
    gpu = getattr(args, "host_gpu", None) if not install else None
    with tempfile.TemporaryDirectory(dir="/dev/shm" if gpu else None) as work, socket.socket(socket.AF_UNIX) as sock, \
            serial_log(log, timings=serial_timings) as serial:
        monitor = str(Path(work) / "monitor")
        graphics = ["-display", "none", "-vga", "std"]
        # A larger screen, like 1600x900. Most tests click on places of one with 1024x768.
        size = os.environ.get("GUEST_SCREEN")
        across, down = map(int, (size or "1024x768").split("x"))
        if size:
            graphics = ["-display", "none", "-vga", "none", "-device", f"virtio-vga,xres={across},yres={down}"]
        if gpu:
            sys.path.insert(0, str(HERE.parent))
            from graphics.shared_gpu import adapters, resolve
            pci, vendor, _, _, node = resolve(gpu, adapters())
            print("Shared EGL", pci, vendor, node, flush=True)
            ram = Path(work) / "ram"
            graphics = ["-display", f"egl-headless,rendernode={node}", "-vga", "none",
                        "-device", f"virtio-vga-gl,xres={across},yres={down}"
                        + (f",blob=on,hostmem={getattr(args, 'graphics_window', 4)}G,venus=on" if getattr(args, "venus", False) else ""),
                        "-object", f"memory-backend-file,id=ram,size={MEMORY}M,mem-path={ram},share=on",
                        "-machine", "memory-backend=ram"]
        disk = Path(disk).resolve(strict=True)
        with disk.open("rb") as stream:
            disk_format = "qcow2" if stream.read(4) == b"QFI\xfb" else "raw"
        from common_base import check_baseline
        check_baseline(disk, disk_format)
        if install or scratch_partition is not None:
            check(disk.stat().st_mode & 0o222, "persistent tests require a writable overlay")
        cmd = [args.qemu, "-enable-kvm", "-cpu", "host", "-smp", str(cpus), "-m", str(MEMORY),
               *graphics, "-no-reboot",
               "-drive", f"if=pflash,readonly=on,format=raw,file={args.ovmf}",
               # A guest flush would wait for all other writes of the host. The
               # data survives the guest, though not a power cut of the host.
               "-drive", f"if=none,id=os,format={disk_format},cache=unsafe,file={disk}",
               "-device", "ahci,id=ahci0",
               "-device", "nvme,drive=os,serial=anyos" if getattr(args, "nvme", False) else "ide-hd,drive=os,bus=ahci0.0",
               "-serial", serial, "-monitor", f"unix:{monitor},server=on,wait=off",
               "-netdev", "user,id=n0" + ("" if install or online else ",restrict=on"),
               "-device", "virtio-net-pci,netdev=n0"]
        if getattr(args, "guestfwd", None):
            cmd[cmd.index("-netdev") + 1] += ",guestfwd=" + args.guestfwd
        if getattr(args, "ipv6_only", False):
            cmd[cmd.index("-netdev") + 1] += ",ipv4=off,ipv6=on"
        if getattr(args, "netdev", None):
            check(not install and not online and not rdp_port and
                  not getattr(args, "guestfwd", None) and not getattr(args, "ipv6_only", False),
                  "custom network backend requires an isolated test boot")
            cmd[cmd.index("-netdev") + 1] = args.netdev
        if getattr(args, "audio_capture", None):
            cmd += ["-audiodev", f"wav,id=pcm,path={args.audio_capture},out.frequency=48000",
                    "-device", "AC97,audiodev=pcm"]
        if not install and getattr(args, "usb_hotplug", False):
            cmd += ["-device", "qemu-xhci,id=usbx"]
            if getattr(args, "dual_xhci", False):
                cmd += ["-device", "qemu-xhci,id=usby"]
            for name, driver, port in getattr(args, "usb_boot_devices", ()):
                cmd += ["-device", f"{driver},id={name},bus=usbx.0,port={port}"]
        if rdp_port is not None:
            check(not install and not online and 1024 <= rdp_port <= 65535,
                  "RDP test requires an isolated snapshot and an unprivileged port")
            cmd[cmd.index("-netdev") + 1] += f",hostfwd=tcp:127.0.0.1:{rdp_port}-:3389"
        if qmp:
            cmd += ["-qmp", f"unix:{qmp},server=on,wait=off"]
        if scratch_partition is not None:
            # Only boot disposable sibling images created by a test. Keep both
            # across a cold restart without changing default snapshot behavior.
            check(not install and not online and not rdp_port and
                  disk.resolve().parent == scratch_partition.resolve().parent and
                  disk.is_file() and scratch_partition.is_file() and
                  disk.resolve() != scratch_partition.resolve(), "invalid scratch images")
            cmd += ["-drive", f"if=none,id=extra,format=raw,file={scratch_partition}",
                    "-device", "ide-hd,drive=extra,bus=ahci0.1"]
        elif not install:
            persistent = getattr(args, "persistent_overlay", False)
            if persistent:
                check(disk_format == "qcow2" and disk.parent == Path(args.output).resolve(),
                      "persistent boot requires a disposable qcow2 in the test output directory")
            else:
                cmd.append("-snapshot")
        if getattr(args, "adjust_qemu", None):
            cmd = args.adjust_qemu(cmd)
        from retention import session
        retain = install or scratch_partition is not None or getattr(args, "persistent_overlay", False)
        with session(disk, retain), vm_process(cmd) as proc:
            for _ in range(100):
                if Path(monitor).exists() or proc.poll() is not None:
                    break
                time.sleep(.1)
            check(proc.poll() is None, f"VM exited before monitor connection (status {proc.returncode})")
            # The temporary overlay of -snapshot waits for a busy disk of the host.
            sock.settimeout(60)
            sock.connect(monitor)
            if gpu:
                guest = SharedGuest(proc, sock, log, False)
                with ram.open("rb") as backing:
                    # Both QEMU and the preview now hold the backing open.
                    # Remove its name before login so a killed runner cannot
                    # pin guest RAM in tmpfs after both processes exit.
                    ram.unlink()
                    guest.ram = backing
                    guest.framebuffer = None
                    guest.login(not fresh, boot_keys=boot_keys, standard_user=standard_user)
                    yield guest
            else:
                guest = Guest(proc, sock, log, False)
                guest.login(not (install or fresh), boot_keys=boot_keys, standard_user=standard_user)
                yield guest


def await_picture(guest, name, color, bulk=False):
    path = guest.log.with_suffix(".ppm")
    try:
        # Wait on the guest desktop, not the application's terminal output.
        for _ in range(120):
            guest.send(f'screendump "{path}"')
            frame = path.read_bytes()
            # The dock and rounded window corners may obscure a few edge
            # pixels on large frames. Even one missing stripe fails at 98%.
            matched = (frame.count(color) >= 960 * 640 * 98 // 100 if bulk else
                       frame.count(color) == 57344 and frame.count(LIGHT) == 57344)
            if matched:
                guest.screenshot(name)
                return
            time.sleep(.2)
        guest.screenshot(name + "-failed")
        raise TimeoutError(f"{name}: desktop did not show the complete image")
    finally:
        path.unlink(missing_ok=True)


def verify(guest, app):
    guest.enter(f"lxe gui /usr/bin/{app} /opt/red.ppm /opt/blue.ppm")
    forward, back = ("n", "p") if app == "xloadimage" else ("right", "left")
    for key, name, color in [("", "first", RED), (forward, "next", BLUE), (back, "back", RED)]:
        if key:
            guest.key(key)
        await_picture(guest, f"{app}-{name}", color)
    guest.key("q")
    log = guest.wait(guest.done, 30)
    launch = re.search(rb"spawn: '/System/bin/lxegui' -> T(\d+) ", log)
    check(launch and re.search(rb"lxe exit: tid=\d+ parent=" + launch[1] + rb" code=0 ", log),
          "the Linux process did not exit successfully")
    check(b"[ERROR]" not in log and b"X connection to" not in log, "Xlib disconnected")
    guest.screenshot(app + "-exit")
    print(f"PASS {app} red -> blue -> red, Linux exit 0")


def verify_startup(guest):
    # Invoke lxegui directly to check the status before lxe's CLI turns
    # a failed command into a generic failure code.
    guest.command("lxegui /opt/xstart success", 15)
    guest.command("lxegui /opt/xstart restart", 15, expected_status=42)
    log = guest.command("lxe gui --user /opt/xstart retain", 20)
    check(b"LXE_RETAIN_OK" in log, "X11 resource lifetime failed after client close")
    log = guest.command("lxe gui --user /opt/xstart reconnect", 20)
    check(b"LXE_EARLY_CLOSE_OK" in log, "closing X11 with unread replies killed the client")
    log = guest.command("lxe gui --user /opt/xstart many", 45)
    check(b"LXE_X11_CONCURRENT_OK" in log, "X11 connection limit or reuse failed")
    log = guest.command("lxe gui --user /opt/xstart argb", 20)
    check(b"LXE_X11_ARGB_OK" in log, "X11 ARGB window round trip failed")
    log = guest.command("lxe gui --user /opt/xstart fullscreen", 20)
    check(b"LXE_X11_FULLSCREEN_OK" in log, "X11 fullscreen transition failed")
    print("PASS 32 simultaneous XCB clients, overflow rejection and slot reuse")
    guest.enter("lxegui /opt/xstart delay")
    log = guest.wait(rb"lxe linux execve: tid=\d+ linux='/opt/xstart'", 15)
    launcher = re.search(rb"spawn: '/System/bin/lxegui' -> T(\d+) ", log)
    check(launcher, "lxegui was never started")
    guest.key("ctrl-c")
    guest.wait(rb"kill_thread\(tid=" + launcher[1] + rb"\): cascade-killed [1-9]\d* child", 10)
    for mode, timeout in [("probe", 15), ("delay", 150)]:
        output = guest.command(f"lxegui /opt/xstart {mode}", timeout)
        check(b"LXE_X11_STARTUP_OK" in output, f"{mode}: no X11 round-trip after reconnect")
    print("PASS console exits 0 and 42, Ctrl+C, XCB reconnect and initial display after 122 seconds")


def verify_tray(guest, qmp, sni=None):
    from qmp_mouse import pointer
    path = guest.log.with_name("tray.ppm")
    green, red = bytes.fromhex("10c98b"), bytes.fromhex("ff4050")

    def locate(color, removed=False):
        for _ in range(60):
            guest.send(f'screendump "{path}"')
            header, _, pixels = path.read_bytes().partition(b"\n255\n")
            check(header == b"P6\n1024 768", "unexpected tray framebuffer")
            bar = pixels[:24 * 1024 * 3]
            if removed:
                if green not in bar and red not in bar:
                    return
            elif bar.count(color) == 256:
                y, x = divmod(bar.index(color) // 3, 1024)
                return x + 8, y + 8
            time.sleep(.15)
        raise TimeoutError("unexpected tray icon state")

    try:
        if sni is None:
            guest.enter("lxegui /opt/xtray")
            guest.wait(rb"LXE_TRAY_EMBEDDED", 30)
            guest.wait(rb"notifyd: show notification", 15)
            label = "tray"
        else:
            guest.enter("lxe gui --user /opt/sni" + (" " + sni if sni else ""))
            guest.wait(rb"LXE_SNI_READY", 30)
            label = "sni-service" if sni else "sni-path"
        center = locate(green)
        guest.screenshot("tray-balloon" if sni is None else label + "-ready")
        with pointer(guest, qmp) as mouse:
            mouse(center, "left-down", "left-up", (800, 120))
        guest.wait(rb"LXE_TRAY_CLICK_OK" if sni is None else rb"LXE_SNI_UPDATED", 10)
        check(locate(red) == center, "icon moved on update")
        guest.screenshot(label + "-update")
        if sni == "":
            # The menu opens under the bar. A right click shows it, the row a submenu.
            with pointer(guest, qmp) as mouse:
                for menu in (0, 7):
                    mouse(center, "right-down", "right-up") if menu == 0 else mouse((x, y), "left-down", "left-up")
                    guest.wait(b"LXE_SNI_MENU %d" % menu, 10)
                    time.sleep(1.5)
                    guest.screenshot(f"{label}-menu-{menu}")
                    x, y = center[0] + 4, 24 + 5 + 14
                mouse((x, y), "left-down", "left-up", (800, 120))
            guest.wait(rb"LXE_SNI_QUIT", 10)
        locate(red, removed=True)
        if sni:
            check(locate(red) == center, "icon missing after passive/active transition")
            locate(red, removed=True)
        guest.wait(guest.done, 10)
        print(f"PASS {label}: click, tray update and cleanup")
    finally:
        path.unlink(missing_ok=True)


def verify_bulk(guest):
    guest.enter("lxe gui /opt/xbulk")
    for frame, color in enumerate([RED, BLUE, RED]):
        await_picture(guest, f"bulk-{frame}", color, bulk=True)
        guest.key("spc")
    log = guest.wait(guest.done, 30)
    check(b"LXE_X11_SELECTIONS_OK" in log, "X11 clipboard transfer or ownership failed")
    check(b"LXE_X11_EVENTS_OK" in log, "X11 event routing failed")
    check(b"LXE_X11_BULK_OK" in log and b"TCP: send timeout" not in log,
          "X11 loopback presenter did not finish")
    print("PASS two X11 connections, 3 x 2,457,600 bytes, red -> blue -> red")


def verify_session_install(guest):
    """Probe absent helpers before native apt publishes them in the running guest."""
    probe = "lxe run --user /usr/bin/stat /usr/share/dbus-1/session.conf"
    address = rb"(?m)^DBUS_SESSION_BUS_ADDRESS=([^\r\n]+)"
    gui = "lxe gui --user /usr/bin/env"
    check(not re.search(address, guest.command(gui)), "unexpected preinstalled bus")
    check(b"No such file or directory" in guest.command(probe, expected_status=1),
          "missing session configuration was not reported")
    guest.command("lxe apt install -y dbus-daemon dbus-bin dbus-session-bus-common", 600)
    guest.command(probe)
    first = re.search(address, guest.command(gui))
    second = re.search(address, guest.command(gui))
    check(first and second and first[1] != second[1], "expected independent desktop sessions")
    check(not re.search(address, guest.command("lxe run --user /usr/bin/env")),
          "console launch acquired a graphical bus")
    guest.command("lxe gui --user /usr/bin/false", expected_status=1)


def parser(*, output_required=True):
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--host-gpu", help="opt in to shared EGL on a specific render node for verification")
    cli.add_argument("--qemu", default="qemu-system-x86_64")
    cli.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    cli.add_argument("--build", type=Path, default=Path("build"))
    cli.add_argument("--kernel", type=Path)
    cli.add_argument("--image", type=Path, help="already installed test disk, read-only snapshot")
    cli.add_argument("--nvme", action="store_true", help="use an NVMe disk, as most PCs have, instead of SATA")
    cli.add_argument("--output", required=output_required, type=Path)
    return cli


def main():
    cli = parser()
    cli.add_argument("--namespace-test", action="store_true", help="run Linux namespace and IPC probes")
    cli.add_argument("--session-test", action="store_true", help="install D-Bus after a cached miss")
    cli.add_argument("--randr-test", action="store_true", help="query the LXE display through libXrandr")
    cli.add_argument("--sqlite-test", action="store_true", help="run static SQLite mapped-file test")
    cli.add_argument("--startup-test", action="store_true", help="test console exits and delayed X11 startup (122 s)")
    cli.add_argument("--sni-test", action="store_true", help="test D-Bus tray clients by path and service")
    cli.add_argument("--tray-test", action="store_true", help="test a windowless XEmbed client")
    cli.add_argument("--bulk-test", action="store_true", help="test large X11 frames over loopback")
    cli.add_argument("--viewer", choices=["xloadimage", "feh", "both"], default="both")
    args = cli.parse_args()
    if args.image and args.session_test:
        cli.error("--session-test requires a fresh image")
    apps = ["xloadimage", "feh"] if args.viewer == "both" else [args.viewer]
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    disk = args.image or stage(args)
    if not args.image:
        with boot(args, disk, install=True) as guest:
            check(b"path probe passed" in guest.command("lxe run /opt/checkpaths"),
                  "LXE path invalidation test failed")
            check(b"clone3 and 64 pthread joins passed" in guest.command("lxe run /opt/checkclone"),
                  "LXE clone3 and pthread test failed")
            check(b"legacy clone and clone3 detached checks passed" in guest.command("lxe run /opt/checkdetached"),
                  "LXE legacy detached thread test failed")
            check(b"large seqpacket and packet pipe checks passed" in guest.command("lxe run /opt/checkseq"),
                  "LXE packet size or descriptor transfer failed")
            check(b"Unix MSG_NOSIGNAL passed" in guest.command("lxe run /opt/checknosignal"),
                  "Unix socket SIGPIPE delivery failed")
            check(b"Linux launcher adoption passed" in guest.command("lxe run /opt/checkadopt"),
                  "Linux launcher child adoption failed")
            check(b"linux_pidfd_open: PASS" in guest.command("lxe run /opt/pidcheck"), "process descriptors failed")
            check(b"linux_readahead: PASS" in guest.command("lxe run /opt/readhint"), "file read hints failed")
            check(b"LXE_OPATH_OK" in guest.command("lxe run /opt/opath"), "O_PATH descriptor test failed")
            check(b"LXE_MAPS_OK" in guest.command("lxe run /opt/maptest"), "Linux process maps test failed")
            check(b"LXE_PROC_EXE_OK" in guest.command("lxe run /opt/exetest"), "procfs executable test failed")
            check(b"LXE_EXECVEAT_OK" in guest.command("lxe run /opt/execat"), "descriptor execution failed")
            check(b"LXE_TSYNC_OK" in guest.command("lxe run /opt/tsync"), "seccomp thread synchronization failed")
            check(b"LXE_DEVICES_OK" in guest.command("lxe run /opt/devtest"), "device group test failed")
            manifest = args.build / "manifest.json"
            if manifest.is_file() and json.loads(manifest.read_text()).get("flavor") == "lxe":
                check(b"apt " in guest.command("lxe run --user /usr/bin/apt --version"),
                      "published LXE base is not ready")
            else:
                guest.bootstrap()
            if args.session_test:
                verify_session_install(guest)
            guest.command("lxe apt install -y " + " ".join(apps), 900)
            if args.sni_test:
                guest.command("lxe apt install -y dbus-daemon dbus-bin dbus-session-bus-common libxcb1", 300)
            if args.randr_test:
                guest.command("lxe apt install -y libxrandr2", 300)
            guest.command("lxe ldconfig")
    qmp = str(args.output / "tray.qmp") if args.tray_test or args.sni_test else None
    with boot(args, disk, qmp=qmp) as guest:
        if args.tray_test:
            verify_tray(guest, qmp)
        if args.sni_test:
            for helper in ("lxe-tray", "lxe-tray-session"):
                guest.command("lxe run --user /usr/bin/test -x /usr/local/bin/" + helper)
            verify_tray(guest, qmp, sni="")
            verify_tray(guest, qmp, sni="org.test.tray")
        if args.namespace_test or not args.image:
            check(b"NAMESPACE PASS" in guest.command("lxe run /opt/testns"), "namespace tests failed")
        if not args.image:
            check(b"LXE_OPEN_FILES_OK" in guest.command("lxe run --user /opt/checkfiles", 60),
                  "concurrent global VFS slots failed")
        for path, marker in [("checkmmap", b"LXE_MMAP_OK"), ("notify", b"LXE_INOTIFY_OK"),
                             ("checkabi", b"LXE_RUNTIME_ABI_OK")]:
            check(marker in guest.command("lxe run /opt/" + path), f"{path} failed")
        if args.sqlite_test:
            check(b"LXE_SQLITE_OK" in guest.command("lxe run /opt/sqltest"), "SQLite test failed")
        if args.startup_test:
            verify_startup(guest)
        if args.bulk_test:
            verify_bulk(guest)
        if args.randr_test:
            log = guest.command("lxe gui --user /opt/xrandrtest", 30)
            check(b"LXE_RANDR_OK" in log, "Xlib RandR discovery failed")
            print("PASS RandR primary output, CRTC, geometry and active mode")
        for app in apps:
            verify(guest, app)


if __name__ == "__main__":
    main()
