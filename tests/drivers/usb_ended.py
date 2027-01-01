#!/usr/bin/env python3
"""End a program in the middle of a USB transfer, again and again. The next one
must be able to use the device, and everything must arrive as it was sent.
"opening" ends it while an isochronous camera is set up, which is slow there.

    python3 tests/drivers/usb_ended.py printer|camera|opening|stick [--build build] [--kernel anyos_kernel.elf]
"""
from contextlib import contextmanager, nullcontext
import os
from pathlib import Path
import re
import socket
import struct
import subprocess
import sys
import tempfile
import threading
import time

REPO = Path(__file__).resolve().parents[2]
sys.path[:0] = [str(REPO / "tests/compat"), str(REPO / "tests/network")]
from run import Guest, guest_diagnostics
from vm_process import vm_process
from probe_disk import make_disk, probe_parser
sys.path += [str(REPO / "tests/drivers"), str(REPO / "tests/audio")]
from bt_radio import (BULK, CANCEL, CONFIG, CONNECT, CONTROL, EPS, HELLO, IFACES, RESET, SET_ALT, SET_CONFIG)
from fat_files import add, files
from usb_unplug import mounted_disk
from qmp_mouse import pointer
import usb_camera
import usb_mic

DEVICE = struct.pack("<BBHBBBBHHHBBBB", 18, 1, 0x200, 0, 0, 0, 64, 0x1209, 0x0002, 0x100, 0, 0, 0, 1)
BODY = bytes([9, 4, 0, 0, 2, 7, 1, 2, 0, 7, 5, 2, 2, 0, 2, 0, 7, 5, 0x81, 2, 0, 2, 0])
SETUP = struct.pack("<BBHBBBBB", 9, 2, 9 + len(BODY), 1, 1, 0, 0x80, 50) + BODY
# The kernel waits for a second.
SLOW = .6
LATE = .8


class Printer:
    def __init__(self, sock, stall_log=None):
        self.sock, self.blocks, self.wrong = sock, 0, []
        self.stall_log, self.pending = stall_log, None
        self.changed = threading.Condition()
        self.active = None

    def interrupt(self, guest, command):
        """Bracket the guest command with receipt and reply of one print block."""
        guest.text(command)
        with self.changed:
            previous = self.active
            if not self.changed.wait_for(lambda: self.active not in (None, previous), timeout=10):
                raise TimeoutError("no new print block")
            block = self.active
        start = guest.log.stat().st_size
        guest.key("ret")
        skip = start - guest.offset
        output = guest.wait(guest.done, 15)[skip:]
        with self.changed:
            if self.active != block:
                raise RuntimeError(f"print block {block} no longer pending at command exit")
        tid = started_tid(guest.log, start, "killall")
        exit_line = rb"lxe exit: tid=%d parent=[0-9]+ code=0 " % tid
        if not re.search(exit_line + rb"\Z", output):
            raise RuntimeError(f"expected exit of killall T{tid}")
        print(f"killall T{tid} completed while print block {block} was pending")
        return output

    def send(self, kind, data, ident=0):
        self.sock.sendall(struct.pack("<IIQ" if kind else "<III", kind, len(data), ident) + data)

    def endpoints(self):
        self.send(IFACES, struct.pack("<I32s32s32s32s", 1, b"\0", b"\x07", b"\x01", b"\x02"))
        kinds, packets = bytearray([255] * 32), [0] * 32
        for at, kind, size in ((0, 0, 64), (16, 0, 64), (2, 2, 512), (17, 2, 512)):
            kinds[at], packets[at] = kind, size
        self.send(EPS, kinds + bytes(64) + struct.pack("<32H", *packets))

    def message(self, kind, ident, data):
        if self.stall_log and self.blocks == 1 and kind in (HELLO, RESET, SET_CONFIG):
            self.wrong.append("printer restarted before the second block")
        if kind == HELLO:
            self.endpoints()
            self.send(CONNECT, bytes([2]) + DEVICE[4:7] + DEVICE[8:14])
        elif kind == SET_CONFIG:
            self.endpoints()
            self.send(CONFIG, b"\0" + data, ident)
        elif kind == CONTROL:
            ep, req, bm, _, value, index, size = struct.unpack("<4B3H", data[:10])
            answer = {0x100: DEVICE, 0x200: SETUP}.get(value, b"")[:size] if (req, bm) == (6, 128) else b""
            self.send(CONTROL, struct.pack("<4B3H", ep, req, bm, 0, value, index, len(answer)) + answer, ident)
        elif kind == CANCEL and ident == self.pending:
            self.send(BULK, struct.pack("<BBHIH", self.endpoint, 1, 0, 0, 0), ident)
            self.pending = None
        elif kind == BULK:
            block = data[10:]
            self.blocks += 1
            if len(block) != 4096 or len(set(block)) != 1:
                self.wrong.append((len(block), sorted(set(block))[:4]))
            if self.stall_log and self.blocks == 1:
                # spoold may have started before login and tried an absent printer.
                self.offset = self.stall_log.stat().st_size
                self.pending, self.endpoint, self.first = ident, data[0], block[:1]
                return
            if self.stall_log and self.blocks == 2:
                if self.pending is not None or self.endpoint != data[0] or self.first == block[:1]:
                    self.wrong.append("expected cancellation followed by the next block on the same endpoint")
            with self.changed:
                self.active = self.blocks
                self.changed.notify_all()
            time.sleep(SLOW)
            with self.changed:
                self.active = None
            self.send(BULK, data[:1] + b"\0" + data[2:10], ident)

    def check_recovery(self):
        if self.blocks < 2 or self.pending is not None or self.wrong:
            raise RuntimeError(f"printer failed to resume after cancellation: {self.wrong}")
        # This device got the whole first block before it was stopped, and QEMU
        # says so. It cannot imitate a printer that took a part or nothing:
        # xhci_endpoint.rs does.
        results = re.findall(rb"NOT POSSIBLE|RESTS|USED it", self.stall_log.read_bytes()[self.offset:])
        if results[:2] != [b"USED it", b"USED it"]:
            raise RuntimeError(f"unexpected printer results after stall: {results[:2]}")
        print("PASS printer took a rest, and then the next block", flush=True)


class Camera(usb_camera.Camera):
    """Its images come over a bulk endpoint, in parts, each of them late."""
    def __init__(self, sock):
        usb_camera.WIDTH, usb_camera.HEIGHT, usb_camera.SIZE, usb_camera.PAYLOAD = 64, 32, 4096, 1026
        usb_camera.SETTINGS = {}
        super().__init__(sock, 0)
        self.blocks, self.wrong = 0, []
        plain = bytes([9, 4, 1, 0, 0, 14, 2, 0, 0])
        body = self.config[9:].replace(plain, bytes([9, 4, 1, 0, 1, 14, 2, 0, 0])) + bytes([7, 5, 0x81, 2, 0, 2, 0])
        self.config = self.config[:2] + struct.pack("<H", 9 + len(body)) + self.config[4:9] + body

    def endpoints(self):
        kinds, owners, sizes = bytearray([255] * 32), bytearray(32), [0] * 32
        for at, kind, size in ((0, 0, 64), (16, 0, 64), (17, 2, 512)):
            kinds[at], sizes[at] = kind, size
        owners[17] = 1
        self.send(EPS, kinds + bytes(32) + owners + struct.pack("<32H", *sizes))

    def message(self, kind, number, body):
        if kind != BULK:
            return super().message(kind, number, body)
        part = bytes([self.image & 255]) * 1024
        self.offset += len(part)
        last = self.offset == 4096
        part = bytes([2, 0x80 | self.image & 1 | last << 1]) + part
        if last:
            self.image, self.offset, self.blocks = self.image + 1, 0, self.blocks + 1
        time.sleep(SLOW / 2)
        self.send(BULK, struct.pack("<BBHIH", body[0], 0, len(part), 0, 0) + part, number)


class Opening(usb_camera.Camera):
    """Answers late while it is set up. Its images come over an isochronous endpoint."""
    # Time enough between its first question and the setting to end a program
    asks_long, late = True, LATE

    def __init__(self, sock):
        usb_camera.WIDTH, usb_camera.HEIGHT, usb_camera.SIZE = 64, 32, 4096
        super().__init__(sock, 0)
        self.wrong = []
        # The first question of a program, and the setting whose answer waits
        self.asked, self.switching = threading.Event(), threading.Event()
        # The setting without images is chosen
        self.off = threading.Event()

    def picture(self):
        return bytes([self.image & 255]) * usb_camera.SIZE

    def control(self, number, body):
        if body[2] in (0x21, 0xA1):
            self.asked.set()
            time.sleep(self.late)
        super().control(number, body)

    def message(self, kind, number, body):
        slow = kind == SET_ALT and body[0] == 1 and body[1]
        if slow:
            self.off.clear()
            self.switching.set()
            time.sleep(self.late)
            self.switching.clear()
        super().message(kind, number, body)
        if kind == SET_ALT and body[0] == 1 and not body[1]:
            self.off.set()

    def interrupt(self, guest, command):
        """The command ends while the answer about the setting is awaited."""
        self.asked.clear()
        guest.text(command)
        if not self.switching.wait(10):
            raise TimeoutError("the camera was not switched on")
        start = guest.log.stat().st_size
        guest.key("ret")
        skip = start - guest.offset
        # killall itself returns only once the camera is off, so its start counts.
        output = guest.wait(rb"spawn: '/System/bin/killall' -> T", 15)
        if not self.switching.is_set():
            raise RuntimeError("the camera was set up before the program ended")
        return (output + guest.wait(guest.done, 15))[skip:]


class Microphone(Opening):
    """One question only: the setting. So programs are ended while they record."""
    # Nobody has to be ended within this time, so a busy host gets more of the second.
    asks_long, late = False, LATE / 2

    def __init__(self, sock):
        super().__init__(sock)
        self.device, self.config = usb_mic.DEVICE, usb_mic.CONFIG

    def endpoints(self):
        kinds, intervals, owners, sizes = [255] * 32, [0] * 32, [0] * 32, [0] * 32
        kinds[0] = kinds[16] = 0
        sizes[0] = sizes[16] = 64
        if self.setting:
            kinds[17], intervals[17], owners[17], sizes[17] = 1, 1, 1, len(usb_mic.PERIOD)
        self.send(EPS, bytes(kinds + intervals + owners) + struct.pack("<32H", *sizes))

    def attach(self):
        self.endpoints()
        pad = lambda *v: bytes(v).ljust(32, b"\0")
        self.send(IFACES, struct.pack("<I", 2) + pad(0, 1) + pad(1, 1) + pad(1, 2) + pad(0, 0))
        self.send(CONNECT, bytes([1]) + usb_mic.DEVICE[4:7] + usb_mic.DEVICE[8:14])
        usb_camera.log("microphone attached")

    def stream(self):
        """A period in every millisecond"""
        head = bytes([0x81, 0]) + struct.pack("<H", len(usb_mic.PERIOD))
        for _ in range(20):
            if time.monotonic() < self.begin + self.image / 1000:
                break
            self.send(usb_camera.ISO, head + usb_mic.PERIOD, self.image)
            self.image += 1


class Wire(threading.Thread):
    """Both ends of usbredir up to the device"""
    def __init__(self, listener, kind):
        super().__init__(daemon=True)
        self.listener, self.kind, self.device = listener, kind, None
        self.closing = threading.Event()
        self.error = None

    def __enter__(self):
        self.start()
        return self

    def __exit__(self, exc_type, exc, tb):
        # The VM has stopped. Also wake accept if boot failed before connect.
        if self.device is None:
            self.listener.shutdown(socket.SHUT_RDWR)
        self.join(timeout=3)
        if exc_type is None:
            if self.is_alive():
                raise TimeoutError("USB simulator did not stop")
            if self.error is not None:
                raise RuntimeError("USB simulator failed") from self.error

    def run(self):
        try:
            with self.listener.accept()[0] as sock, sock.makefile("rb") as stream:
                self.device = self.kind(sock)
                if isinstance(self.device, Opening):
                    self.device.serve()
                    if not self.closing.is_set():
                        raise EOFError("USB simulator disconnected during test")
                    return
                self.device.send(HELLO, struct.pack("<64sI", b"late device", 0x72))
                head = 12
                while header := stream.read(head):
                    kind, length, ident = struct.unpack("<III" if head == 12 else "<IIQ", header)
                    head = 16
                    body = stream.read(length)
                    if len(body) != length:
                        raise EOFError(f"short USB message: {len(body)} of {length} bytes")
                    self.device.message(kind, ident, body)
                if not self.closing.is_set():
                    raise EOFError("USB simulator disconnected during test")
        except (BrokenPipeError, ConnectionResetError) as error:
            # A delayed reply may race QEMU closing its socket at shutdown.
            if not self.closing.is_set():
                self.error = error
        except Exception as error:
            self.error = error


@contextmanager
def boot(args, disk, log, tmp, extra):
    command = [
        args.qemu, "-enable-kvm", "-cpu", "host", "-m", "1200", "-smp", "2", "-display", "none", "-vga", "std",
        "-fw_cfg", "name=opt/org.anyos/verbose,string=1",
        "-drive", f"if=pflash,format=raw,readonly=on,file={args.ovmf}",
        "-drive", f"id=os,if=none,format=qcow2,file={disk},snapshot=on,cache=unsafe",
        "-device", "ahci,id=ahci0", "-device", "ide-hd,drive=os,bus=ahci0.0", "-nic", "none", "-no-reboot",
        "-device", "qemu-xhci,id=usb", *extra,
        "-serial", f"file:{log}", "-monitor", f"unix:{tmp}/monitor,server=on,wait=off",
        "-qmp", f"unix:{tmp}/qmp,server=on,wait=off"]
    with vm_process(command) as vm:
        for _ in range(100):
            if vm.poll() is not None:
                raise RuntimeError(f"VM exited before monitor connection ({vm.returncode})")
            if Path(f"{tmp}/monitor").exists():
                yield vm
                return
            time.sleep(.1)
        raise TimeoutError("USB test monitor did not appear")


def permit(guest, log, mouse, asked_device=None):
    """Only a click can answer the question for a camera, and none that comes
    in the first moment. Click until the camera answers: a program that it
    refuses asks again at once."""
    path, blue, asked = log.with_name("question.ppm"), bytes((0x15, 0x6d, 0xe1)) * 100, False
    begin = log.stat().st_size
    for _ in range(12):
        time.sleep(1)
        if asked_device and asked_device.is_set():
            return
        with log.open("rb") as f:
            f.seek(begin)
            if re.search(rb"USED it|NOT POSSIBLE", f.read()):
                return
        guest.send(f'screendump "{path}"')
        at = path.read_bytes().partition(b"\n255\n")[2].find(blue)
        if at < 0:
            continue
        if asked:
            y, x = divmod(at // 3, 1024)
            mouse((x + 50, y + 8), "left-down", "left-up")
            # Back to the Terminal
            mouse((500, 450), "left-down", "left-up")
        asked = True
    raise TimeoutError("the question for the camera stays")


def started_tid(log, start, name):
    with log.open("rb") as stream:
        stream.seek(start)
        matches = re.findall(rb"spawn: '/System/bin/" + re.escape(name.encode()) +
                             rb"' -> T([1-9][0-9]*) ", stream.read())
    if len(matches) != 1:
        raise RuntimeError(f"expected a single new {name} process, got {matches!r}")
    return int(matches[0])


def wait_used(guest, log, start, name):
    marker = rb"T([1-9][0-9]*) USED it\r?\n"
    report = guest.wait(marker, 15)
    tid = started_tid(log, start, name)
    match = re.search(marker + rb"\Z", report)
    if not match or int(match[1]) != tid:
        raise RuntimeError(f"expected device use by {name} T{tid}, got {report[-40:]!r}")
    return tid


def ended_one(guest, name, tid, printer=None):
    command = f"killall -v {name}"
    output = printer.interrupt(guest, command) if printer else guest.command(command)
    replies = [line for line in output.splitlines()
               if line.startswith((b"Killed ", b"Failed to kill ", b"No process found: "))]
    if replies == [f"Killed {name} (tid {tid})".encode()]:
        return True
    if len(replies) == 1 and replies[0].startswith(b"No process found: "):
        return False
    raise RuntimeError(f"expected only {name} (tid {tid}) to end, got {replies!r}")


def rounds(args, guest, log, name, mouse, wire=None):
    start = 0  # The first spoold starts at boot, before the terminal opens.
    for n in range(args.rounds + 1):
        if n:
            printer = wire.device if wire else None
            if wire and printer is None:
                raise RuntimeError("no printer connected")
            # On a busy host a key may repeat, and then there is no such program.
            for _ in range(5):
                if ended_one(guest, name, tid, printer):
                    break
            else:
                raise RuntimeError(f"could not end {name} in round {n}")
        if n or name != "spoold":
            start = log.stat().st_size
            guest.enter(f"/System/bin/{name} &")
        if mouse:
            guest.wait(rb"ASKED for it", 20)
            permit(guest, log, mouse)
        begin = time.monotonic()
        try:
            tid = wait_used(guest, log, start, name)
        except TimeoutError:
            if not n:
                raise RuntimeError("the device did not work to begin with") from None
            print(f"FAIL round {n}: not usable any more, refused {log.read_bytes().count(b'NOT POSSIBLE')} times")
            return False
        print(f"round {n}: T{tid} used after {time.monotonic() - begin:.1f} s", flush=True)
        if mouse:
            time.sleep(1 + SLOW / 3)
    return True


def openings(args, guest, log, name, mouse, wire):
    """Every other program is ended while the camera is set up for it, if that
    takes long enough, and the others while they use it."""
    camera = wire.device
    for n in range(args.rounds + 1):
        if n and camera.asks_long:
            start = log.stat().st_size
            camera.asked.clear()
            guest.enter(f"/System/bin/{name} &")
            guest.wait(rb"ASKED for it", 20)
            permit(guest, log, mouse, camera.asked)
            tid = started_tid(log, start, name)
            if not ended_one(guest, name, tid, camera):
                raise RuntimeError(f"{name} was gone in round {n}")
            if not switched_off(camera, n):
                return False
        start = log.stat().st_size
        camera.asked.clear()
        guest.enter(f"/System/bin/{name} &")
        guest.wait(rb"ASKED for it", 20)
        # No screenshot once the camera answers: it can stop the guest for a second.
        permit(guest, log, mouse, camera.asked)
        try:
            tid = wait_used(guest, log, start, name)
        except TimeoutError:
            if not others_go_on(log, n + 1):
                return False
            if not n:
                raise RuntimeError("the device did not work to begin with") from None
            print(f"FAIL round {n}: not usable any more, refused {log.read_bytes().count(b'NOT POSSIBLE')} times")
            return False
        print(f"round {n}: T{tid} used it", flush=True)
        if not ended_one(guest, name, tid):
            raise RuntimeError(f"could not end {name} in round {n}")
        if not switched_off(camera, n):
            return False
    return others_go_on(log, args.rounds + 1)


def switched_off(camera, n):
    """No camera films on without a program, not even until the next one comes."""
    if camera.off.wait(8):
        return True
    print(f"FAIL round {n}: the device stays on after the end of its program")
    return False


def others_go_on(log, openings):
    """A driver that waits with the lock does so every time the device is opened.
    A busy host can stop the whole guest for a second, and then whoever has the
    lock seems to hold it that long. That happens now and then."""
    held = [int(ms) for ms in re.findall(rb"xHCI: lock held (\d+) ms at [^ ]*(?:iso|camera|talk)\.rs", log.read_bytes())]
    print("other USB devices waited at most", max(held, default=0), "ms")
    if sum(ms > 100 for ms in held) >= openings:
        print("FAIL: a slow camera keeps other USB devices waiting")
        return False
    return True


def cut_off(guest, command, check_stick):
    """End this dd in the middle. On a busy host it may be done before that."""
    for attempt in range(5):
        if attempt:
            check_stick()
        start = guest.log.stat().st_size
        guest.enter(command + " &")
        time.sleep(.8)
        if ended_one(guest, "dd", started_tid(guest.log, start, "dd")):
            return
    raise RuntimeError("no dd could be ended in time")


STICK_SIZE = 192 << 20


def stick(args, guest, log):
    def mounted():
        return mounted_disk(log.read_bytes(), bits=32, sectors=STICK_SIZE // 512, boot=True)

    original = mounted()
    if not 12 <= original[0] <= 25:
        raise ValueError("unexpected USB disk number")
    folder = f"/Volumes/disk{original[0]}"

    def check_stick():
        if mounted() != original:
            raise ValueError("USB stick changed during transfer test")

    read = f"dd if={folder}/BIG.BIN of=/dev/null bs=64k"
    for n in range(1, args.rounds + 1):
        check_stick()
        cut_off(guest, read, check_stick)
        check_stick()
        begin = time.monotonic()
        if b"12582912 bytes" not in guest.command(read, timeout=60):
            print(f"FAIL round {n}: the stick cannot be read any more")
            return False
        print(f"round {n}: read whole after {time.monotonic() - begin:.1f} s", flush=True)
        write = f"dd if={folder}/BIG.BIN bs=64k conv=fsync of={folder}/"
        check_stick()
        cut_off(guest, f"{write}HALF{n}.BIN", check_stick)
        check_stick()
        begin = time.monotonic()
        out = guest.command(f"{write}WHOLE{n}.BIN", timeout=90)
        if b"12582912 bytes" not in out or b"error" in out:
            print(f"FAIL round {n}: the stick cannot be written any more")
            return False
        print(f"round {n}: written whole after {time.monotonic() - begin:.1f} s", flush=True)
    guest.command("sync", timeout=60)
    check_stick()
    return True


def intact(image, content, rounds):
    """What the stick holds in the end, seen from outside"""
    found, good = files(image), True
    for n in range(1, rounds + 1):
        half, whole = (found.get(f"{kind}{n}.BIN") for kind in ("HALF", "WHOLE"))
        if whole != content:
            print(f"FAIL round {n}: the whole file is damaged")
            good = False
        # The ended program may not have written anything, but nothing else.
        if half is not None and not content.startswith(half):
            print(f"FAIL round {n}: the file of the ended program holds something else")
            good = False
        print(f"round {n}: of the ended program {len(half or b'') >> 10} KiB are there")
    if found.get("BIG.BIN") != content:
        print("FAIL: the file that was only read is damaged")
        good = False
    check = subprocess.run(["/usr/sbin/fsck.fat", "-n", image], capture_output=True, text=True)
    print(check.stdout)
    return good and not check.returncode


def main():
    parser = probe_parser(__doc__)
    parser.add_argument("device", choices=("printer", "camera", "opening", "microphone", "stick"))
    parser.add_argument("--rounds", type=int, default=5)
    parser.add_argument("--stall-printer", action="store_true", help="hold the first print block until cancelled")
    args = parser.parse_args()
    if args.rounds < 1:
        parser.error("--rounds must be positive")
    if args.stall_printer and args.device != "printer":
        parser.error("--stall-printer requires printer")
    work = Path(tempfile.mkdtemp(prefix=f"usb-ended-{args.device}-", dir=args.work))
    print("Logs in", work, flush=True)
    os.environ.setdefault("ANYOS_VM_PREVIEW_LABEL", f"Codex Drivers/USB {args.device} interruption")
    with tempfile.TemporaryDirectory(prefix="media-", dir=work) as media:
        return exercise(args, work, Path(media))


def exercise(args, work, media):
    name = {"printer": "spoold", "camera": "latecam", "opening": "latecam", "microphone": "latemic", "stick": "unused"}[args.device]
    defines = {"printer": {"PRINTER": "0x12090002"}, "microphone": {"MICROPHONE": "1"}}.get(args.device, {})
    disk = make_disk(args, media, Path(__file__).with_suffix(".c"), name, **defines)
    log = work / "guest.serial"
    wire = None
    with tempfile.TemporaryDirectory() as tmp, socket.socket(socket.AF_UNIX) as listener, \
            socket.socket(socket.AF_UNIX) as monitor:
        if args.device == "stick":
            image = media / "stick.img"
            with image.open("xb") as f:
                f.truncate(STICK_SIZE)
            subprocess.run(["/usr/sbin/mkfs.fat", "-F", "32", image], check=True, stdout=subprocess.DEVNULL)
            content = os.urandom(12 << 20)
            add(image, "BIG.BIN", content)
            extra = ["-drive", f"if=none,id=stick,format=raw,file={image},throttling.bps-total=3000000",
                     "-device", "usb-storage,bus=usb.0,drive=stick,removable=on"]
        else:
            listener.bind(f"{tmp}/device")
            listener.listen()
            kind = {"printer": Printer, "camera": Camera, "opening": Opening, "microphone": Microphone}[args.device]
            if args.stall_printer:
                kind = lambda sock: Printer(sock, log)
            wire = Wire(listener, kind)
            extra = ["-chardev", f"socket,id=red,path={tmp}/device", "-device", "usb-redir,chardev=red,bus=usb.0"]
        with wire or nullcontext(), boot(args, disk, log, tmp, extra) as vm:
            monitor.settimeout(8)
            monitor.connect(f"{tmp}/monitor")
            guest = Guest(vm, monitor, log, False)
            guest.start_preview()
            guest.login(False)
            if args.stall_printer:
                wait_used(guest, log, 0, name)
                wire.device.check_recovery()
            if args.device in ("camera", "opening", "microphone"):
                with pointer(guest, f"{tmp}/qmp") as mouse:
                    good = openings(args, guest, log, name, mouse, wire) if args.device != "camera" else \
                        rounds(args, guest, log, name, mouse)
            else:
                good = rounds(args, guest, log, name, None, wire) if wire else stick(args, guest, log)
            if wire:
                wire.closing.set()
    if wire and wire.device is None:
        print("FAIL: no USB device connected")
        return 1
    wrong = wire.device.wrong if wire else []
    # The guest can still report a fault while the monitor is closing.
    data = log.read_bytes()
    errors = guest_diagnostics(data)
    errors.extend(marker for marker in (b"Thread Crash Report", b"panicked at kernel/src/") if marker in data)
    if errors:
        print("FAIL: guest diagnostics", errors)
        return 1
    if wrong or b"DAMAGED" in data:
        print("FAIL: damaged data", wrong[:3])
        return 1
    if good and not wire:
        good = intact(image, content, args.rounds)
    if good:
        print(f"PASS {args.device}: {args.rounds} programs ended")
    return not good


if __name__ == "__main__":
    raise SystemExit(main())
