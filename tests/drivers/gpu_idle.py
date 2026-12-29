"""Check an idle secondary GPU model next to the firmware VGA in Q35."""
from concurrent.futures import ThreadPoolExecutor
from contextlib import ExitStack
import json
import os
import re
from pathlib import Path
import socket
import struct
import sys
import tempfile
import time

from dead_card import Card
from i2c_pad import CONFIG, READ, WRITE, answer
sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "compat"))
from common_base import DISK, overlay
from overlay_files import inject_esp_kernel
import linux_gui
from linux_gui import MEMORY, boot, parser
from run import check, guest_diagnostics


class Secondary(Card):
    def __init__(self, log, pcie, device):
        super().__init__(0x10de, device, 0xffffffff)
        self.config[10] = 2  # 3D controller, no VGA decode
        self.pcie = pcie
        self.trace = []
        if pcie:
            self.config[0x51] = 0x60
            struct.pack_into("<I", self.config, 0x60, 0x00020010)
        self.log = log
        self.changes = []

    def serve(self, listener):
        with listener.accept()[0] as client:
            try:
                while answer(client, self):
                    pass
            except (EOFError, ConnectionResetError):
                pass

    def message(self, command, body, fds):
        try:
            if self.pcie and command in (READ, WRITE):
                at, region, size = struct.unpack_from("<QII", body)
                if region == CONFIG and self.log.exists() and self.log.stat().st_size:
                    if command == WRITE and at == 4:
                        master = bool(body[16] & 4)
                        self.trace.append("on" if master else "off")
                        if not master and self.pcie == "pending":
                            self.config[0x6a] |= 0x20
                    if command == WRITE and at == 0x54:
                        self.trace.append("power")
                    if command == READ and at <= 0x6a < at + size:
                        self.trace.append("pending" if self.config[0x6a] & 0x20 else "clear")
            if command == WRITE:
                start, region, size = struct.unpack_from("<QII", body)
                if region == CONFIG and start < 0x56 and start + size > 0x54:
                    length = self.log.stat().st_size if self.log.exists() else 0
                    self.changes.append((length, start, body[16:16+size].hex()))
            return super().message(command, body, fds)
        finally:
            for fd in fds:
                os.close(fd)


class Guest(linux_gui.Guest):
    def open_terminal(self):
        # Same first sign-in as two_cards.py. Dismiss the offline driver
        # search before asking the desktop for its terminal.
        self.wait(rb"first_present tid=\d+ win=\d+ size=560x", 20)
        time.sleep(12)
        self.screenshot("first")
        self.send("mouse_move 0 0")
        self.key("tab")
        self.key("ret")
        self.wait(rb"dock: screen_size=", 20)
        time.sleep(2)
        super().open_terminal()


def verify_primary_only(log):
    displays = re.findall(rb"PCI (\S+) (\S+) class=03:(\S+)", log)
    check(len(displays) == 1 and displays[0][1:] == (b"1234:1111", b"00"), "expected only firmware VGA")
    address = displays[0][0]
    check(re.fullmatch(rb"[0-9a-f]{2}:[01][0-9a-f]\.[0-7]", address), "invalid PCI address")
    check(re.findall(rb"GOP owner PCI (\S+)", log) == [address], "unknown or inconsistent owner")
    check(b"graphics " + address + b" 1234:1111 GOP owner=true" in log, "display owner not confirmed")
    check(b"verbose gpu=rest" in log and b"GPU check " not in log, "wrong boot mode")
    message = b"GPU rest: no other PCI display function"
    check(log.count(b"GPU rest:") == 1 and any(line.endswith(message) for line in log.splitlines()),
          "missing single display result")
    check(not guest_diagnostics(log), "guest diagnostics")


def main():
    cli = parser()
    cli.add_argument("--flat", type=Path, required=True, help="flat test kernel")
    cli.add_argument("--loader", type=Path, help="private verbose test loader")
    cli.add_argument("--rest", action="store_true", help="expect gpu=rest on the model")
    cli.add_argument("--pcie", choices=["clear", "pending"], help="status after bus master disable")
    cli.add_argument("--multifunction", action="store_true", help="advertise a shared slot")
    cli.add_argument("--hdmi", action="store_true", help="pair 28e0 with codec-less 22be on function one")
    cli.add_argument("--primary-only", action="store_true", help="run rest with the firmware VGA alone")
    args = cli.parse_args()
    if args.primary_only and (not args.rest or args.pcie or args.multifunction or args.hdmi):
        cli.error("--primary-only requires --rest without secondary device options")
    if args.hdmi and not args.multifunction:
        cli.error("--hdmi requires --multifunction")
    if args.multifunction and not args.loader:
        cli.error("--multifunction requires a private test loader")
    if args.rest and args.multifunction and not args.hdmi:
        cli.error("shared rest control requires --hdmi")
    if args.multifunction and args.pcie:
        cli.error("PCIe transition tests require an unshared slot")
    if args.pcie and not args.rest:
        cli.error("--pcie requires --rest")
    if args.rest and not args.loader:
        cli.error("--rest requires a private test loader")
    base = args.build.resolve(strict=True)
    print("Baseline", json.loads((base / "manifest.json").read_text())["commit"])
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=False)
    disk = args.output / "vm.qcow2"
    overlay(base, disk, [(args.flat.resolve(), "/System/kernel.bin")])
    inject_esp_kernel(base / DISK, disk, args.flat, args.loader)
    if args.primary_only:
        with boot(args, disk, fresh=True, cpus=2) as guest:
            guest.command("/system/bin/uname -a", expected_status=0)
            guest.screenshot("desktop")
        verify_primary_only(guest.log.read_bytes())
        print("PASS firmware VGA alone")
        return
    gpu_id = 0x28e0 if args.hdmi else 0x1436
    identity = f"10de:{gpu_id:04x}".encode()
    card = Secondary(args.output / "verify.log", args.pcie, gpu_id)
    if args.multifunction:
        card.config[14] = 0x80
    functions = [card]
    if args.hdmi:
        from cavs import Controller
        audio = Controller(3)
        for offset in (0, 0x2c):
            struct.pack_into("<HH", audio.config, offset, 0x10de, 0x22be)
        functions.append(audio)
    with tempfile.TemporaryDirectory() as work, ThreadPoolExecutor(len(functions)) as pool, ExitStack() as stack:
        tasks, devices = [], []
        for index, model in enumerate(functions):
            path = str(Path(work) / f"pci{index}")
            server = stack.enter_context(socket.socket(socket.AF_UNIX))
            server.bind(path)
            server.listen(1)
            server.settimeout(15)
            tasks.append(pool.submit(model.serve, server))
            device = {"driver": "vfio-user-pci", "bus": "peg", "addr": f"0.{index}",
                      "socket": {"type": "unix", "path": path}}
            if index == 0 and args.multifunction:
                device["multifunction"] = True
            devices.extend(["-device", json.dumps(device)])
        args.adjust_qemu = lambda cmd: cmd + [
            "-machine", "q35,memory-backend=ram", "-object",
            f"memory-backend-memfd,id=ram,size={MEMORY}M,share=on", "-device",
            "pcie-root-port,id=peg,addr=7.0,chassis=1"] + devices
        linux_gui.Guest = Guest
        with boot(args, disk, fresh=True, cpus=2) as guest:
            guest.command("/system/bin/uname -a", expected_status=0)
            guest.screenshot("desktop")
        for task in tasks:
            task.result(timeout=5)
    print("PMCSR writes", card.changes, "state", card.config[0x54] & 3,
          "MMIO", card.reads, card.writes)
    if args.pcie:
        print("PCIe trace", card.trace)
    log = guest.log.read_bytes()
    for line in log.splitlines():
        if b"GPU rest:" in line or b"GPU check " in line or b"GOP owner PCI" in line or identity in line or b"10de:22be" in line:
            print(line)
    check(b"PCI 01:00.0 " + identity + b" class=03:02" in log, "secondary missing")
    check(b"GOP owner PCI 00:01.0" in log, "unknown primary")
    check(not guest_diagnostics(log), "guest diagnostics")
    check(not (card.reads or card.writes), "secondary registers used")
    if args.hdmi:
        check(b"PCI 01:00.1 10de:22be class=04:03" in log, "audio sibling missing")
        check(b"GPU check 01:00.1" not in log, "audio treated as graphics")
        audio.verify()
    if args.rest:
        check(b"verbose gpu=rest" in log and b"GPU check " not in log, "wrong boot mode")
    if args.rest and not args.multifunction:
        if args.pcie:
            disabled = card.trace.index("off")
            last = "on" if args.pcie == "pending" else "power"
            check(disabled > 0 and card.trace[disabled-1:disabled+3] == ["clear", "off", args.pcie, last],
                  "PCIe checks out of order")
            if args.pcie == "pending":
                check(b"GPU rest: 01:00.0 10de:1436 transactions pending" in log, "late request missed")
                check(card.trace[-1] == "on" and card.config[4] & 4, "DMA not restored")
                check(card.config[0x54] & 3 == 0 and all(c == (0, 0x54, "0080") for c in card.changes),
                      "unexpected power write")
                print("PASS late pending, D0 retained and bus mastering restored")
                return
        check(log.count(b"GPU rest: 01:00.0 10de:1436 sleeps\r\n") == 1, "D3hot not confirmed")
        check(card.config[0x54] & 3 == 3, "secondary did not sleep")
        check(card.changes and card.changes[-1][0] > 0 and card.changes[-1][1:] == (0x54, "0300"),
              "missing D3hot write or PME status acknowledged")
        check(all(change == (0, 0x54, "0080") for change in card.changes[:-1]), "extra power write")
        print("PASS secondary D3hot")
        return
    # QEMU writes 0x8000 at startup in the control run too. Fail on any
    # later write, including a D3/D0 pair leaving the final state unchanged.
    check(all(change == (0, 0x54, "0080") for change in card.changes),
          "unexpected PMCSR write or write after serial output began")
    check(card.config[0x54] & 3 == 0, "unexpected power state")
    if args.rest:
        expected = b"GPU rest: 01:00.0 " + identity + b" skipped (shared device)"
        check(log.count(b"GPU rest:") == 1 and any(line.endswith(expected) for line in log.splitlines()),
              "missing exclusion reason for shared GPU")
        print("PASS shared GPU excluded from rest and still in D0")
        return
    check(b"GPU rest:" not in log, "sleep path selected")
    if args.loader:
        reason = b"shared device" if args.multifunction else b"bus master"
        expected = b"GPU check 01:00.0 " + identity + b" " + reason + b" later_pm=D0"
        check(sum(line.endswith(expected) for line in log.splitlines()) == 1, "secondary power sample")
        check(b"GPU check 00:01.0 1234:1111 primary or integrated later_pm=unknown" in log, "primary not excluded")
    else:
        check(b"GPU check " not in log, "diagnostic enabled by default")
    print("PASS secondary remained in D0")


if __name__ == "__main__":
    main()
