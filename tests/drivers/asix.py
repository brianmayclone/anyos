#!/usr/bin/env python3
"""ASIX and SMSC USB Ethernet usbredir fixtures. One local socketpair, no outside traffic."""
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from struct import pack, unpack
import argparse
import select
import socket
import tempfile
import time
from threading import Event

import ax88179_peer
import smsc95xx_peer
from ncm import run, check
from ethernet_peer import CLIENT, SERVER, Peer, echo, ip_packet

DEVICE = bytes.fromhex('12 01 0002 ff ff 00 40 950b 2077 0100 000000 01')


def packet(frame):
    n = len(frame)
    return pack('<HH', n, n ^ 65535) + frame + bytes(n % 2)


def unpack_ax88772(block, mps):
    """Return a frame only after validating the complete USB OUT transfer."""
    check(len(block) >= 4, 'short TX header')
    size, inverse = unpack('<HH', block[:4])
    check(size ^ inverse == 65535 and 14 <= size <= 1514, 'TX length')
    end = 4 + size
    check(len(block) >= end, f'short TX frame: buffered {len(block)}, expected at least {end}')
    padding = bytes.fromhex('0000ffff') if end % mps == 0 else b''
    check(block[end:] == padding, 'TX padding')
    return bytes(block[4:end])


class EchoTrace:
    """Track variable-size probes at the two ends of the usbredir fixture."""
    def __init__(self, count):
        self.count = count
        self.stages = {}
        self.headers = {}

    def sequence(self, frame, kind):
        if (len(frame) < 42 or frame[12:15] != b'\x08\x00\x45' or frame[23] != 1
                or frame[34:36] != bytes([kind, 0]) or frame[38:40] != b'\x00\x05'):
            return None
        seq, = unpack('!H', frame[40:42])
        if seq >= self.count:
            return None
        return seq

    def outgoing(self, block, token):
        if len(block) < 46:
            return
        seq = self.sequence(block[4:46], 0)
        if seq is not None:
            # After an aborted transfer this buffer may contain a later write.
            self.stages[seq] = f'USB OUT buffered ({len(block)} bytes, token {token})'

    def decode_out(self, block, mps, fragments):
        """Describe observed usbredir boundaries on failure, never salvage a reply."""
        try:
            return unpack_ax88772(block, mps)
        except RuntimeError as error:
            details = []
            for offset, token, stamp in fragments:
                gap = (stamp - fragments[0][2]) // 1_000_000
                detail = f"offset={offset} token={token} +{gap}ms"
                seq = self.sequence(block[offset + 4:offset + 46], 0)
                if seq is not None:
                    payload = echo(0, seq, self.count)
                    size = 34 + len(payload)
                    if block[offset:offset + 4] == pack('<HH', size, size ^ 65535):
                        detail += f" echo-header={seq}"
                        if block[offset + 38:offset + 4 + size] == payload:
                            detail += " complete-icmp"
                details.append(detail)
            raise RuntimeError(f"{error} USB OUT fragments: {', '.join(details)}") from error

    def record(self, frame, kind):
        seq = self.sequence(frame, kind)
        if seq is not None:
            self.stages[seq] = 'queued' if kind == 8 else 'reply decoded'
        return seq

    def aggregate(self, seq, block):
        # The AX88772 fixture prepends one padded 64-byte record.
        if seq is not None:
            self.headers[seq] = (len(block), block[:4], block[64:68])

    def sent(self, seq, token):
        if seq is not None:
            self.stages[seq] = f'last USB IN fragment sent (token {token})'

    def report(self, replies):
        seq = next((i for i in range(self.count) if i not in replies), None)
        if seq is not None:
            result = f"first missing echo {seq}: {self.stages.get(seq, 'not seen by fixture')}"
            if seq in self.headers:
                size, first, second = self.headers[seq]
                result += f" AX88772 n={size} h0={first.hex()} h64={second.hex()}"
            return result
        return f"{sum(stage == 'reply decoded' for stage in self.stages.values())} replies decoded"


class DelayedReceive:
    """Hold the first variable echo on the USB side while still serving control."""
    poll = ((64, 6, 0, 0, 0), (192, 7, 16, 1, 2), (192, 7, 16, 1, 2),
            (192, 7, 16, 4, 2), (192, 7, 16, 5, 2), (64, 10, 0, 0, 0))

    def __init__(self, milliseconds):
        self.seconds = milliseconds / 1000
        self.start = None
        self.released = None
        self.status = Event()
        self.position = 0

    def hold(self, seq, now):
        if seq != 0 or self.released is not None:
            return False
        if self.start is None:
            self.start = now
        if now < self.start + self.seconds:
            return True
        self.released = now
        print(f"USB IN echo 0 held for {now - self.start:.3f}s", flush=True)
        return False

    def timeout(self, now):
        if self.start is not None and self.released is None:
            return max(0, self.start + self.seconds - now)
        return 45

    def control(self, request, now):
        if self.start is None or self.status.is_set():
            return
        if request == self.poll[0]:
            print(f"PHY start +{now - self.start:.3f}s from hold", flush=True)
        if self.released is None:
            return
        # Ignore partial polls straddling release. Both latched status reads
        # and the final handoff to hardware MII control must be observed.
        if request == self.poll[self.position]:
            self.position += 1
        else:
            self.position = int(request == self.poll[0])
        if self.position == len(self.poll):
            print(f"PHY poll served +{now - self.released:.3f}s after release", flush=True)
            self.status.set()


class Cable(Peer):
    def __init__(self, sock, benchmark, transport, variable_count):
        self.transport = transport
        self.delay = None
        self.trace = EchoTrace(variable_count)
        self.name = {ax88179_peer: b"AX88179", smsc95xx_peer: b"LAN95xx", None: b"AX88772"}[transport]
        self.benchmark = benchmark
        super().__init__(sock, variable_count)
        self.unplug = Event()
        self.stopped = Event()
        self.restarted = Event()

    def variable_echoes(self):
        try:
            super().variable_echoes()
        finally:
            print(self.name.decode(), self.trace.report(self.replies), flush=True)

    def exercise(self, guest):
        super().exercise(guest)
        if self.delay:
            check(self.delay.status.wait(2), 'no complete PHY poll after delayed receive')
            print("PASS PHY poll after delayed USB IN")
        if not self.benchmark:
            return

        def keyboard():
            start = time.monotonic()
            guest.enter('ping')
            guest.wait(rb"spawn: '/System/bin/ping'", 5)
            return time.monotonic() - start

        self.replies.clear()
        with ThreadPoolExecutor(max_workers=1) as pool:
            typing = pool.submit(keyboard)
            start = time.monotonic()
            for group in range(256):
                for i in range(16):
                    seq = self.variable_count + group * 16 + i
                    self.send(ip_packet(1, echo(8, seq, self.variable_count)))
                self.serve(lambda: len(self.replies) >= (group + 1) * 16, 5)
            elapsed = time.monotonic() - start
            key_time = typing.result()
        expected = range(self.variable_count, self.variable_count + 4096)
        check(self.replies == set(expected), 'incorrect burst responses')
        print(f'PASS 4096 short echoes in {elapsed:.3f}s ({4096/elapsed:.1f} frames/s) USB keyboard command {key_time:.3f}s')

    def cycle(self):
        self.unplug.set()
        check(self.stopped.wait(5), "MAC did not stop after PHY lost carrier")
        time.sleep(3)
        self.unplug.clear()
        check(self.restarted.wait(5), "MAC did not restart on link-up")
        self.lease()
        print("PASS cable removal, reconnect and renewed DHCP")


def emulate(listener, controller, lan, cable):
    transport = cable.transport
    device = transport.DEVICE if transport else DEVICE
    registers = transport.Registers(cable) if transport else None
    full = controller == 'pci-ohci'
    mps = 64 if full else 512
    config = bytes([
        9, 2, 39, 0, 1, 1, 0, 128, 50,
        9, 4, 0, 0, 3, 255, 255, 0, 0,
        7, 5, 131, 3, 8, 0, 8,
        7, 5, 129, 2, *pack('<H', mps), 0,
        7, 5, 2, 2, *pack('<H', mps), 0,
    ])
    with listener.accept()[0] as sock:
        def send(kind, data, ident=0):
            sock.sendall(pack('<IIQ' if kind else '<III', kind, len(data), ident) + data)

        def endpoints():
            send(4, pack('<I32s32s32s32s', 1, b'\0', b'\xff', b'\xff', b'\0'))
            types, intervals = bytearray([255] * 32), bytearray(32)
            packets = [0] * 32
            types[0] = types[16] = 0
            packets[0] = packets[16] = 64
            types[19], intervals[19], packets[19] = 3, 8, 8
            for ep in (2, 17):
                types[ep], packets[ep] = 2, mps
            send(5, types + intervals + bytes(32) + pack('<32H', *packets))

        def control(req, bm, value, index, payload):
            if req == 6 and bm == 128:
                return {0x100: device, 0x200: config}.get(value)
            if transport:
                return registers.request(req, bm, value, index, payload)
            if bm == 192:
                if req == 0x19:
                    return bytes([255, 16])
                if req == 0x13:
                    return CLIENT
                if req == 7 and value == 16:
                    return pack('<H', {1: 0 if cable.unplug.is_set() else 0x24, 4: 0x1e1, 5: 0x1e1}[index])
            if bm == 64:
                if req == 8:
                    check(value == 16 and payload == pack('<H', {4: 0x1e1, 0: 0x1200}[index]), 'PHY')
                if req == 0x1b and value == 4:
                    cable.stopped.set()
                if req == 0x1b and value == 0x306 and cable.stopped.is_set():
                    cable.restarted.set()
                if req in (0x20, 0x10, 0x1b):
                    states.append((req, value))
                return b''
            return None

        send(0, pack('<64sI', b'USB NIC fixture', 0x72))
        states, incoming, replies = [], [], []
        outgoing = bytearray()
        fragments = []
        header_size = 12
        burst = []
        while True:
            timeout = cable.delay.timeout(time.monotonic()) if cable.delay else 45
            ready = select.select([sock, lan], [], [], timeout)[0]
            check(ready or timeout < 45, 'timeout')
            if lan in ready:
                length, = unpack('!I', lan.recv(4, socket.MSG_WAITALL))
                frame = lan.recv(length, socket.MSG_WAITALL)
                if length == 60 and frame[23] == 1 and frame[34] == 8:
                    burst.append(frame)
                    if len(burst) == 16:
                        block = (transport.block(burst) if transport else
                                 b''.join(map(packet, burst)) + bytes.fromhex('0000ffff'))
                        replies.append((block, None))
                        burst.clear()
                else:
                    filler = CLIENT + SERVER + b'\x88\xb5' + bytes(45)
                    block = transport.block([filler, frame]) if transport else packet(filler) + packet(frame)
                    seq = cable.trace.record(frame, 8)
                    if transport is None:
                        cable.trace.aggregate(seq, block)
                    replies.append((block, seq))
            if sock in ready:
                header = sock.recv(header_size, socket.MSG_WAITALL)
                if not header:
                    break
                kind, length, ident = unpack('<III' if header_size == 12 else '<IIQ', header)
                header_size = 16
                check(length <= 65536, 'oversized packet')
                data = sock.recv(length, socket.MSG_WAITALL)
                if kind == 0:
                    endpoints()
                    send(1, bytes([1 if full else 2]) + device[4:7] + device[8:14])
                elif kind == 6:
                    endpoints()
                    send(8, bytes([0]) + data, ident)
                elif kind == 100:
                    ep, req, bm, _, value, index, size = unpack('<4B3H', data[:10])
                    result = control(req, bm, value, index, data[10:])
                    status = 4 if result is None else 0
                    result = (result or b'')[:size]
                    n = len(result) if bm & 128 else size
                    send(100, pack('<4B3H', ep, req, bm, status, value, index, n) + result, ident)
                    if cable.delay and status == 0:
                        cable.delay.control((bm, req, value, index, size), time.monotonic())
                elif kind == 101:
                    ep, _, n, stream, high = unpack('<BBHIH', data[:10])
                    if ep == 129:
                        if full and not replies:
                            send(101, pack('<BBHIH', 129, 0, 0, 0, 0), ident)
                        else:
                            incoming.append((ident, n))
                    else:
                        check(ep == 2, 'wrong output endpoint')
                        if not transport and len(data) > 10:
                            fragments.append((len(outgoing), ident, time.monotonic_ns()))
                        outgoing.extend(data[10:])
                        if transport:
                            assert registers.active
                            frame = transport.unpack_packet(outgoing, mps)
                            if frame:
                                cable.trace.record(frame, 0)
                                lan.sendall(pack('!I', len(frame)) + frame)
                                outgoing.clear()
                        else:
                            cable.trace.outgoing(outgoing, ident)
                            if n % mps:
                                frame = cable.trace.decode_out(outgoing, mps, fragments)
                                fragments.clear()
                                cable.trace.record(frame, 0)
                                lan.sendall(pack('!I', len(frame)) + frame)
                                outgoing.clear()
                        send(101, data[:10], ident)
            while incoming and replies:
                block, seq = replies[0]
                if cable.delay and cable.delay.hold(seq, time.monotonic()):
                    break
                token, limit = incoming.pop(0)
                data = block[:limit]
                send(101, pack('<BBHIH', 129, 0, len(data), 0, 0) + data, token)
                if len(data) == len(block):
                    cable.trace.sent(seq, token)
                    replies.pop(0)
                else:
                    replies[0] = (block[limit:], seq)
        if transport:
            assert registers.active and cable.restarted.is_set()
            return
        check(states[:7] == [(32,0),(32,72),(32,8),(32,40),(16,0),(16,138),(27,774)], str(states))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    family = parser.add_mutually_exclusive_group()
    family.add_argument('--ax88179', action='store_const', dest='transport', const=ax88179_peer)
    family.add_argument('--smsc95xx', action='store_const', dest='transport', const=smsc95xx_peer)
    parser.add_argument('--variable-count', type=int, choices=(256, 4096, 16384, 61440), default=256,
                        help='variable-size echoes in batches of eight after reconnect (default 256, reserve 4096 IDs for benchmark)')
    parser.add_argument('--delay-in', type=int, choices=(50, 600),
                        help='hold the first AX88772 echo on pci-ohci (milliseconds)')
    parser.add_argument('--benchmark', action='store_true')
    parser.add_argument('--disk', type=Path, required=True)
    parser.add_argument('--log', type=Path, required=True)
    parser.add_argument('--firmware', default='/usr/share/qemu/OVMF.fd')
    parser.add_argument('--qemu', default='qemu-system-x86_64')
    parser.add_argument('--controller', choices=('qemu-xhci','pci-ohci'), default='qemu-xhci')
    args = parser.parse_args()
    if args.delay_in and (args.transport or args.controller != 'pci-ohci'):
        parser.error('--delay-in requires AX88772 on pci-ohci')
    with tempfile.TemporaryDirectory() as tmp, socket.socket(socket.AF_UNIX) as listener:
        listener.bind(str(Path(tmp)/'device'))
        listener.listen()
        left,right=socket.socketpair()
        with left,right,ThreadPoolExecutor(max_workers=1) as pool:
            peer = Cable(left, args.benchmark, args.transport, args.variable_count)
            if args.delay_in:
                peer.delay = DelayedReceive(args.delay_in)
            fixture=pool.submit(emulate,listener,args.controller,right,peer)
            try:
                run(args,Path(tmp)/'monitor',peer)
            finally:
                fixture.result()
