#!/usr/bin/env python3
"""Provide a synthetic USB joystick to an isolated anyOS test VM.

Pass a fresh Unix socket path inside a private directory. Use QEMU's
usb-redir connected to this socket on a test xHCI controller. No physical
input device or USB bus is opened. Stop the fixture to exercise unplug.
"""
import argparse
from pathlib import Path
import socket
from struct import pack, unpack
import threading

REPORT = bytes.fromhex("05 01 09 05 a1 01 09 30 09 31 15 00 26 ff 00 75 08 95 02 "
                       "81 02 05 09 19 01 29 08 15 00 25 01 75 01 95 08 81 02 c0")
DEVICE = bytes.fromhex("12 01 00 02 00 00 00 40 fe ca 05 00 00 01 00 00 00 01")
HID = bytes([9, 33, 17, 1, 0, 1, 34]) + pack('<H', len(REPORT))
CONFIG = bytes.fromhex("09 02 22 00 01 01 00 80 32 09 04 00 00 01 03 00 00 00") + HID + bytes([
    7, 5, 129, 3, 8, 0, 10,
])


def serve(sock):
    send_lock = threading.Lock()
    enabled = threading.Event()
    finished = threading.Event()

    def send(kind, data, ident=0):
        with send_lock:
            sock.sendall(pack('<IIQ' if kind else '<III', kind, len(data), ident) + data)

    def inject():
        ident = 0
        while not finished.wait(.15):
            if enabled.is_set():
                val = ident % 2
                try:
                    send(103, pack('<BBHBBB', 129, 0, 3, 0x34 + val, 0x79, val), ident)
                except OSError:
                    return
                ident += 1

    def endpoints():
        send(4, pack('<I32s32s32s32s', 1, bytes(1), bytes([3]), bytes(1), bytes(1)))
        types, intervals = bytearray([255] * 32), bytearray(32)
        packets = [0] * 32
        types[0] = types[16] = 0
        packets[0] = packets[16] = 64
        types[17], intervals[17], packets[17] = 3, 10, 8
        send(5, types + intervals + bytes(32) + pack('<32H', *packets))

    send(0, pack('<64sI', b'anyOS synthetic gamepad', 0x72))
    thread = threading.Thread(target=inject, daemon=True)
    thread.start()
    header_size = 12
    try:
        with sock.makefile('rb') as f:
            while header := f.read(header_size):
                kind, length, ident = unpack('<III' if header_size == 12 else '<IIQ', header)
                header_size = 16
                if length > 65536:
                    raise RuntimeError('oversized fixture packet')
                data = f.read(length)
                if kind == 0:
                    endpoints()
                    send(1, bytes([1]) + DEVICE[4:7] + DEVICE[8:14])
                elif kind == 3:
                    enabled.clear()
                elif kind == 6:
                    endpoints()
                    send(8, bytes([0]) + data, ident)
                elif kind in (15, 16):
                    try:
                        send(17, bytes([0, data[0]]), ident)
                    except (BrokenPipeError, ConnectionResetError):
                        if kind != 16:
                            raise
                        # QEMU may close the socket before the STOP acknowledgement.
                        break
                    (enabled.set if kind == 15 else enabled.clear)()
                    print("Polling" if kind == 15 else "Stopped", flush=True)
                elif kind == 100:
                    ep, req, bm, _, value, index, size = unpack('<4B3H', data[:10])
                    descriptors = {0x100: DEVICE, 0x200: CONFIG, 0x2100: HID, 0x2200: REPORT}
                    if req == 6 and value in descriptors:
                        status, result = 0, descriptors[value][:size]
                    else:
                        status, result = 4, b''
                    send(100, pack('<4B3H', ep, req, bm, status, value, index, len(result))
                         + result, ident)
    finally:
        finished.set()
        thread.join(2)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('socket', type=Path)
    path = parser.parse_args().socket
    with socket.socket(socket.AF_UNIX) as server:
        server.bind(str(path))
        try:
            server.listen(1)
            with server.accept()[0] as connection:
                serve(connection)
        finally:
            path.unlink(missing_ok=True)
