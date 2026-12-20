#!/usr/bin/env python3
"""Exercise a dual-mode boot mouse and precision pad on an isolated guest."""
import argparse
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import re
import socket
from struct import pack, unpack
import subprocess
import sys
import tempfile
import threading
import time

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'compat'))
from run import Guest

REPORT = bytes.fromhex(Path(__file__).with_suffix('.hex').read_text())
DEVICE = bytes([18, 1, 0, 2, 0, 0, 0, 64, 0xfe, 0xca, 4, 0, 0, 1, 0, 0, 0, 1])


def serve(listener, send_motion, reject_mode, signed, keyboard=False, bitmap=False):
    report = REPORT
    if keyboard:
        report = bytes.fromhex("05 01 09 06 a1 01 85 03 05 07 19 e0 29 e7 15 00 25 01 "
                               "75 01 95 08 81 02 95 01 75 08 81 01 95 06 75 08 15 00 "
                               "25 65 05 07 19 00 29 65 81 00 c0")
    if bitmap:
        report = bytes.fromhex("05 01 09 06 a1 01 85 03 05 07 19 e0 29 e7 15 00 25 01 "
                               "75 01 95 08 81 02 19 00 29 6f 95 70 81 02 c0")
    if signed:
        # Keep the original axis span but move zero into the middle.
        report = report.replace(bytes.fromhex("26 ff 0f"), bytes.fromhex("16 00 f8 26 ff 07"))
    hid = bytes([9, 33, 17, 1, 0, 1, 34]) + pack('<H', len(report))
    config = bytes([9, 2, 34, 0, 1, 1, 0, 128, 50, 9, 4, 0, 0, 1, 3, 1, 2, 0]) + hid + bytes([
        7, 5, 129, 3, 16, 0, 8,
    ])
    if keyboard:
        config = config[:15] + bytes(2) + config[17:]
    # Private USB redirection socket. Only the emulated HID endpoint is used.
    with listener.accept()[0] as sock, sock.makefile('rb') as f:
        sock.settimeout(70)
        send_lock = threading.Lock()
        precision = threading.Event()
        requested = threading.Event()
        fallback = threading.Event()
        poll = threading.Event()
        finished = threading.Event()

        def send(kind, data, ident=0):
            with send_lock:
                sock.sendall(pack('<IIQ' if kind else '<III', kind, len(data), ident) + data)

        def inject():
            while not send_motion.wait(.1):
                if finished.is_set():
                    return
            if keyboard:
                if not poll.wait(3):
                    return
                # A stray report ID must not type a prefix in the launcher.
                sequence = [(2, 4)] + [(3, ord(k)-93) for k in "terminal"] + [(3, 40)]
                for ident, (rid, key) in enumerate(sequence):
                    # Unplug with Enter held so detach exercises the release path.
                    for code in ((key,) if key == 40 else (key, 0)):
                        payload = bytes([rid, 0, 0, code]) + bytes(5)
                        if bitmap:
                            bits = (1 << code) if code else 0
                            payload = bytes([rid, 0]) + bits.to_bytes(14, 'little')
                        send(103, pack('<BBH', 129, 0, len(payload)) + payload, ident)
                        time.sleep(.095)
                return
            ready = fallback if reject_mode else precision
            if not (requested.wait(3) and ready.wait(3) and poll.wait(3)):
                return
            if reject_mode:
                for i in range(4):
                    send(103, pack('<BBH', 129, 0, 3) + bytes([0, 5, 4]), i)
                    time.sleep(.045)
                return
            for i, pos in enumerate((200, 400, 600, 800, 1000)):
                if signed:
                    pos -= 900
                packet = pack('<BBhh5xB', 4, 7, pos, pos, 1)
                send(103, pack('<BBH', 129, 0, len(packet)) + packet, i)
                time.sleep(.045)
            send(103, pack('<BBH', 129, 0, 12) + bytes([4]) + bytes(11), 5)

        def endpoints():
            send(4, pack('<I32s32s32s32s', 1, bytes([0]), bytes([3]), bytes([1]), bytes([2])))
            types, intervals = bytearray([255] * 32), bytearray(32)
            packets = [0] * 32
            types[0] = types[16] = 0
            packets[0] = packets[16] = 64
            types[17], intervals[17], packets[17] = 3, 8, 16
            send(5, types + intervals + bytes(32) + pack('<32H', *packets))

        send(0, pack('<64sI', b'anyOS synthetic touchpad', 0x72))
        thread = threading.Thread(target=inject, daemon=True)
        thread.start()
        header_size = 12
        try:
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
                    precision.clear()
                    requested.clear()
                    fallback.clear()
                    poll.clear()
                elif kind == 6:
                    endpoints()
                    send(8, bytes([0]) + data, ident)
                elif kind in (15, 16):
                    (poll.set if kind == 15 else poll.clear)()
                    try:
                        send(17, bytes([0, data[0]]), ident)
                    except (BrokenPipeError, ConnectionResetError):
                        if kind != 16:
                            raise
                        # QEMU can close the socket before the STOP ack.
                        break
                elif kind == 100:
                    ep, req, bm, _, value, index, size = unpack('<4B3H', data[:10])
                    status, result = 0, b''
                    descriptors = {0x100: DEVICE, 0x200: config, 0x2100: hid, 0x2200: report}
                    if req == 6 and value in descriptors:
                        result = descriptors[value][:size]
                    elif (bm, req, value, index, size) == (0x21, 9, 0x311, 0, 2) and data[10:] == bytes([17, 3]):
                        requested.set()
                        if reject_mode:
                            status = 4
                        else:
                            precision.set()
                    elif bm == 0x21 and req in (10, 11):
                        if req == 11 and value == 0:
                            precision.clear()
                            if requested.is_set():
                                fallback.set()
                    else:
                        status = 4
                    actual = len(result) if bm & 128 else size
                    send(100, pack('<4B3H', ep, req, bm, status, value, index, actual) + result, ident)
        finally:
            finished.set()
            thread.join(4)
        if keyboard:
            return True
        return requested.is_set() and (fallback if reject_mode else precision).is_set()


def run(args, work, send_motion):
    log = args.log.absolute()
    log.write_text('')
    with args.disk.open('rb') as image:
        fmt = 'qcow2' if image.read(4) == b'QFI\xfb' else 'raw'
    monitor = work / 'monitor'
    cmd = [
        args.qemu, '-enable-kvm', '-cpu', 'host', '-smp', '2', '-m', '2048',
        '-display', 'none', '-vga', 'std', '-no-reboot', '-nic', 'none',
        '-drive', f'if=pflash,readonly=on,format=raw,file={args.firmware}',
        '-drive', f'if=none,id=os,format={fmt},snapshot=on,file={args.disk.absolute()}',
        '-device', 'ahci,id=ahci0', '-device', 'ide-hd,drive=os,bus=ahci0.0',
        '-device', f'{args.controller},id=usb', '-chardev', f'socket,id=fixture,path={work / "device"}',
        '-device', 'usb-redir,id=pad,bus=usb.0,chardev=fixture',
        '-serial', f'file:{log}', '-monitor', f'unix:{monitor},server=on,wait=off',
    ]
    proc = subprocess.Popen(cmd)
    try:
        with socket.socket(socket.AF_UNIX) as sock:
            sock.settimeout(5)
            for _ in range(100):
                if monitor.exists() or proc.poll() is not None:
                    break
                time.sleep(.1)
            sock.connect(str(monitor))
            guest = Guest(proc, sock, log, False)
            guest.login(False, standard_user=True)
            if args.keyboard or args.bitmap:
                assert b'registered Keyboard' in log.read_bytes()
                guest.key("alt-r")
                guest.wait(rb"first_present tid=[\s\S]{0,256}?\bsize=580x64\b")
                time.sleep(.3)
                send_motion.set()
                guest.wait(rb"spawn: '/Applications/Terminal.app' -> T", 12)
                guest.send('device_del pad')
                guest.wait(rb'USB: removed device .*cafe:0004', 6)
                print("PASS HID report keyboard typed terminal command and detached")
                return
            registered = b'registered Mouse' if args.reject_mode else b'registered Touchpad'
            if registered not in log.read_bytes():
                raise RuntimeError(f'missing registration marker {registered}')

            def cursor():
                pattern = rb'\[cursor-hb\] virt=\((\d+),(\d+)\)'
                match = re.search(pattern, guest.wait(pattern, 24))
                return tuple(map(int, match.groups()))

            before = cursor()
            send_motion.set()
            marker = rb'\(Mouse\) data: n=3' if args.reject_mode else rb'\(Pointer\) data: n=12'
            guest.wait(marker, 6)
            after = cursor()
            if after[0] <= before[0] or after[1] <= before[1]:
                raise RuntimeError(f'no positive motion from {before} to {after}')
            if args.signed and (after[0] - before[0], after[1] - before[1]) != (200, 150):
                raise RuntimeError(f'incorrect zero crossing from {before} to {after}')
            guest.send('device_del pad')
            guest.wait(rb'USB: removed device .*cafe:0004', 6)
            mode = 'boot fallback' if args.reject_mode else 'precision mode'
            print(f'PASS {mode}, cursor {before} -> {after}, detach')
    finally:
        proc.terminate()
        proc.wait(timeout=10)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument('--bitmap', action='store_true', help='numbered report keyboard with NKRO bitfield')
    mode.add_argument('--keyboard', action='store_true', help='numbered report keyboard, no boot protocol')
    mode.add_argument('--signed', action='store_true', help='cross zero with signed coordinates')
    mode.add_argument('--reject-mode', action='store_true', help='stall SET_REPORT and require boot fallback')
    parser.add_argument('--disk', type=Path, required=True)
    parser.add_argument('--log', type=Path, required=True)
    parser.add_argument('--firmware', default='/usr/share/qemu/OVMF.fd')
    parser.add_argument('--controller', choices=('qemu-xhci', 'pci-ohci'), default='qemu-xhci')
    parser.add_argument('--qemu', default='qemu-system-x86_64')
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as tmp, socket.socket(socket.AF_UNIX) as listener:
        listener.bind(str(Path(tmp) / 'device'))
        listener.listen(1)
        listener.settimeout(10)
        trigger = threading.Event()
        with ThreadPoolExecutor(max_workers=1) as pool:
            fixture = pool.submit(serve, listener, trigger, args.reject_mode, args.signed, args.keyboard or args.bitmap, args.bitmap)
            try:
                run(args, Path(tmp), trigger)
            finally:
                selected = fixture.result()
            if not selected:
                raise RuntimeError('unexpected HID mode')
