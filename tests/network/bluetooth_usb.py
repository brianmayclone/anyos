#!/usr/bin/env python3
"""Boot an isolated anyOS snapshot with a simulated USB Bluetooth adapter.

Only the usbredir protocol runs over a private Unix socket. No USB forwarding,
host radio, TAP device or other network connection is involved.
"""
import argparse
import json
from concurrent.futures import ThreadPoolExecutor
import sys
from pathlib import Path
import socket
import struct
import subprocess
import tempfile
import time

# usbredirproto.h packets, 64-bit IDs negotiated after the initial hello.
HELLO = struct.Struct("<III")
HEADER = struct.Struct("<IIQ")
CONTROL = struct.Struct("<BBBBHHH")
DEVICE = bytes.fromhex("12 01 00 02 e0 01 01 40 34 12 78 56 00 01 00 00 00 01")
CONFIG = bytes.fromhex(
    "09 02 27 00 01 01 00 80 32 "
    "09 04 00 00 03 e0 01 01 00 "
    "07 05 81 03 08 00 01 "
    "07 05 82 02 40 00 00 "
    "07 05 02 02 40 00 00"
)
RESET = bytes.fromhex("03 0c 00")
READ_ADDR = bytes.fromhex("09 10 00")
READ_FEATURES = bytes.fromhex("03 10 00")
SET_MASK = bytes.fromhex("01 0c 08 ff ff fb ff 02 40 00 00")
WRITE_MODE = bytes.fromhex("45 0c 01 02")
STARTUP = [RESET, READ_ADDR, READ_FEATURES, SET_MASK, WRITE_MODE]
INQUIRY = bytes.fromhex("01 04 05 33 8b 9e 08 00")
CANCEL = bytes.fromhex("02 04 00")
PEER = bytes([2, 2, 3, 4, 5, 6])
PAIR = [
    (bytes.fromhex("56 0c 01 01"), bytes.fromhex("0e 04 01 56 0c 00")),
    (bytes.fromhex("01 0c 08 ff ff ff ff ff 5f ff 3d"), bytes.fromhex("0e 04 01 01 0c 00")),
    (bytes([5, 4, 13]) + PEER + bytes.fromhex("18 cc 02 00 00 00 01"),
     bytes.fromhex("0f 04 00 01 05 04 03 0b 00 01 00") + PEER + bytes([1, 0])),
    (bytes([17, 4, 2, 1, 0]), bytes.fromhex("0f 04 00 01 11 04 17 06") + PEER),
    (bytes([12, 4, 6]) + PEER, bytes([14, 10, 1, 12, 4, 0]) + PEER + bytes([49, 6]) + PEER),
    (bytes([43, 4, 9]) + PEER + bytes([1, 0, 5]), bytes([14, 10, 1, 43, 4, 0]) + PEER +
     bytes([50, 9]) + PEER + bytes([1, 0, 1, 51, 10]) + PEER + struct.pack("<I", 123456)),
    (bytes([44, 4, 6]) + PEER, bytes([14, 10, 1, 44, 4, 0]) + PEER +
     bytes([54, 7, 0]) + PEER + bytes([24, 23]) + PEER + bytes(range(16)) + bytes([8, 6, 3, 0, 1, 0])),
    (bytes([19, 4, 3, 1, 0, 1]), bytes([15, 4, 0, 1, 19, 4, 8, 4, 0, 1, 0, 2])),
]
KEY_SIZE = (bytes([8, 20, 2, 1, 0]), bytes([14, 7, 1, 8, 20, 0, 1, 0, 16]))
BUFFER_SIZE = bytes.fromhex("05 10 00")
ADDRESS = "06:05:04:03:02:01"


class Adapter:
    def __init__(self, conn, timeout, hid, audio, high_speed=False):
        self.high_speed = high_speed
        self.config = bytearray(CONFIG)
        if high_speed:
            for offset, size in [(22, 1024), (29, 512), (36, 512)]:
                struct.pack_into("<H", self.config, offset, size)
        self.restart = None
        self.audio = audio
        self.sbc = bytearray()
        self.next_rtp = None
        self.hid = hid
        self.acl = []
        self.incoming = None
        self.sent = 0
        self.conn = conn
        self.timeout = timeout
        self.buffer = bytearray()
        self.header = HELLO
        self.pending = []
        self.next_event = 0
        self.listening = False
        self.commands = []
        self.expect_search = False
        self.switching = False

    def send(self, kind, message=b"", ident=0):
        self.conn.sendall((HEADER if kind else HELLO).pack(kind, len(message), ident) + message)

    def attach(self):
        def columns(*values):
            return b"".join(bytes([v]).ljust(32, b"\0") for v in values)

        self.send(4, struct.pack("<I", 1) + columns(0, 0xE0, 1, 1))
        types = bytearray([255] * 32)
        intervals = bytearray(32)
        sizes = [0] * 32
        bulk, event = (512, 1024) if self.high_speed else (64, 8)
        for num, kind, size in [(0, 0, 64), (16, 0, 64), (2, 2, bulk), (18, 2, bulk), (17, 3, event)]:
            types[num] = kind
            sizes[num] = size
        intervals[17] = 1
        self.send(5, types + intervals + bytes(32) + struct.pack("<32H", *sizes))
        self.send(1, struct.pack("<BBBBHHH", 2 if self.high_speed else 1, 0xE0, 1, 1, 0x1234, 0x5678, 0x0100))

    def control(self, payload, ident):
        ep, request, request_type, _, value, index, length = CONTROL.unpack_from(payload)
        data = payload[CONTROL.size:]
        print("control", hex(request_type), request, hex(value), length, data[:3].hex(), flush=True)
        status, response = 0, b""
        if request_type == 0x80 and request == 6:
            desc = {0x100: DEVICE, 0x200: self.config}.get(value)
            if desc is None:
                status = 4
            else:
                response = desc[:length]
        elif request_type == 0x20:
            if (request, index, value, length) != (0, 0, 0, len(data)):
                raise AssertionError("invalid HCI OUT request")
            self.commands.append(data)
            expected = STARTUP + ([INQUIRY, CANCEL] + [cmd for cmd, _ in PAIR] if self.expect_search else [])
            pairs = dict(PAIR)
            if self.hid or self.audio:
                expected.append(KEY_SIZE[0])
            elif self.expect_search:
                old = PAIR[5][0]
                replacement = old[:-1] + b"\x01"
                expected[expected.index(old)] = replacement
                pairs[replacement] = pairs.pop(old)
            if self.audio:
                expected.append(BUFFER_SIZE)
            if self.restart:
                key_reply = bytes([11, 4, 22]) + PEER + bytes(range(16))
                pairs[key_reply] = bytes([14, 10, 1, 11, 4, 0]) + PEER + bytes([6, 3, 0, 1, 0])
                disconnect = bytes([6, 4, 3, 1, 0, 19])
                pairs[disconnect] = bytes([15, 4, 0, 1, 6, 4, 5, 4, 0, 1, 0, 19])
                expected = STARTUP.copy()
                if self.restart != "manual":
                    expected += [cmd for cmd, _ in PAIR[:4]]
                    expected += [key_reply, PAIR[-1][0], KEY_SIZE[0], disconnect] + STARTUP
            if self.switching:
                disconnect = bytes([6, 4, 3, 1, 0, 19])
                pairs[disconnect] = bytes([15, 4, 0, 1, 6, 4, 5, 4, 0, 1, 0, 19])
                target = PAIR[2][0][:3] + bytes([9]) + PAIR[2][0][4:]
                expected += [disconnect] + STARTUP + [PAIR[0][0], PAIR[1][0], target]
                pairs[target] = bytes([15, 4, 0, 1, 5, 4])
            if self.commands != expected[:len(self.commands)]:
                raise AssertionError(f"unexpected HCI command {data[:3].hex()} at {len(self.commands)}")
            if not self.timeout:
                if data == RESET:
                    self.pending.append(bytes.fromhex("0e 04 01 03 0c 00"))
                elif data == READ_FEATURES:
                    # RSSI, extended inquiry and simple pairing.
                    self.pending.extend([bytes.fromhex("0e 0c 01 03 10 00 00 00"),
                                         bytes.fromhex("00 40 00 00 09 00")])
                elif data in (SET_MASK, WRITE_MODE):
                    self.pending.append(bytes([14, 4, 1]) + data[:2] + bytes([0]))
                elif data == INQUIRY:
                    self.pending.append(bytes.fromhex("0f 04 00 01 01 04"))
                    for num, (name, kind) in enumerate([(b"Desk Keyboard", 5),
                                                       (b"Studio Speakers", 4),
                                                       (b"Lab Phone", 2)], 1):
                        event = bytearray(257)
                        event[:17] = bytes([0x2F, 255, 1, num, 2, 3, 4, 5, 6, 0, 0, 0, kind, 0, 0, 0, 204])
                        if num == 1:
                            event[3] = 9  # Never advertise the adapter's own address.
                            event[11] = 0x40
                        if self.hid and num == 2:
                            event[11:13] = bytes([0xc0, 5])
                            name = b"Desk Combo"
                        event[17:19] = bytes([len(name)+1, 9])
                        event[19:19+len(name)] = name
                        self.pending.extend(event[i:i+8] for i in range(0, 257, 8))
                elif data == BUFFER_SIZE:
                    self.pending.extend([bytes.fromhex("0e 0b 01 05 10 00 a0 02"), bytes.fromhex("00 04 00 00 00")])
                elif data == KEY_SIZE[0]:
                    self.pending.extend([KEY_SIZE[1][:8], KEY_SIZE[1][8:]])
                elif data in pairs:
                    events = pairs[data]
                    self.pending.extend(events[i:i+8] for i in range(0, len(events), 8))
                elif data == CANCEL:
                    self.pending.append(bytes.fromhex("0e 04 01 02 04 00"))
                else:
                    # A 12-byte event split over an 8-byte interrupt endpoint.
                    self.pending.extend([bytes.fromhex("0e 0a 01 09 10 00 01 02"),
                                         bytes.fromhex("03 04 05 06")])
        elif request_type != 0:
            status = 4
        actual = len(response) if request_type & 128 else len(data)
        reply = CONTROL.pack(ep, request, request_type, status, value, index, actual)
        self.send(100, reply + response, ident)

    def bulk(self, ident, payload):
        def acl(cid, data):
            return struct.pack("<HHHH", 0x2001, len(data)+4, len(data), cid) + data

        def signal(data):
            return acl(1, bytes.fromhex(data))

        ep, _, length, _, _ = struct.unpack_from("<BBHIH", payload)
        if ep == 0x82:
            self.incoming = ident
        elif ep == 2:
            tx = payload[10:]
            exchanges = [
                (signal("02 01 04 00 11 00 40 00"), [signal("03 01 08 00 80 00 40 00 00 00 00 00")]),
                (signal("04 02 08 00 80 00 00 00 01 02 30 00"),
                 [signal("05 02 06 00 40 00 00 00 00 00"), signal("04 09 04 00 40 00 00 00")]),
                (signal("05 09 06 00 80 00 00 00 00 00"), []),
                (signal("02 03 04 00 13 00 41 00"), [signal("03 03 08 00 81 00 41 00 00 00 00 00")]),
                (signal("04 04 08 00 81 00 00 00 01 02 30 00"),
                 [signal("04 0a 04 00 41 00 00 00"), signal("05 04 06 00 41 00 00 00 00 00")]),
                (signal("05 0a 06 00 81 00 00 00 00 00"), []),
                (acl(128, b"\x70"), [acl(64, b"\x00"), acl(65, bytes.fromhex("a1 02 00 11 08")),
                                     acl(65, bytes.fromhex("a1 01 00 00 04 00 00 00 00 00")),
                                     acl(65, bytes.fromhex("a1 01 00 00 00 00 00 00 00 00"))]),
            ]
            if self.audio:
                def av(send, response):
                    return acl(128, bytes.fromhex(send)), [acl(64, bytes.fromhex(response))]

                exchanges = [
                    (signal("02 01 04 00 19 00 40 00"), exchanges[0][1]),
                    (signal("04 02 08 00 80 00 00 00 01 02 a0 02"), exchanges[1][1]),
                    exchanges[2],
                    av("10 01", "12 01 04 00 08 08"),
                    av("20 02 08", "22 02 01 00 07 06 00 00 3f ff 02 35"),
                    av("30 03 08 04 01 00 07 06 00 00 12 15 23 23", "32 03"),
                    av("40 06 08", "42 06"),
                    (signal("02 03 04 00 19 00 41 00"), exchanges[3][1]),
                    (signal("04 04 08 00 81 00 00 00 01 02 a0 02"), exchanges[4][1]),
                    exchanges[5],
                    av("50 07 08", "52 07"),
                ]
                if self.sent >= len(exchanges):
                    seq, ts = struct.unpack_from(">HI", tx, 10)
                    n = tx[20]
                    if (not 1 <= n <= 6 or tx != acl(129, tx[8:]) or tx[8:10] != b"\x80\x60"
                            or len(tx) != 21 + 82*n or self.next_rtp not in (None, (seq, ts))):
                        raise AssertionError("incorrect A2DP media packet")
                    for i in range(21, len(tx), 82):
                        if tx[i:i+3] != bytes.fromhex("9c f9 23"):
                            raise AssertionError("unexpected SBC frame")
                    self.sbc.extend(tx[21:])
                    self.next_rtp = ((seq + 1) & 65535, (ts + 128*n) & 0xffffffff)
                    self.send(101, payload[:10], ident)
                    self.pending.append(bytes([19, 5, 1, 1, 0, 1, 0]))
                    return
            if tx != exchanges[self.sent][0] or length != len(tx):
                raise AssertionError(f"unexpected ACL frame {tx.hex()}")
            self.acl.extend(exchanges[self.sent][1])
            self.sent += 1
            self.send(101, payload[:10], ident)
            self.pending.append(bytes([19, 5, 1, 1, 0, 1, 0]))
        self.flush_acl()

    def flush_acl(self):
        if self.incoming is not None and self.acl:
            data = self.acl.pop(0)
            self.send(101, struct.pack("<BBHIH", 0x82, 0, len(data), 0, 0) + data, self.incoming)
            self.incoming = None

    def process(self, kind, ident, payload):
        if kind == 0:
            self.send(0, struct.pack("<64sI", b"anyOS synthetic HCI", 0x72))
            self.attach()
        elif kind == 3:
            self.listening = False
        elif kind in (6, 7):
            self.send(8, bytes([0, payload[0] if kind == 6 else 1]), ident)
        elif kind in (9, 10):
            self.send(11, bytes([0, payload[0], 0]), ident)
        elif kind in (15, 16):
            self.listening = kind == 15
            self.send(17, bytes([0, payload[0]]), ident)
        elif kind == 100:
            self.control(payload, ident)
        elif kind == 101:
            self.bulk(ident, payload)

    def send_event(self):
        """One packet at a time. A real adapter keeps the next one until the
        computer asks. QEMU forgets a packet that comes while the queue of the
        endpoint is empty, between reading one packet and waiting for the next."""
        if self.listening and self.pending and time.monotonic() >= self.next_event:
            fragment = self.pending.pop(0)
            self.send(103, struct.pack("<BBH", 0x81, 0, len(fragment)) + fragment)
            self.next_event = time.monotonic() + .1

    def pump(self):
        self.send_event()
        self.conn.settimeout(.005 if self.pending else .05)
        try:
            buf = self.conn.recv(4096)
        except socket.timeout:
            return
        if not buf:
            raise RuntimeError("usb-redir socket closed")
        self.buffer.extend(buf)
        while len(self.buffer) >= self.header.size:
            kind, length, ident = self.header.unpack_from(self.buffer)
            end = self.header.size + length
            if len(self.buffer) < end:
                return
            payload = bytes(self.buffer[self.header.size:end])
            del self.buffer[:end]
            self.header = HEADER
            self.process(kind, ident, payload)


def login(proc, monitor, serial):
    sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "compat"))
    from run import Guest
    guest = Guest(proc, monitor, serial, False)
    guest.login(False)
    return guest


def query(guest, state):
    result = guest.command("devlist --bluetooth", timeout=12)
    if b"Bluetooth HCI: " + state not in result:
        raise AssertionError(f"expected Bluetooth status {state!r}")
    label = b"USB 1234:5678 interface 0 HCI class: "
    if state == b"no supported adapter attached":
        if label in result:
            raise AssertionError("detached HCI still reported")
    elif label + (b"failed" if state == b"controller failed" else b"bound") not in result:
        raise AssertionError("USB binding does not match HCI handshake")
    print("verified", state.decode(), flush=True)


def screenshot(guest):
    ppm = guest.log.with_suffix(".ppm")
    guest.send(f'screendump "{ppm.resolve()}"')
    try:
        with ppm.open("rb") as f:
            if [f.readline().strip() for _ in range(3)] != [b"P6", b"1024 768", b"255"]:
                raise AssertionError("tray test requires the standard 1024x768 display")
            return f.read()
    finally:
        ppm.unlink(missing_ok=True)


def pixel(data, x, y):
    pos = (y * 1024 + x) * 3
    return data[pos:pos+3]


def click(path, x, y):
    # The guest uses absolute VMware mouse coordinates under QEMU.
    with socket.socket(socket.AF_UNIX) as qmp:
        qmp.settimeout(4)
        qmp.connect(str(path))
        with qmp.makefile("rb") as stream:
            def execute(name, events=None):
                args = {} if events is None else {"events": events}
                qmp.sendall(json.dumps({"execute": name, "arguments": args}).encode() + b"\n")
                while True:
                    message = json.loads(stream.readline())
                    if "error" in message:
                        raise AssertionError(message)
                    if "return" in message:
                        return

            def move(px, py):
                execute("input-send-event", [
                    {"type": "abs", "data": {"axis": "x", "value": px * 32767 // 1023}},
                    {"type": "abs", "data": {"axis": "y", "value": py * 32767 // 767}}])

            stream.readline()
            execute("qmp_capabilities")
            move(x, y)
            time.sleep(.15)
            for down in (True, False):
                execute("input-send-event", [{"type": "btn", "data": {"button": "left", "down": down}}])
                time.sleep(.12)
            move(540, 370)


def tray_icon(guest):
    guest.screenshot("tray")
    screen = screenshot(guest)
    # Locate the Bluetooth symbol's vertical stroke, independent of the order
    # in which the other tray clients registered during login.
    # Anti-aliased tray icons blend with both light and dark wallpapers.
    def stroke(x, y):
        return abs(pixel(screen, x, y)[0] - pixel(screen, x, 2)[0]) > 104
    icons = [x for x in range(780, 950)
             if all(stroke(x, y) for y in range(5, 18))
             and stroke(x+3, 8) and stroke(x+3, 14)
             and not stroke(x+3, 11) and not stroke(x-3, 11)]
    if len(icons) != 1:
        raise AssertionError(f"expected one Bluetooth icon, found {icons}")
    return icons[0]


def exercise_tray(guest, adapter, qmp):
    icon = tray_icon(guest)
    click(qmp, icon, 12)
    guest.screenshot("panel")
    if pixel(screenshot(guest), 839, 68) not in (bytes.fromhex("292a2e"), bytes.fromhex("f4f4f7")):
        raise AssertionError("Bluetooth status panel did not open")
    if adapter.commands != STARTUP:
        raise AssertionError("opening the panel must not start discovery")
    adapter.expect_search = True
    click(qmp, 956, 61)
    deadline = time.monotonic() + 8
    while time.monotonic() < deadline:
        adapter.pump()
        if adapter.commands[-1] != INQUIRY:
            continue
        screen = screenshot(guest)
        # Each of the three named fixtures should have a rendered row with
        # text and a separate class label on the right.
        def has_text(y, start, end):
            bg = pixel(screen, 980, y+12)
            return sum(pixel(screen, x, yy) != bg for yy in range(y-7, y+7)
                       for x in range(start, end)) > 45
        if all(has_text(y, 748, 900) and has_text(y, 916, 990) for y in (135, 169, 203)):
            break
    else:
        raise AssertionError("inquiry did not display three USB device results")
    guest.screenshot("results")
    click(qmp, 956, 61)
    deadline = time.monotonic() + 4
    while adapter.commands[-1] != CANCEL:
        if time.monotonic() > deadline:
            raise TimeoutError("Stop did not send HCI Inquiry Cancel")
        adapter.pump()
    time.sleep(.6)
    guest.screenshot("stopped")
    click(qmp, 967, 169)
    for count, shot in [(6, "compare"), (8, "encrypted")]:
        deadline = time.monotonic() + 6
        if count == 8 and (adapter.hid or adapter.audio):
            continue
        while len(adapter.commands) < count + len(STARTUP) + 2:
            if time.monotonic() > deadline:
                raise TimeoutError(f"pairing stalled before {shot}")
            adapter.pump()
        time.sleep(.6)
        # Continue servicing EP0 and bulk OUT immediately after encryption.
        guest.screenshot(shot)
        if count == 6:
            adapter.pump()
            if len(adapter.commands) != len(STARTUP) + 2 + count:
                raise AssertionError("accepted before user consent")
            click(qmp, 924, 229)
    if adapter.audio:
        for count, shot in [(5, "offer"), (11, "audio")]:
            deadline = time.monotonic() + 8
            while adapter.sent < count or adapter.acl or time.monotonic() < deadline - 6:
                if time.monotonic() > deadline:
                    raise TimeoutError(f"AVDTP stalled at {adapter.sent} packets")
                adapter.pump()
            if adapter.sent != count:
                raise AssertionError("unexpected audio routing before consent")
            guest.screenshot(shot)
            if count == 5:
                click(qmp, 924, 229)
        guest.key("esc")
        with ThreadPoolExecutor(1) as pool:
            play = pool.submit(guest.command, "play /System/bt.wav", timeout=10)
            deadline = time.monotonic() + 10
            while not play.done() or len(adapter.sbc) < 82*180:
                if time.monotonic() > deadline:
                    raise TimeoutError(f"audio stalled at {len(adapter.sbc)} bytes")
                adapter.pump()
            if b"Done." not in play.result():
                raise AssertionError(play.result())
        guest.log.with_suffix(".sbc").write_bytes(adapter.sbc)
        print(f"verified {len(adapter.sbc)//82} stereo SBC frames", flush=True)
        click(qmp, tray_icon(guest), 12)
        time.sleep(.6)
        click(qmp, 922, 199)
        time.sleep(.6)
        guest.screenshot("switch")
        count = len(adapter.commands)
        adapter.switching = True
        click(qmp, 924, 229)
        deadline = time.monotonic() + 8
        while len(adapter.commands) < count + len(STARTUP) + 4:
            adapter.pump()
            if time.monotonic() > deadline:
                raise TimeoutError("confirmed switch did not initiate pairing with the selected keyboard")
        guest.screenshot("switch-target")
        print("verified disconnect before switching peers", flush=True)
    if adapter.hid:
        deadline = time.monotonic() + 8
        while adapter.sent < 7 or adapter.acl:
            if time.monotonic() > deadline:
                raise TimeoutError(f"HID stalled at {adapter.sent} packets")
            adapter.pump()
        guest.screenshot("hid")
        # Exercise the native event path, without sending an emulated PS/2 key.
        panel = pixel(screenshot(guest), 839, 68)
        for key in (0x29, 0):  # Escape, release
            adapter.acl.append(struct.pack("<HHHH", 0x2001, 14, 10, 65)
                               + bytes([0xa1, 1, 0, 0, key, 0, 0, 0, 0, 0]))
        adapter.flush_acl()
        deadline = time.monotonic() + 4
        while adapter.acl or pixel(screenshot(guest), 839, 68) == panel:
            if time.monotonic() > deadline:
                raise TimeoutError("Bluetooth Escape did not dismiss the panel")
            adapter.pump()
        guest.screenshot("hid-escape")
        click(qmp, icon, 12)
        time.sleep(0.5)
        click(qmp, 922, 199)
        time.sleep(.6)
        guest.screenshot("switch")
        click(qmp, 788, 229)
        time.sleep(.6)
        guest.screenshot("cancelled")
        adapter.pump()  # Any HCI disconnect here is unexpected.
        click(qmp, 901, 279)
        time.sleep(2)
        guest.screenshot("settings")
        if adapter.manage:
            click(qmp, 910, 435)
            time.sleep(2.5)
            guest.screenshot("favorite")
            if pixel(screenshot(guest), 905, 435)[1] < 160:
                raise AssertionError("Settings did not enable favorite")
        guest.key("esc")
        time.sleep(0.5)
        print("verified HID boot channels and dismissed panel via Bluetooth Escape", flush=True)
    print("verified Bluetooth tray discovery and cancellation", flush=True)



def run(args, work, fail, restart=None):
    name = restart or ("timeout" if fail else "ready")
    with args.image.open("rb") as image:
        disk_format = "qcow2" if image.read(4) == b"QFI\xfb" else "raw"
    snapshot = "on"
    if args.bonds and not fail:
        private = work / "bonds.qcow2"
        if not restart:
            subprocess.run(["qemu-img", "create", "-f", "qcow2", "-F", disk_format,
                            "-b", str(args.image.resolve()), str(private)], check=True)
        args.image = private
        snapshot, disk_format = "off", "qcow2"
    serial = args.logs / f"{name}.serial"
    sock = work / f"{name}.sock"
    with socket.socket(socket.AF_UNIX) as listener, (args.logs / f"{name}.log").open("w") as log:
        listener.bind(str(sock))
        listener.listen()
        listener.settimeout(8)
        cmd = [args.qemu, "-enable-kvm", "-cpu", "host", "-smp", "4", "-m", "1024",
               "-nic", "none", "-display", "none", "-serial", f"file:{serial}",
               "-drive", f"if=pflash,readonly=on,format=raw,file={args.ovmf}",
               "-drive", f"id=disk0,if=none,snapshot={snapshot},format={disk_format},file={args.image}",
               "-device", "ahci,id=ahci0", "-device", "ide-hd,drive=disk0,bus=ahci0.0",
               "-device", ("qemu-xhci,id=bt" if args.xhci else "piix3-usb-uhci,id=bt"),
               "-chardev", f"socket,id=adapter,path={sock}",
               "-device", "usb-redir,chardev=adapter,bus=bt.0", "-no-reboot"]
        monitor = work / f"{name}.monitor"
        qmp = work / f"{name}.qmp"
        if args.query:
            cmd += ["-monitor", f"unix:{monitor},server=on,wait=off"]
        if args.tray:
            cmd += ["-qmp", f"unix:{qmp},server=on,wait=off"]
        proc = subprocess.Popen(cmd, stdout=log, stderr=subprocess.STDOUT)
        try:
            conn, _ = listener.accept()
            with conn, socket.socket(socket.AF_UNIX) as control, ThreadPoolExecutor(1) as pool:
                if args.query:
                    control.settimeout(8)
                    control.connect(str(monitor))
                    session = pool.submit(login, proc, control, serial)
                conn.settimeout(0.05)
                adapter = Adapter(conn, fail, args.xhci and not args.audio, args.audio, args.high_speed)
                adapter.manage = args.bonds
                adapter.restart = restart
                if restart:
                    deadline = time.monotonic() + 80
                    while not session.done() or (restart == "auto" and (adapter.sent < 7 or adapter.acl)):
                        adapter.pump()
                        if time.monotonic() > deadline:
                            raise TimeoutError("saved pairing did not reconnect")
                    guest = session.result()
                    deadline = time.monotonic() + 4
                    while time.monotonic() < deadline:
                        adapter.pump()
                    click(qmp, tray_icon(guest), 12)
                    time.sleep(.6)
                    guest.screenshot("bond")
                    if restart == "auto":
                        click(qmp, 851, 135)
                        deadline = time.monotonic() + 9
                        while len(adapter.commands) < 2 * len(STARTUP) + 8:
                            adapter.pump()
                            if time.monotonic() > deadline:
                                raise TimeoutError("manual disconnect did not reset controller")
                        time.sleep(2)
                        guest.screenshot("disconnected")
                    else:
                        click(qmp, 901, 181)
                        time.sleep(2)
                        guest.screenshot("settings")
                        view = screenshot(guest)
                        r, g, _ = pixel(view, 905, 435)
                        if g-r < 80 or pixel(view, 923, 484)[1] > 170:
                            raise AssertionError("favorite or manual disconnect did not persist")
                        click(qmp, 864, 532)
                        time.sleep(.4)
                        guest.screenshot("confirm")
                        click(qmp, 864, 532)
                        time.sleep(2.5)
                        guest.screenshot("forgotten")
                        if pixel(screenshot(guest), 905, 435) == pixel(view, 905, 435):
                            raise AssertionError("Settings did not remove the device")
                    print(restart, "restart passed", flush=True)
                    return
                sent_disconnect = False
                previous = 0
                deadline = time.monotonic() + (90 if args.query else 40)
                while time.monotonic() < deadline:
                    adapter.pump()
                    output = serial.read_text(errors="replace") if serial.exists() else ""
                    if any(s in output for s in ("PANIC", "EXCEPTION:", "DEADLOCK", "[FATAL]")):
                        raise AssertionError(f"kernel fault, see {serial}")
                    marker = "[BT] USB HCI stopped: timeout" if fail else f"[BT] HCI ready, address {ADDRESS}"
                    if args.query and not session.done():
                        continue
                    if output.count(marker) > previous and not sent_disconnect:
                        if args.query:
                            query(session.result(), b"controller failed" if fail else b"ready")
                        expected = [RESET] if fail else STARTUP
                        if adapter.commands != expected or (fail and "[BT] HCI ready" in output):
                            raise AssertionError("invalid adapter state")
                        if args.tray and previous and not fail:
                            exercise_tray(session.result(), adapter, qmp)
                        adapter.send(2)
                        sent_disconnect = True
                    if sent_disconnect and output.count("[BT] USB HCI detached") > previous:
                        if fail or previous:
                            if args.tray and previous and not fail:
                                guest = session.result()
                                guest.screenshot("detached")
                                guest.key("esc")
                                time.sleep(.5)
                            if args.query:
                                query(session.result(), b"no supported adapter attached")
                            print(name, "passed", flush=True)
                            return
                        # Reattach in this same guest. This exercises the port-poll
                        # path which enumerates while holding the UHCI lock.
                        previous += 1
                        sent_disconnect = False
                        adapter.commands.clear()
                        adapter.listening = False
                        adapter.attach()
                raise TimeoutError(f"{name} did not complete, see {serial}")
        finally:
            proc.terminate()
            proc.wait(timeout=5)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--image", type=Path, default=Path("build/anyos-uefi.img"))
    parser.add_argument("--qemu", default="qemu-system-x86_64")
    parser.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    parser.add_argument("--query", action="store_true", help="log in and check devlist --bluetooth")
    parser.add_argument("--tray", action="store_true", help="also click and check the Bluetooth panel")
    parser.add_argument("--logs", type=Path, default=Path("build/test-bluetooth"))
    parser.add_argument("--high-speed", action="store_true", help="xHCI with a 1024-byte event endpoint")
    parser.add_argument("--xhci", action="store_true", help="attach to a modern xHCI controller")
    parser.add_argument("--audio", action="store_true", help="test A2DP with a half-second 48 kHz stereo /System/bt.wav")
    parser.add_argument("--bonds", action="store_true", help="reboot private overlay to verify reconnection and manual disconnect")
    args = parser.parse_args()
    if args.audio and args.bonds:
        parser.error("--bonds requires the keyboard fixture")
    args.xhci |= args.high_speed
    args.xhci |= args.bonds
    args.tray |= args.bonds
    args.xhci |= args.audio
    args.tray |= args.audio
    args.query |= args.tray
    args.logs.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="anyos-hci-") as work:
        if args.bonds:
            for stage in (None, "auto", "manual"):
                run(args, Path(work), False, stage)
        else:
            for fail in (False, True):
                run(args, Path(work), fail)


if __name__ == "__main__":
    main()
