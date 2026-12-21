"""Exercise PCI and USB Ethernet DMA, DHCP and link changes on a single isolated NIC."""
import argparse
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
    cmd = [
        args.qemu, '-enable-kvm', '-cpu', 'host', '-smp', '2', '-m', '1200',
        '-display', 'none', '-vga', 'std', '-no-reboot', '-nic', 'none',
        '-drive', f'if=pflash,readonly=on,format=raw,file={args.firmware}',
        '-drive', f'if=none,id=os,format={fmt},snapshot=on,file={args.disk.absolute()}',
        '-device', 'ahci,id=ahci0', '-device', 'ide-hd,drive=os,bus=ahci0.0',
        '-netdev', 'user,id=lan,restrict=on',
        '-device', f'{args.model},id=nic,netdev=lan,mac=52:54:00:12:34:56',
        '-serial', f'file:{log}', '-monitor', f'unix:{monitor},server=on,wait=off',
    ]
    if args.model == 'rndis':
        index = cmd.index('-device', cmd.index('-netdev'))
        cmd[index:index+2] = ['-device', 'pci-ohci,id=usb',
                             '-device', 'usb-net,id=nic,bus=usb.0,port=1,netdev=lan,mac=52:54:00:12:34:56']
    if args.exercise:
        from ethernet_peer import Peer
        local, remote = socket.socketpair()
        cmd[cmd.index('-netdev') + 1] = f'socket,id=lan,fd={remote.fileno()}'
        proc = subprocess.Popen(cmd, pass_fds=(remote.fileno(),))
        remote.close()
        peer = Peer(local)
    else:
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
            if args.model == 'rndis':
                guest.wait(rb"Network: registered 'USB RNDIS Ethernet'", 20)
                if args.exercise:
                    peer.lease()
                guest.wait(rb'DHCP: ACK received', 30)
                print('PASS RNDIS DHCP')
                guest.send('device_del nic')
                guest.wait(rb'RNDIS: USB Ethernet removed', 10)
                time.sleep(2)
                guest.send('device_add usb-net,id=replug,bus=usb.0,port=1,netdev=lan,mac=52:54:00:12:34:56')
                guest.wait(rb'RNDIS: registered USB Ethernet', 10)
                if args.exercise:
                    peer.lease()
                guest.wait(rb'DHCP: ACK received', 30)
                print('PASS RNDIS hotplug and renewed DHCP')
                if args.exercise:
                    peer.exercise(guest)
                return
            if args.model == 'ne2k_pci':
                # Same Realtek vendor, completely different register layout.
                guest.wait(rb'PCI .*10ec:8029 class=02:00', 45)
                guest.wait(rb'KDRV: loaded ', 15)
                boot = log.read_bytes()
                if b'10ec:8029 class 02:00) -> driver match' in boot or b'Network: registered ' in boot:
                    raise RuntimeError("unsupported Realtek device was claimed")
                print('PASS unsupported Realtek remains unbound')
                return
            prefix = rb'RTL8139C\+' if args.model == 'rtl8139' else b'E1000'
            if args.model == 'pcnet':
                prefix = b'PCnet'
            guest.wait(prefix + rb': MAC = 52:54:00:12:34:56', 45)
            name = b'Intel 82574L' if args.model == 'e1000e' else b'Intel E1000'
            if args.model == 'rtl8139':
                name = rb'Realtek RTL8139C\+'
            if args.model == 'pcnet':
                name = b'AMD PCnet-PCI II'
            guest.wait(b"Network: registered '" + name + b"'", 10)
            if args.exercise:
                peer.lease()
            guest.wait(rb'DHCP: ACK received', 45)
            print('PASS', args.model, 'DHCP')
            for state in ('off', 'on'):
                guest.send(f'set_link nic {state}')
                expected = b'DOWN' if state == 'off' else b'UP'
                guest.wait(prefix + b': link status changed: ' + expected, 10)
            print('PASS', args.model, 'link down/up')
            if args.exercise:
                peer.exercise(guest)
    finally:
        if args.exercise:
            peer.sockfile.close()
            local.close()
        proc.terminate()
        proc.wait(timeout=10)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--model', choices=['e1000', 'e1000e', 'rtl8139', 'pcnet', 'rndis', 'ne2k_pci'], default='e1000e')
    parser.add_argument('--exercise', action='store_true', help='run offline DNS and frame tests')
    parser.add_argument('--disk', type=Path, required=True)
    parser.add_argument('--log', type=Path, required=True)
    parser.add_argument('--firmware', default='/usr/share/qemu/OVMF.fd')
    parser.add_argument('--qemu', default='qemu-system-x86_64')
    with tempfile.TemporaryDirectory() as work:
        run(parser.parse_args(), Path(work) / 'monitor')
