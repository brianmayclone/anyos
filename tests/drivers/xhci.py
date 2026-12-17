"""Smoke test for interrupt IN, including simultaneous transfers and unplug."""
import argparse
import re
import socket
import subprocess
import sys
import tempfile
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'compat'))
from run import Guest


def run(args, monitor):
    log = args.log.absolute()
    log.write_text('')
    cmd = [
        args.qemu, '-enable-kvm', '-cpu', 'host', '-smp', '2', '-m', '1200',
        '-display', 'none', '-vga', 'std', '-no-reboot', '-net', 'none',
        '-drive', f'if=pflash,readonly=on,format=raw,file={args.firmware}',
        '-drive', f'if=none,id=os,format=raw,snapshot=on,file={args.disk.absolute()}',
        '-device', 'ahci,id=ahci0', '-device', 'ide-hd,drive=os,bus=ahci0.0',
        '-device', 'qemu-xhci,id=xhci',
        '-device', 'usb-kbd,bus=xhci.0,id=ukbd',
        '-device', 'usb-mouse,bus=xhci.0,id=umouse',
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
            guest.wait(rb'entering scheduler', 40)
            for attempt in range(2):
                devices = guest.send('info mice')
                mouse = re.search(rb'Mouse #(\d+): .*(?:HID|USB) Mouse', devices)
                if not mouse:
                    raise RuntimeError(devices)
                guest.send(f'mouse_set {int(mouse.group(1))}')
                guest.send('mouse_move 10 5')
                time.sleep(.2)
                guest.key('v')
                guest.wait(rb'\(Mouse\) data: n=', 4)
                if attempt == 0:
                    guest.wait(rb'\(Keyboard\) data: n=8', 4)
                else:
                    guest.send('device_add usb-tablet,bus=xhci.0,id=utablet')
                    guest.wait(rb'registered Pointer', 4)
                    devices = guest.send('info mice')
                    tablet = re.search(rb'Mouse #(\d+): .*Tablet', devices)
                    if not tablet:
                        raise RuntimeError(devices)
                    guest.send(f'mouse_set {int(tablet.group(1))}')
                    guest.send('mouse_move 400 400')
                    guest.send('mouse_button 1')
                    time.sleep(.15)
                    guest.send('mouse_button 0')
                    guest.wait(rb'\(Pointer\) data: n=', 4)
                if attempt == 0:
                    guest.send('device_del umouse')
                    time.sleep(2)
                    guest.send('device_add usb-mouse,bus=xhci.0,id=umouse')
                    time.sleep(2)
            print('PASS xHCI keyboard, mouse reconnect and report protocol tablet')
    finally:
        proc.terminate()
        proc.wait(timeout=10)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--disk', type=Path, required=True)
    parser.add_argument('--log', type=Path, required=True)
    parser.add_argument('--firmware', default='/usr/share/qemu/OVMF.fd')
    parser.add_argument('--qemu', default='qemu-system-x86_64')
    with tempfile.TemporaryDirectory() as work:
        run(parser.parse_args(), Path(work) / 'monitor')
