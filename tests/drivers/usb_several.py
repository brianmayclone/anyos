#!/usr/bin/env python3
"""Two UHCI, two OHCI and two EHCI controllers in one guest. Each of them has to work.

With --from-stick the guest also starts from a USB stick at the second EHCI."""
import argparse
from pathlib import Path
import re
import socket
import subprocess
import sys
import tempfile
import time

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'compat'))
from run import Guest, check

STICKS = {'e0': 8, 'e1': 9, 'u1': 10, 'o1': 11}  # bus: MiB


def run(args, work):
    log = args.log.absolute()
    log.write_text('')
    with args.disk.open('rb') as image:
        fmt = 'qcow2' if image.read(4) == b'QFI\xfb' else 'raw'
    monitor = work / 'monitor'
    system = 'usb-storage,drive=os,bus=e1.0,port=1,bootindex=1' if args.from_stick else 'ide-hd,drive=os,bus=ahci0.0,bootindex=1'
    cmd = [
        args.qemu, '-enable-kvm', '-cpu', 'host', '-smp', '2', '-m', '2048',
        '-display', 'none', '-vga', 'std', '-no-reboot', '-nic', 'none',
        '-drive', f'if=pflash,readonly=on,format=raw,file={args.firmware}',
        '-drive', f'if=none,id=os,format={fmt},snapshot=on,file={args.disk.absolute()}',
        '-device', 'ahci,id=ahci0',
        '-device', 'piix3-usb-uhci,id=u0', '-device', 'piix3-usb-uhci,id=u1',
        '-device', 'pci-ohci,id=o0', '-device', 'pci-ohci,id=o1',
        '-device', 'usb-ehci,id=e0', '-device', 'usb-ehci,id=e1', '-device', system,
        '-device', 'usb-mouse,id=m-u0,bus=u0.0,port=1', '-device', 'usb-mouse,id=m-o0,bus=o0.0,port=1',
        '-serial', f'file:{log}', '-monitor', f'unix:{monitor},server=on,wait=off',
    ]
    for bus, size in STICKS.items():
        disk = work / f'{bus}.raw'
        with disk.open('wb') as f:
            f.truncate(size << 20)
        cmd += ['-drive', f'if=none,id=d-{bus},format=raw,file={disk}',
                '-device', f'usb-storage,id=s-{bus},drive=d-{bus},bus={bus}.0,port=2']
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
            guest.login(False, standard_user=args.standard_user)
            data = log.read_bytes()
            missing = [bus for bus, size in STICKS.items()
                       if not re.search(rb'USB Storage: %d sectors x 512 bytes' % (size * 2048), data)]
            check(not missing, f'no stick found at {missing}')
            for kind in (rb'Uhci', rb'Ohci'):
                check(re.search(rb'registered Mouse \([^\n]*' + kind, data), f'no mouse at {kind}')
            print('PASS sticks and mice at all six controllers', flush=True)

            def add(device, marker):
                guest.offset = log.stat().st_size
                guest.send(f'device_add {device}')
                return guest.wait(marker, 12)

            for bus in ('u1', 'o1', 'e0', 'e1'):
                port = 3 if bus[0] == 'e' else 1
                add(f'usb-kbd,id=k-{bus},bus={bus}.0,port={port}', rb'registered Keyboard')
                guest.offset = log.stat().st_size
                guest.key('shift')
                guest.wait(rb'\(Keyboard\) data: n=8', 6)
                guest.send(f'device_del k-{bus}')
                guest.wait(rb'USB: removed device', 6)
            print('PASS keyboards at the second UHCI, the second OHCI and both EHCI', flush=True)

            for bus in ('u0', 'o0'):
                add(f'usb-hub,id=h-{bus},bus={bus}.0,port=2', rb'Hub: \d+ ports')
                add(f'usb-kbd,id=k-{bus},bus={bus}.0,port=2.3', rb'registered Keyboard')
                guest.offset = log.stat().st_size
                guest.key('shift')
                guest.wait(rb'\(Keyboard\) data: n=8', 6)
                guest.offset = log.stat().st_size
                guest.send(f'device_del h-{bus}')
                guest.wait(rb'(?s)(USB: removed device.*){2}', 6)
            print('PASS hubs plugged in later, with a keyboard behind each', flush=True)

            for bus in STICKS:
                guest.offset = log.stat().st_size
                guest.send(f'device_del s-{bus}')
                guest.wait(rb'USB Storage: disk .*removed', 6)
            print('PASS each stick leaves alone', flush=True)
            check(b'panic' not in log.read_bytes().lower(), 'panic')
    finally:
        proc.terminate()
        proc.wait(timeout=10)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--disk', type=Path, required=True)
    parser.add_argument('--log', type=Path, required=True)
    parser.add_argument('--from-stick', action='store_true')
    parser.add_argument('--standard-user', action='store_true')
    parser.add_argument('--qemu', default='qemu-system-x86_64')
    parser.add_argument('--firmware', default='/usr/share/OVMF/OVMF_CODE_4M.fd')
    with tempfile.TemporaryDirectory() as directory:
        run(parser.parse_args(), Path(directory))
