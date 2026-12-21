"""Exercise USB Ethernet and Audio hotplug with isolated virtual devices."""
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
    with args.disk.open('rb') as image:
        fmt = 'qcow2' if image.read(4) == b'QFI\xfb' else 'raw'
    net_port, audio_port = ("1.1", "1.2") if args.hub else ("1", "2")
    cmd = [
        args.qemu, '-enable-kvm', '-cpu', 'host', '-smp', '2', '-m', '1200',
        '-display', 'none', '-vga', 'std', '-no-reboot', '-nic', 'none',
        '-drive', f'if=pflash,readonly=on,format=raw,file={args.firmware}',
        '-drive', f'if=none,id=os,format={fmt},snapshot=on,file={args.disk.absolute()}',
        '-device', 'ahci,id=ahci0', '-device', 'ide-hd,drive=os,bus=ahci0.0',
        '-device', 'qemu-xhci,id=xhci',
        *(['-device', 'usb-hub,id=dock,bus=xhci.0,port=1'] if args.hub else []),
        '-netdev', 'user,id=lan,restrict=on',
        '-device', f'usb-net,id=net0,bus=xhci.0,port={net_port},netdev=lan',
        '-audiodev', 'none,id=silent',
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
            guest.wait(rb'\[UEFI\] Framebuffer:', 30)
            time.sleep(1)
            guest.key('v')
            # The first configuration is RNDIS. Only ECM can exchange DHCP
            # packets here. No PCI NIC or host networking is available.
            guest.wait(rb"Network: registered 'USB CDC-ECM Ethernet'", 45)
            guest.wait(rb'DHCP: ACK received', 45)
            print('PASS CDC ECM DHCP')
            for n in range(2):
                guest.send(f'device_add usb-audio,id=snd{n},bus=xhci.0,port={audio_port},audiodev=silent')
                guest.wait(rb'Interface 1: class=01:02 .*endpoints=1', 10)
                guest.send(f'device_del snd{n}')
                guest.wait(rb'USB: removed device .*46f4:0002', 10)
                guest.send(f'device_del net{n}')
                guest.wait(rb'CDC-ECM: USB Ethernet removed', 10)
                if n == 0:
                    guest.send(f'device_add usb-net,id=net1,bus=xhci.0,port={net_port},netdev=lan')
                    guest.wait(rb'CDC-ECM: registered USB Ethernet', 10)
            print('PASS USB Audio enumeration and USB Ethernet reconnect')
    finally:
        proc.terminate()
        proc.wait(timeout=10)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--hub', action='store_true', help='route both devices through an external hub')
    parser.add_argument('--disk', type=Path, required=True)
    parser.add_argument('--log', type=Path, required=True)
    parser.add_argument('--firmware', default='/usr/share/qemu/OVMF.fd')
    parser.add_argument('--qemu', default='qemu-system-x86_64')
    with tempfile.TemporaryDirectory() as work:
        run(parser.parse_args(), Path(work) / 'monitor')
