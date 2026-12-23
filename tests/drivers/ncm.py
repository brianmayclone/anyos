#!/usr/bin/env python3
"""A local usbredir CDC-NCM or RNDIS NIC with DHCP replies. No host network access."""
import argparse
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import socket
from struct import pack, unpack, unpack_from
import subprocess
import sys
import tempfile
import time

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'compat'))
from run import Guest, check
import rndis_peer

DEVICE = bytes([18, 1, 0, 2, 0, 0, 0, 64, 0xfe, 0xca, 13, 0, 0, 1, 0, 0, 0, 1])
MAC = bytes.fromhex("020000000011")
SERVER = bytes.fromhex("020000000022")
IP = bytes([192, 0, 2, 1])


def configuration(mps):
    body = bytes([
        9, 4, 0, 0, 1, 2, 13, 0, 0,
        5, 36, 0, 32, 1,
        5, 36, 6, 0, 1,
        13, 36, 15, 1, 0, 0, 0, 0, 234, 5, 0, 0, 0,
        6, 36, 26, 0, 1, 17,
        7, 5, 131, 3, 16, 0, 8,
        9, 4, 1, 0, 0, 10, 0, 1, 0,
        9, 4, 1, 1, 2, 10, 0, 1, 0,
        7, 5, 129, 2, *pack("<H", mps), 0,
        7, 5, 2, 2, *pack("<H", mps), 0,
    ])
    return bytes([9, 2, len(body) + 9, 0, 2, 1, 0, 128, 50]) + body


def dhcp(ntb):
    sig, header, seq, size, table = unpack_from('<4s4H', ntb)
    check((sig, header, size, table) == (b'NCMH', 12, len(ntb), 16), 'invalid NTB header')
    sig, length, nxt, start, n, zero = unpack_from('<4s4HI', ntb, table)
    check((sig, length, nxt, zero) == (b'NCM0', 16, 0, 0), 'invalid NDP')
    check((start + 14) % 8 == 0 and start + n <= size, 'invalid payload alignment')
    return dhcp_frame(ntb[start:start + n], seq)


def dhcp_frame(frame, seq=None):
    if frame[12:14] != b'\x08\x00' or frame[34:38] != pack('!HH', 68, 67):
        return None
    check(frame[6:12] == MAC, 'incorrect source MAC')
    request = frame[42:]
    kind = {1: 2, 3: 5}[request[242]]
    reply = bytearray(300)
    reply[:8] = bytes([2]) + request[1:8]
    reply[16:24] = bytes([192, 0, 2, 8]) + IP
    reply[28:34] = MAC
    options = request[236:240] + bytes([53, 1, kind, 54, 4]) + IP + bytes([255])
    reply[236:236 + len(options)] = options
    udp = pack('!4H', 67, 68, 8 + len(reply), 0) + reply
    ipv4 = bytearray(pack('!BBHHHBBH4s4s', 69, 0, 20 + len(udp), 1, 0, 64, 17, 0, IP, b'\xff'*4))
    total = sum(unpack('!10H', ipv4))
    while total > 65535:
        total = (total & 65535) + (total >> 16)
    ipv4[10:12] = pack('!H', 65535-total)
    ethernet = b'\xff'*6 + SERVER + b'\x08\x00' + ipv4 + udp
    # The useful response is the second datagram. The first is an unrelated EtherType.
    filler = MAC + SERVER + b'\x88\xb5' + bytes(46)
    if seq is None:
        return rndis_peer.packet(filler) + rndis_peer.packet(ethernet)
    header = pack('<4s4H', b'NCMH', 12, seq, 94 + len(ethernet), 12)
    ndp = pack('<4s6HI', b'NCM0', 20, 0, 34, 60, 94, len(ethernet), 0)
    return header + ndp + bytes(2) + filler + ethernet


def vendor_first(config):
    """A second mode that only a vendor driver understands, listed first."""
    vendor = bytes([9, 2, 32, 0, 1, 1, 0, 128, 50, 9, 4, 0, 0, 2, 255, 255, 0, 0,
                    7, 5, 129, 2, 0, 2, 0, 7, 5, 2, 2, 0, 2, 0])
    return {0x100: DEVICE[:-1] + bytes([2]), 0x200: vendor,
            0x201: config[:5] + bytes([2]) + config[6:]}


def emulate(listener, controller, rndis, dock=False):
    full = controller == 'pci-ohci'
    mps = 64 if full else 512
    config = rndis_peer.configuration(mps) if rndis else configuration(mps)
    response = None
    params = pack('<HHI4HI4H', 28, 3, 16384, 4, 0, 4, 0, 8192, 8, 0, 8, 16)
    descriptors = {0x100: DEVICE, 0x200: config,
                   0x301: bytes([26, 3]) + MAC.hex().encode('utf-16le')}
    if dock:
        descriptors |= vendor_first(config)
    with listener.accept()[0] as sock, sock.makefile('rb') as f:
        sock.settimeout(45)

        def send(kind, data, ident=0):
            sock.sendall(pack('<IIQ' if kind else '<III', kind, len(data), ident) + data)

        def endpoints(active=False):
            send(4, pack('<I32s32s32s32s', 2, bytes([0, 1]), bytes([224 if rndis else 2, 10]),
                         bytes([1 if rndis else 13, 0]), bytes([3, 0] if rndis else [0, 1])))
            types, intervals = bytearray([255] * 32), bytearray(32)
            packets, interfaces = [0] * 32, bytearray(32)
            types[0] = types[16] = 0
            packets[0] = packets[16] = 64
            types[19], intervals[19], packets[19] = 3, 8, 16
            if active or rndis:
                for ep in (2, 17):
                    types[ep], packets[ep], interfaces[ep] = 2, mps, 1
            send(5, types + intervals + interfaces + pack('<32H', *packets))

        send(0, pack('<64sI', b'anyOS NCM fixture', 0x72))
        header_size = 12
        configured = 0
        requests, incoming, replies = [], [], []
        outgoing = bytearray()
        count = 0
        while header := f.read(header_size):
            kind, length, ident = unpack('<III' if header_size == 12 else '<IIQ', header)
            header_size = 16
            check(length <= 65536, 'oversized fixture packet')
            data = f.read(length)
            if kind == 0:
                endpoints()
                send(1, bytes([1 if full else 2]) + DEVICE[4:7] + DEVICE[8:14])
            elif kind == 6:
                # The firmware always picks the first one before anyOS starts.
                configured = data[0]
                endpoints()
                requests.clear()
                send(8, bytes([0]) + data, ident)
            elif kind == 9:
                check(data == bytes([1, 1]), 'wrong data alternate')
                endpoints(True)
                send(11, bytes([0]) + data, ident)
            elif kind == 100:
                ep, req, bm, _, value, index, size = unpack('<4B3H', data[:10])
                status, result = 0, b''
                if req == 6 and value in descriptors:
                    result = descriptors[value][:size]
                elif rndis and bm == 0x21 and req == 0 and index == 0:
                    response = rndis_peer.command(data[10:], MAC)
                    requests.append(data[10])
                elif rndis and bm == 0xa1 and req == 1 and index == 0:
                    result, response = response[:size], None
                elif bm == 0xa1 and req == 128 and index == 0:
                    requests.append(req)
                    result = params[:size]
                elif bm == 0x21 and req in (132, 138, 134, 67) and index == 0:
                    requests.append(req)
                    if req == 134:
                        check(data[10:] == pack('<I', 4096), 'incorrect input limit')
                    elif req != 67:
                        check(value == 0, 'not NTB16 without CRC')
                else:
                    status = 4
                actual = len(result) if bm & 128 else size
                send(100, pack('<4B3H', ep, req, bm, status, value, index, actual) + result, ident)
            elif kind == 101:
                ep, _, n, stream, high = unpack_from('<BBHIH', data)
                check((stream, high) == (0, 0), 'unexpected stream')
                if ep == 129:
                    check(n in (mps, 4096), f'unexpected receive size {n}')
                    # QEMU OHCI serializes pending usbredir packets across
                    # endpoints. Complete an empty poll so OUT can proceed.
                    if full and not replies:
                        send(101, pack('<BBHIH', 129, 0, 0, 0, 0), ident)
                    else:
                        incoming.append((ident, n))
                else:
                    check(ep == 2 and n == len(data)-10, 'wrong output endpoint')
                    outgoing.extend(data[10:])
                    check(len(outgoing) <= 4096, 'oversized NTB')
                    if n % mps:
                        reply = (dhcp_frame(rndis_peer.unpack_packet(outgoing)) if rndis else dhcp(outgoing))
                        outgoing.clear()
                        if reply:
                            replies.append(reply)
                    send(101, data[:10], ident)
                if incoming and replies:
                    token, limit = incoming.pop(0)
                    reply = replies[0][:limit]
                    replies[0] = replies[0][limit:]
                    if not replies[0]:
                        replies.pop(0)
                        count += 1
                    send(101, pack('<BBHIH', 129, 0, len(reply), 0, 0) + reply, token)
        expected = [2, 4, 4, 5] if rndis else [128, 132, 138, 134, 67]
        check(requests == expected, f'unexpected requests {requests}')
        check(count >= 2, 'missing DHCP exchange')
        check(configured == (2 if dock else 1), f'configuration {configured}')


def run(args, monitor, asix=None):
    log = args.log.absolute()
    log.write_text('')
    with args.disk.open('rb') as image:
        fmt = 'qcow2' if image.read(4) == b'QFI\xfb' else 'raw'
    cmd = [
        args.qemu, '-enable-kvm', '-cpu', 'host', '-smp', '2', '-m', '1200',
        '-display', 'none', '-vga', 'std', '-no-reboot', '-nic', 'none',
        '-drive', f'if=pflash,readonly=on,format=raw,file={args.firmware}',
        '-drive', f'if=none,id=os,format={fmt},snapshot=on,file={args.disk.absolute()}',
        '-device', 'ahci,id=ahci0', '-device', 'ide-hd,drive=os,bus=ahci0.0',
        '-device', f'{args.controller},id=usb',
        '-chardev', f'socket,id=fixture,path={monitor.parent / "device"}',
        '-device', 'usb-redir,id=nic,bus=usb.0,chardev=fixture',
        '-serial', f'file:{log}', '-monitor', f'unix:{monitor},server=on,wait=off',
    ]
    if asix and asix.benchmark:
        cmd.extend(["-device", "usb-kbd,bus=usb.0"])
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
            guest.wait(rb'\[UEFI\] Framebuffer:', 30)
            time.sleep(1)
            guest.key('v')
            name = asix.name if asix else b'RNDIS' if args.rndis else b'CDC-NCM'
            guest.wait(b"Network: registered 'USB " + name + b" Ethernet'", 20)
            if asix:
                asix.lease()
            guest.wait(rb'DHCP: ACK received', 20)
            print('PASS', name.decode(), 'DHCP with two incoming datagrams per block')
            if asix:
                asix.cycle()
                asix.exercise(guest)
            guest.send('device_del nic')
            guest.wait(name + b': USB Ethernet removed', 10)
            print('PASS detach')
    finally:
        proc.terminate()
        proc.wait(timeout=10)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--rndis', action='store_true')
    parser.add_argument('--dock', action='store_true', help="offer the vendor's own mode first")
    parser.add_argument('--disk', type=Path, required=True)
    parser.add_argument('--log', type=Path, required=True)
    parser.add_argument('--firmware', default='/usr/share/qemu/OVMF.fd')
    parser.add_argument('--qemu', default='qemu-system-x86_64')
    parser.add_argument('--controller', choices=('qemu-xhci', 'pci-ohci'), default='qemu-xhci')
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as tmp, socket.socket(socket.AF_UNIX) as listener:
        listener.bind(str(Path(tmp) / 'device'))
        listener.listen(1)
        listener.settimeout(10)
        with ThreadPoolExecutor(max_workers=1) as pool:
            fixture = pool.submit(emulate, listener, args.controller, args.rndis, args.dock)
            try:
                run(args, Path(tmp) / 'monitor')
            finally:
                fixture.result()
