#!/usr/bin/env python3
"""Exercise xHCI USB 2 hub hotplug, child removal and HID input in an offline guest."""
import argparse
from concurrent.futures import ThreadPoolExecutor
from contextlib import contextmanager
import json
from pathlib import Path
import re
import select
import socket
import subprocess
import sys
import tempfile
import time

from common_base import DISK, ROOT, overlay
from linux_gui import boot
from overlay_files import inject_esp_kernel
from run import check, guest_diagnostics


sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "drivers"))
from ethernet_peer import CLIENT, LEASE, Peer, echo, ip_packet


@contextmanager
def ethernet_peer(path):
    if not path:
        yield None
        return
    with socket.socket(socket.AF_UNIX) as link:
        link.settimeout(10)
        link.connect(path)
        peer = Peer(link)
        with peer.sockfile:
            yield peer


def check_reconnect(peer, cycle):
    # Use distinct sequences so delayed replies cannot satisfy a later cycle.
    for seq in range(4 * (cycle - 1), 4 * cycle):
        peer.send(ip_packet(1, echo(8, seq)))
        peer.serve(lambda: seq in peer.replies, timeout=5)
        check(peer.reply_sources[seq] == LEASE, "USB echo from unexpected address")
    print(f"PASS USB Ethernet cycle {cycle}, four echoes from the original address, "
          f"{peer.leases} DHCP ACKs so far", flush=True)


class Qmp:
    def __init__(self, sock, stream):
        self.sock, self.stream = sock, stream
        check("QMP" in json.loads(stream.readline()), "no QMP greeting")
        self.command("qmp_capabilities")

    def command(self, name, **args):
        self.sock.sendall(json.dumps({"execute": name, "arguments": args}).encode() + b"\n")
        while True:
            msg = json.loads(self.stream.readline())
            check("error" not in msg, str(msg))
            if "return" in msg:
                return msg["return"]

    def key(self, *keys):
        self.command("send-key", keys=[{"type": "qcode", "data": k} for k in keys])
        time.sleep(.2)


def check_dhcp(guest, cycle):
    # The boot NIC uses 10.0.2.0/24. ACK lines carry no address, so reject
    # intervening exchanges and disconnects instead of skipping over them.
    ip = f"10.77.{cycle}.15".encode()
    for expected in (b"DISCOVER sent", b"OFFER received - IP " + ip,
                     b"REQUEST sent for " + ip, b"ACK received"):
        event = rb"DHCP: ([^\r\n]*)[\r\n]|USB Ethernet removed"
        data = guest.wait(event, 15)
        check(re.search(event, data)[1] == expected, f"USB DHCP expected {expected}: {data[-160:]!r}")


def attach(guest, qmp, name, driver, port, cold=False, bus="usbx.0", dhcp=0, reconnect=False):
    print(f"{'Boot' if cold else 'Attach'} {driver} on {port}", flush=True)
    if not cold:
        guest.offset = guest.log.stat().st_size
        options = {}
        if dhcp:
            options = {"netdev": f"hubnet{dhcp}", "mac": f"52:54:00:aa:bb:{dhcp:02x}"}
        if reconnect:
            options = {"netdev": "peer", "mac": CLIENT.hex(":")}
        qmp.command("device_add", driver=driver, id=name, bus=bus, port=port, **options)
    marker = {
        "usb-hub": rb"Hub: probing hub at address (\d+)",
        "usb-kbd": rb"\[USB-HID\] registered Keyboard \(addr=(\d+), [^\n]*Xhci\)",
        "usb-mouse": rb"\[USB-HID\] registered Mouse \(addr=(\d+), [^\n]*Xhci\)",
        "usb-net": rb"registered USB Ethernet \(addr=(\d+)\)",
    }[driver]
    failure = rb"Hub: [^\n]*(?:failed|timeout|invalid)"
    data = guest.wait(marker + b"|" + failure, 12)
    match = re.search(marker, data)
    check(match is not None, f"{driver} on {port}: {data[-180:]!r}")
    if driver == "usb-hub":
        guest.wait(rb"Hub: \d+ ports, power-on delay", 5)
    if dhcp:
        check_dhcp(guest, dhcp)
        print(f"PASS USB DHCP on address {int(match[1])}", flush=True)
    return int(match[1])


def detach(guest, qmp, name, addresses, parents=1):
    print(f"Detach {name}, expect removal of {addresses}", flush=True)
    guest.offset = guest.log.stat().st_size
    qmp.command("device_del", id=name)
    # Removal from QEMU alone does not mean the guest cleaned up its slots.
    removed = []
    pattern = rb"USB: removed device (\d+) \(port "
    for _ in addresses:
        data = guest.wait(pattern, 10)
        removed.append(int(re.search(pattern, data)[1]))
    check(sorted(removed) == sorted(addresses), f"unexpected removals {removed}")
    check(removed[-parents:] == addresses[-parents:], f"hub removed before children {removed}")


def input_check(guest, qmp, keyboard, mouse, step):
    mice = qmp.command("query-mice")
    target = next((m for m in mice if m["name"] == "QEMU HID Mouse"), None)
    check(target is not None, f"USB mouse missing in QEMU: {mice}")
    if not target["current"]:
        # OVMF boots with USB attached may leave the VMMouse selected.
        guest.send(f'mouse_set {target["index"]}')
        check(any(m["current"] and m["index"] == target["index"] for m in qmp.command("query-mice")),
              "failed to select the USB mouse")
    guest.offset = guest.log.stat().st_size
    qmp.key("alt", "r")
    guest.wait(rb"first_present tid=[^\n]*size=580x64", 10)
    qmp.key("esc")
    # Different display drivers initialize the cursor at the origin or
    # at the center. Measure from a fresh compositor sample on each cycle.
    position = rb"\[cursor-hb\] virt=\((-?\d+),(-?\d+)\)"
    before = guest.wait(position, 35)
    x, y = map(int, re.findall(position, before)[-1])
    qmp.command("input-send-event", events=[{"type": "rel", "data": {"axis": "x", "value": 12}}])
    # HID packet diagnostics are rate limited. After replug verify the
    # compositor actually received the movement, not just device registration.
    guest.wait(rb"\[cursor-hb\] virt=\(" + f"{x + 12},{y}".encode() + rb"\)", 35)
    if step == 1:
        log = guest.log.read_bytes()
        for address, kind in [(keyboard, "Keyboard"), (mouse, "Mouse")]:
            # Boot devices may exhaust their two debug reports during login.
            # Count those, but never a report from a previous use of the address.
            registration = f"[USB-HID] registered {kind} (addr={address},".encode()
            _, found, current = log.rpartition(registration)
            removed = f"USB: removed device {address} (port ".encode()
            report = f"[USB-HID] dev {address} ({kind}) data: n=".encode()
            check(found and removed not in current
                  and re.search(re.escape(report) + rb"[1-9]\d*\r?\n", current),
                  f"missing current {kind} input report from {address}")
    print(f"PASS HID cycle {step}: launcher opened and pointer moved", flush=True)


def topology(args):
    hubs = [] if args.direct else [("dock", "usb-hub", "1")]
    if args.nested:
        hubs.append(("second", "usb-hub", "1.1"))
    path = "1." * len(hubs)
    devices = [("keyboard", "usb-kbd", path + "1"), ("pointer", "usb-mouse", path + "2")]
    if args.ethernet:
        devices.append(("lan", "usb-net", path + "3"))
    return hubs, devices


def check_desktop(guest):
    guest.open_terminal()
    data = guest.log.read_bytes()
    errors = guest_diagnostics(data)
    check(not errors, f"guest diagnostics during hotplug: {errors}")
    check(not re.search(rb"Thread Crash Report|panicked at kernel/src/", data),
          "guest failure during hotplug")


def check_addresses(ids):
    check(len(set(ids)) == len(ids), f"duplicate device addresses {ids}")


def exercise(args, guest, qmp, peer=None):
    if args.dual_xhci:
        # Same route and hardware slot numbers on independent controllers.
        first = attach(guest, qmp, "left", "usb-hub", "1")
        second = attach(guest, qmp, "right", "usb-hub", "1", bus="usby.0")
        keyboard = attach(guest, qmp, "kbd", "usb-kbd", "1.1")
        mouse = attach(guest, qmp, "mouse", "usb-mouse", "1.1", bus="usby.0")
        check_addresses([first, second, keyboard, mouse])
        input_check(guest, qmp, keyboard, mouse, 1)
        detach(guest, qmp, "left", [keyboard, first])
        first = attach(guest, qmp, "left", "usb-hub", "1")
        keyboard = attach(guest, qmp, "kbd", "usb-kbd", "1.1")
        check_addresses([first, second, keyboard, mouse])
        input_check(guest, qmp, keyboard, mouse, 2)
        detach(guest, qmp, "right", [mouse, second])
        detach(guest, qmp, "left", [keyboard, first])
        check_desktop(guest)
        print("PASS independent xHCI controllers and same-port dock reconnect")
        return
    hubs, devices = topology(args)
    ethernet_events = []

    def attach_all(entries, cold=False, live=()):
        cycle = len(ethernet_events) // 2 + 1 if args.dhcp else 0
        ids = [attach(guest, qmp, *entry, cold=cold, dhcp=cycle if entry[1] == "usb-net" else 0,
                      reconnect=peer is not None and entry[1] == "usb-net")
               for entry in entries]
        check_addresses([*live, *ids])
        for entry, addr in zip(entries, ids):
            if entry[1] == "usb-net":
                ethernet_events.extend([(b"registered USB Ethernet", addr),
                                        (b"USB Ethernet removed", addr)])
        return ids

    def check_devices(ids, cycle):
        if peer and cycle == 1:
            peer.lease()
            guest.wait(rb"DHCP: ACK received", 10)
        if not peer:
            return input_check(guest, qmp, *ids[:2], cycle)
        # Keep answering DHCP and ARP while HID checks wait for the desktop.
        with ThreadPoolExecutor(max_workers=1) as pool:
            hid = pool.submit(input_check, guest, qmp, *ids[:2], cycle)

            def done():
                while not hid.done():
                    if select.select([peer.socket], [], [], .1)[0]:
                        return False
                return True

            peer.serve(done, timeout=90)
            hid.result()
        check_reconnect(peer, cycle)

    def unplug(ids):
        for entry, addr in zip(devices, ids):
            detach(guest, qmp, entry[0], [addr])

    def remove_tree(ids, parents):
        detach(guest, qmp, "dock", ids + parents[::-1], len(parents))

    if args.at_boot:
        guest.offset = 0
    parents = attach_all(hubs, args.at_boot)
    ids = attach_all(devices, args.at_boot, live=parents)
    check_devices(ids, 1)
    unplug(ids)
    ids = attach_all(devices, live=parents)
    check_devices(ids, 2)
    if args.direct:
        unplug(ids)
    else:
        remove_tree(ids, parents)
        parents = attach_all(hubs)
        ids = attach_all(devices, live=parents)
        check_devices(ids, 3)
        remove_tree(ids, parents)
    if args.ethernet:
        events = [(event, int(addr)) for event, addr in re.findall(
            rb"(registered USB Ethernet|USB Ethernet removed) \(addr=(\d+)\)",
            guest.log.read_bytes())]
        check(len(ethernet_events) == (4 if args.direct else 6) and events == ethernet_events,
              f"USB Ethernet events {events}, expected {ethernet_events}")
    check_desktop(guest)
    print("PASS xHCI hotplug and post-removal desktop response")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    source = parser.add_mutually_exclusive_group()
    source.add_argument("--base", type=Path, help="published kernel test baseline")
    source.add_argument("--image", type=Path, help="installed qcow2 with the first personal account and stock kernel")
    parser.add_argument("--kernel", type=Path, help="replace both kernel copies in the temporary overlay")
    parser.add_argument("--output", type=Path, required=True)
    group = parser.add_mutually_exclusive_group()
    group.add_argument("--dual-xhci", action="store_true", help="attach hubs on two xHCI controllers")
    group.add_argument("--nested", action="store_true", help="use two cascaded hubs")
    parser.add_argument("--at-boot", action="store_true", help="attach initial tree before boot")
    group.add_argument("--direct", action="store_true", help="control run without a hub")
    parser.add_argument("--ethernet", action="store_true", help="also check usb-net binding and removal")
    network = parser.add_mutually_exclusive_group()
    network.add_argument("--reconnect", action="store_true", help="check the original USB address with isolated echoes after replug")
    network.add_argument("--dhcp", action="store_true", help="hotplug USB Ethernet and require isolated DHCP on every connection")
    parser.add_argument("--root", action="store_true", help="the image has no standard user, as after a build")
    parser.add_argument("--qemu", default="qemu-system-x86_64")
    parser.add_argument("--ovmf", default="/usr/share/OVMF/OVMF_CODE_4M.fd")
    args = parser.parse_args()
    if args.dhcp or args.reconnect:
        if args.at_boot:
            parser.error("--dhcp and --reconnect require hotplug")
        args.ethernet = True
    if args.dual_xhci and (args.at_boot or args.ethernet):
        parser.error("--dual-xhci uses a fixed hotplug fixture")
    if args.image and (args.root or args.kernel):
        parser.error("--image uses the installed kernel and personal account")
    args.usb_hotplug = True
    extra = ["-fw_cfg", "name=opt/org.anyos/verbose,string=1"]
    if args.dhcp:
        # A reconnected MAC may keep its lease. Use a fresh adapter and subnet each time.
        for cycle in range(1, 3 if args.direct else 4):
            extra += ["-netdev", f"user,id=hubnet{cycle},restrict=on,net=10.77.{cycle}.0/24,ipv6=off"]

    def adjust(cmd):
        if args.reconnect:
            # The peer fixture uses QEMU's default MAC for its USB client.
            boot_nic = cmd.index("virtio-net-pci,netdev=n0")
            cmd[boot_nic] += ",mac=52:54:00:ab:cd:01"
        return cmd + extra

    args.adjust_qemu = adjust
    if args.at_boot:
        hubs, devices = topology(args)
        args.usb_boot_devices = hubs + devices
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    # Keep the monitor socket short even with a long output directory.
    with tempfile.TemporaryDirectory(dir=args.output) as work, tempfile.TemporaryDirectory() as sockets:
        disk = Path(work) / "guest.qcow2"
        if args.image:
            image = args.image.resolve(strict=True)
            check(image.is_file(), "expected an installed qcow2 file")
            subprocess.run(["qemu-img", "create", "-q", "-f", "qcow2", "-F", "qcow2",
                            "-b", image, disk], check=True)
            print("Installed kernel, personal account (UID 1000)", flush=True)
        else:
            base = (args.base or ROOT / "current").resolve(strict=True)
            if args.kernel:
                flat = Path(work) / "kernel.bin"
                subprocess.run(["objcopy", "-O", "binary", args.kernel, flat], check=True)
                overlay(base, disk, [(flat, "/System/kernel.bin")])
                inject_esp_kernel(base / DISK, disk, flat)
            else:
                overlay(base, disk, [])
            print("Kernel diagnostic on published baseline", flush=True)
        path = str(Path(sockets) / "qmp")
        link = str(Path(sockets) / "lan") if args.reconnect else None
        if link:
            extra += ["-netdev", f"stream,id=peer,server=on,addr.type=unix,addr.path={link}"]
        with boot(args, disk, fresh=True, standard_user=not args.root, qmp=path, cpus=2) as guest, \
                socket.socket(socket.AF_UNIX) as sock:
            sock.settimeout(10)
            sock.connect(path)
            with sock.makefile("rb") as stream, ethernet_peer(link) as peer:
                exercise(args, guest, Qmp(sock, stream), peer)


if __name__ == "__main__":
    main()
