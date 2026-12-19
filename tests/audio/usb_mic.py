#!/usr/bin/env python3
"""Synthetic UAC1 microphone for usb-redir over a private Unix socket."""
import math
from pathlib import Path
import select
import socket
from struct import pack, unpack
import sys
import time

# Full speed, fixed-rate mono with an input, feature unit and streaming terminal.
DEVICE = bytes([18, 1, 0, 2, 0, 0, 0, 64, 0xfe, 0xca, 3, 0, 0, 1, 0, 0, 0, 1])
FUNCTION = bytes([
    9, 4, 0, 0, 0, 1, 1, 0, 0,
    9, 36, 1, 0, 1, 39, 0, 1, 1,
    12, 36, 2, 1, 1, 2, 0, 1, 0, 0, 0, 0,
    9, 36, 6, 2, 1, 1, 0, 0, 0,
    9, 36, 3, 3, 1, 1, 0, 2, 0,
    9, 4, 1, 0, 0, 1, 2, 0, 0,
    9, 4, 1, 1, 1, 1, 2, 0, 0,
    7, 36, 1, 3, 0, 1, 0,
    11, 36, 2, 1, 1, 2, 16, 1, 128, 187, 0,
    9, 5, 129, 13, 96, 0, 1, 0, 0,
    7, 37, 1, 0, 0, 0, 0,
])
CONFIG = bytes([9, 2, len(FUNCTION) + 9, 0, 2, 1, 0, 128, 50]) + FUNCTION
PERIOD = pack('<48h', *(round(10000 * math.sin(math.tau * i / 48)) for i in range(48)))


def serve(listener):
    with listener.accept()[0] as sock, sock.makefile('rb', buffering=0) as f:
        sock.settimeout(45)

        def send(kind, payload, ident=0):
            sock.sendall(pack('<IIQ' if kind else '<III', kind, len(payload), ident) + payload)

        def receive(length):
            buf = bytearray()
            while len(buf) < length:
                piece = f.read(length - len(buf))
                if not piece:
                    raise EOFError
                buf.extend(piece)
            return bytes(buf)

        def endpoints(active):
            types, intervals, interfaces = bytearray([255] * 32), bytearray(32), bytearray(32)
            packets = [0] * 32
            types[0] = types[16] = 0
            packets[0] = packets[16] = 64
            if active:
                types[17], intervals[17], interfaces[17], packets[17] = 1, 1, 1, 96
            send(5, types + intervals + interfaces + pack('<32H', *packets))

        def interfaces():
            send(4, pack('<I32s32s32s32s', 2, bytes([0, 1]), bytes([1, 1]),
                         bytes([1, 2]), bytes(32)))

        send(0, pack('<64sI', b'anyOS synthetic microphone', 0x72))
        header_size = 12
        active = False
        next_packet = None
        packets = 0
        while True:
            if next_packet is not None:
                timeout = max(0, next_packet - time.monotonic())
                if not select.select([sock], [], [], timeout)[0]:
                    send(102, bytes([129, 0, 96, 0]) + PERIOD, packets)
                    next_packet = max(next_packet + .001, time.monotonic() - .02)
                    packets += 1
                    continue
            try:
                header = receive(header_size)
            except EOFError:
                break
            kind, length, ident = unpack('<III' if header_size == 12 else '<IIQ', header)
            header_size = 16
            if length > 65536:
                raise RuntimeError('oversized fixture packet')
            data = receive(length)
            if kind == 0:
                interfaces()
                endpoints(False)
                send(1, bytes([1]) + DEVICE[4:7] + DEVICE[8:14])
            elif kind == 6:
                interfaces()
                endpoints(False)
                send(8, bytes([0]) + data, ident)
            elif kind == 9:
                active = data == bytes([1, 1])
                print('alternate', int(active), 'packets', packets, flush=True)
                if not active:
                    next_packet = None
                endpoints(active)
                send(11, bytes([0]) + data, ident)
            elif kind in (12, 13):
                if kind == 12 and (not active or data[0] != 129):
                    raise RuntimeError('invalid start')
                next_packet = time.monotonic() if kind == 12 else None
                print('start' if kind == 12 else 'stop', 'packets', packets, flush=True)
                send(14, bytes([0, data[0]]), ident)
            elif kind == 100:
                ep, req, bm, _, value, index, size = unpack('<4B3H', data[:10])
                status, result = 4, b''
                if req == 6 and value in (0x100, 0x200):
                    result = (DEVICE if value == 0x100 else CONFIG)[:size]
                    status = 0
                send(100, pack('<4B3H', ep, req, bm, status, value, index, len(result)) + result, ident)
        return packets


if __name__ == '__main__':
    with socket.socket(socket.AF_UNIX) as listener:
        listener.bind(str(Path(sys.argv[1])))
        listener.listen(1)
        listener.settimeout(45)
        try:
            print('packets', serve(listener))
        except (BrokenPipeError, ConnectionResetError):
            # device_del disposes of the socket before the last STOP ack.
            print('fixture disconnected')
