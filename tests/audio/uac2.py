#!/usr/bin/env python3
"""A local synthetic UAC2 speaker for QEMU usb-redir. No host USB or audio."""
import argparse
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import socket
from struct import pack, unpack
import tempfile
import wave

from playback import analyze, make_iso, play

# One high-speed USB Audio 2.0 function. Clock entity 7 is programmable.
DEVICE = bytes([18, 1, 0, 2, 0xef, 2, 1, 64, 0xfe, 0xca, 2, 0, 0, 1, 0, 0, 0, 1])
FUNCTION = bytes([
    8, 11, 0, 2, 1, 0, 32, 0,
    9, 4, 0, 0, 0, 1, 1, 32, 0,
    9, 36, 1, 0, 2, 1, 46, 0, 0,
    8, 36, 10, 7, 7, 7, 0, 0,
    17, 36, 2, 3, 1, 1, 0, 7, 2, 3, 0, 0, 0, 0, 0, 0, 0,
    12, 36, 3, 4, 1, 3, 0, 3, 7, 0, 0, 0,
    9, 4, 1, 0, 0, 1, 2, 32, 0,
    9, 4, 1, 1, 1, 1, 2, 32, 0,
    16, 36, 1, 3, 0, 1, 1, 0, 0, 0, 2, 3, 0, 0, 0, 0,
    6, 36, 2, 1, 2, 16,
    7, 5, 1, 13, 192, 0, 4,
    8, 37, 1, 0, 0, 0, 0, 0,
])
CONFIG = bytes([9, 2, len(FUNCTION) + 9, 0, 2, 1, 0, 128, 50]) + FUNCTION


def serve(listener):
    # usbredir wire protocol. Negotiate 64-bit IDs, version and packet sizes.
    with listener.accept()[0] as sock, sock.makefile('rb') as f:
        sock.settimeout(45)

        def send(kind, payload, ident=0):
            sock.sendall(pack('<IIQ' if kind else '<III', kind, len(payload), ident) + payload)

        def endpoints(active):
            types, intervals, interfaces = bytearray([255] * 32), bytearray(32), bytearray(32)
            packets = [0] * 32
            types[0] = types[16] = 0
            packets[0] = packets[16] = 64
            if active:
                types[1], intervals[1], interfaces[1], packets[1] = 1, 4, 1, 192
            send(5, types + intervals + interfaces + pack('<32H', *packets))

        def interfaces():
            send(4, pack('<I32s32s32s32s', 2, bytes([0, 1]), bytes([1, 1]),
                         bytes([1, 2]), bytes([32, 32])))

        pcm = bytearray()
        rate = 44100
        checked = ranged = readback = False
        active = False
        send(0, pack('<64sI', b'anyOS UAC2 fixture', 0x72))
        size_header = 12
        while header := f.read(size_header):
            kind, length, ident = unpack('<III' if size_header == 12 else '<IIQ', header)
            size_header = 16
            if length > 65536:
                raise RuntimeError('oversized fixture packet')
            data = f.read(length)
            if kind == 0:
                interfaces()
                endpoints(False)
                send(1, bytes([2]) + DEVICE[4:7] + DEVICE[8:14])
            elif kind == 6:
                interfaces()
                endpoints(False)
                send(8, bytes([0]) + data, ident)
            elif kind == 9:
                active = data == bytes([1, 1])
                endpoints(active)
                send(11, bytes([0]) + data, ident)
            elif kind in (12, 13):
                send(14, bytes([0, data[0]]), ident)
            elif kind == 100:
                ep, req, bm, _, value, index, size = unpack('<4B3H', data[:10])
                status, result = 0, b''
                if req == 6 and value in (0x100, 0x200):
                    result = (DEVICE if value == 0x100 else CONFIG)[:size]
                elif (bm, req, value, index) == (0xa1, 1, 256, 0x700):
                    readback = rate == 48000
                    result = pack('<I', rate)
                elif (bm, req, value, index) == (0xa1, 2, 256, 0x700):
                    ranged = size == 26
                    result = pack('<H6I', 2, 44100, 44100, 0, 48000, 48000, 0)[:size]
                elif (bm, req, value, index) == (0x21, 1, 256, 0x700) and data[10:] == pack('<I', 48000):
                    if not ranged or active:
                        raise RuntimeError("unverified clock range or interface already active")
                    rate = 48000
                elif (bm, req, value, index) == (0xa1, 1, 512, 0x700):
                    checked = rate == 48000 and readback
                    result = bytes([int(checked)])
                else:
                    status = 4
                actual = len(result) if bm & 128 else size
                send(100, pack('<4B3H', ep, req, bm, status, value, index, actual) + result, ident)
            elif kind == 102:
                if not (active and checked and data[:4] == bytes([1, 0, 192, 0]) and len(data) == 196):
                    raise RuntimeError('invalid audio packet or unverified clock')
                pcm.extend(data[4:])
        return pcm


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--image', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--qemu', default='qemu-system-x86_64')
    parser.add_argument('--ovmf', default='/usr/share/qemu/OVMF.fd')
    args = parser.parse_args()
    args.image = args.image.resolve(strict=True)
    work = args.output.resolve()
    work.mkdir(parents=True, exist_ok=True)
    make_iso(work)
    with tempfile.TemporaryDirectory() as tmp, socket.socket(socket.AF_UNIX) as listener:
        path = str(Path(tmp) / 'device')
        listener.bind(path)
        listener.listen(1)
        listener.settimeout(8)
        devices = ['-device', 'qemu-xhci,id=usb', '-chardev', f'socket,id=fixture,path={path}',
                   '-device', 'usb-redir,bus=usb.0,chardev=fixture']
        with ThreadPoolExecutor(max_workers=1) as pool:
            speaker = pool.submit(serve, listener)
            try:
                play(args, work, 'uac2', devices=devices)
            finally:
                pcm = speaker.result()
    wav = work / 'uac2-packets.wav'
    with wave.open(str(wav), 'wb') as sink:
        sink.setparams((2, 2, 48000, 0, 'NONE', ''))
        sink.writeframes(pcm)
    analyze(wav)
    print('PASS UAC2 clock switch, validity and stereo PCM')


if __name__ == '__main__':
    main()
