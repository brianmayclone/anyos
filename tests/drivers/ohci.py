#!/usr/bin/env python3
"""Exercise PCI OHCI and three native USB classes on a disposable UEFI guest."""
import argparse
from pathlib import Path
import re
import socket
from struct import pack_into
import subprocess
import sys
import tempfile
import time

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'compat'))
from run import Guest, check


def run(args, work):
    log = args.log.absolute()
    log.write_text('')
    with args.disk.open('rb') as image:
        fmt = 'qcow2' if image.read(4) == b'QFI\xfb' else 'raw'
    disk = work / 'stick.raw'
    with disk.open('wb') as f:
        sector = bytearray(512)
        sector[450] = 0x83
        pack_into('<II', sector, 454, 2048, 8192)
        sector[510:] = b'\x55\xaa'
        f.write(sector)
        f.truncate(8 * 1024 * 1024)
    monitor = work / 'monitor'
    cmd = [
        args.qemu, '-enable-kvm', '-cpu', 'host', '-smp', '2', '-m', '2048',
        '-display', 'none', '-vga', 'std', '-no-reboot', '-nic', 'none',
        '-drive', f'if=pflash,readonly=on,format=raw,file={args.firmware}',
        '-drive', f'if=none,id=os,format={fmt},snapshot=on,file={args.disk.absolute()}',
        '-device', 'ahci,id=ahci0', '-device', 'ide-hd,drive=os,bus=ahci0.0,bootindex=1',
        '-device', 'pci-ohci,id=usb',
        '-device', 'usb-mouse,id=pointer,bus=usb.0,port=2',
        '-drive', f'if=none,id=stick,format=raw,file={disk}',
        '-device', 'usb-storage,id=storage,drive=stick,bus=usb.0,port=3',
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
            guest.login(False, standard_user=not args.root)
            guest.send('device_add usb-kbd,id=kbd,bus=usb.0,port=1')
            guest.wait(rb'registered Keyboard', 6)
            time.sleep(.2)
            guest.key('shift')
            guest.wait(rb'\(Keyboard\) data: n=8', 6)
            data = log.read_bytes()
            for marker in (rb'OHCI: running', rb'HAL: registered .*OHCI USB Controller', rb'registered Keyboard', rb'registered Mouse',
                           rb'USB Storage: 16384 sectors x 512 bytes',
                           rb'MBR\[0\]: type=0x83 start=2048 size=8192',
                           rb'USB Storage: registered as disk', rb'\(Keyboard\) data: n=8'):
                check(re.search(marker, data), f'missing {marker}')
            print('PASS OHCI keyboard, storage capacity and partition read', flush=True)
            def cursor():
                pattern = rb'\[cursor-hb\] virt=\((\d+),(\d+)\)'
                match = re.search(pattern, guest.wait(pattern, 24))
                return tuple(map(int, match.groups()))

            guest.send('mouse_move 25 15')
            guest.wait(rb'\(Mouse\) data: n=', 6)
            print('PASS mouse input', flush=True)
            guest.send('device_del pointer')
            guest.wait(rb'USB: removed device .*port 2', 6)
            guest.send('device_add usb-mouse,id=replug,bus=usb.0,port=2')
            guest.wait(rb'registered Mouse', 6)
            before = cursor()
            guest.send('mouse_move 40 20')
            after = cursor()
            check(after[0] > before[0] and after[1] > before[1],
                  f'no positive motion after hotplug {before} -> {after}')
            print('PASS mouse unplug, re-enumeration and input', flush=True)
            guest.send('device_del storage')
            guest.wait(rb'USB Storage: disk .*removed', 6)
            print('PASS storage detach', flush=True)
    finally:
        proc.terminate()
        proc.wait(timeout=10)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--disk', type=Path, required=True)
    parser.add_argument('--log', type=Path, required=True)
    parser.add_argument('--root', action='store_true', help='for an image without a standard user')
    parser.add_argument('--qemu', default='qemu-system-x86_64')
    parser.add_argument('--firmware', default='/usr/share/OVMF/OVMF_CODE_4M.fd')
    with tempfile.TemporaryDirectory() as directory:
        run(parser.parse_args(), Path(directory))
