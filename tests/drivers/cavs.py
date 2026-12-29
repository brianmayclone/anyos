"""Probe Comet Lake-LP in both PCI classes without codecs, next to legacy AC97."""
from concurrent.futures import ThreadPoolExecutor
from contextlib import ExitStack
import json
import os
from pathlib import Path
import socket
import struct
import sys
import tempfile
import time

from dead_card import Card
from i2c_pad import READ, WRITE, answer

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "compat"))
from linux_gui import MEMORY, boot, parser
from run import check, guest_diagnostics


class Controller(Card):
    """HDA 1.0, one output stream. STATESTS remains zero after reset."""
    def __init__(self, subclass, stuck=None):
        super().__init__(0x8086, 0x02c8, 0)
        self.ranges = {0: (16384, 4)}
        self.config_write(0x10, bytes(24))
        self.config[10:12] = bytes([subclass, 4])
        self.config[0x34] = 0x50  # PM only, no MSI capability at 0x40
        self.config[0x40:0x50] = bytes(16)
        self.config[0x48] = 0x40
        self.regs = bytearray(16384)
        struct.pack_into("<HBB", self.regs, 0, 0x1001, 0, 1)
        self.trace = []
        self.stuck = stuck

    def message(self, command, body, fds):
        try:
            if command in (READ, WRITE):
                at, region, size = struct.unpack_from("<QII", body)
                if region == 0:
                    if command == WRITE:
                        self.regs[at:at+size] = body[16:16+size]
                    if self.stuck is not None and (command, at, size) == (READ, 8, 4):
                        # Compress only consecutive failed polls, retaining their position.
                        if self.regs[8] != self.stuck:
                            if self.trace and self.trace[-1][0] == "poll":
                                count = self.trace.pop()[2] + 1
                            else:
                                count = 1
                            self.trace.append(("poll", 8, count, self.stuck))
                            return body[:16] + struct.pack("<I", self.stuck)
                    data = self.regs[at:at+size]
                    self.trace.append(("r" if command == READ else "w", at, size,
                                       int.from_bytes(data, "little")))
                    return body[:16] + (data if command == READ else b"")
            return super().message(command, body, fds)
        finally:
            for fd in fds:
                os.close(fd)

    def serve(self, listener):
        with listener.accept()[0] as client:
            try:
                while answer(client, self):
                    pass
            except (EOFError, ConnectionResetError):
                pass

    def verify(self):
        print(f"04:{self.config[10]:02x}", self.trace)
        if self.stuck is not None:
            start = [("w", 32, 4, 0), ("w", 8, 4, 0)]
            if self.stuck == 0:
                start += [("r", 8, 4, 0), ("w", 8, 4, 1)]
            cleanup = [("w", 32, 4, 0), ("w", 76, 1, 0), ("w", 92, 1, 0), ("w", 8, 4, 0)]
            probe = [("r", 0, 2, 0x1001), ("r", 3, 1, 1), ("r", 2, 1, 0)]
            check(self.trace == probe + start + [("poll", 8, 100_000, self.stuck)] + cleanup,
                  "unexpected HDA probe, reset timeout or cleanup")
            return
        writes = [op[1:] for op in self.trace if op[0] == "w"]
        check(writes == [(0x20, 4, 0), (8, 4, 0), (8, 4, 1),
                         (0x20, 4, 0), (0x4c, 1, 0), (0x5c, 1, 0), (8, 4, 0)],
              "unexpected HDA reset or cleanup")
        released = self.trace.index(("w", 8, 4, 1))
        check(("r", 14, 2, 0) in self.trace[released+1:-4], "missing codec check")


def main():
    cli = parser()
    cli.add_argument("--playback", action="store_true", help="play the AC97 controls from the test ISO")
    cli.add_argument("--stuck-reset", action="store_true", help="hold CRST high on 04:01 and low on 04:03")
    args = cli.parse_args()
    base = args.build.resolve(strict=True)
    print("Baseline", json.loads((base / "manifest.json").read_text())["commit"])
    args.output = args.output.resolve()
    args.output.mkdir(parents=True)
    args.audio_capture = args.output / "ac97.wav"
    extra = ["-machine", "q35,memory-backend=ram", "-object",
             f"memory-backend-memfd,id=ram,size={MEMORY}M,share=on"]
    if args.playback:
        sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "audio"))
        from playback import make_iso, analyze
        make_iso(args.output)
        extra += ["-drive", f"if=none,id=tones,media=cdrom,format=raw,readonly=on,file={args.output}/audio.iso",
                  "-device", "ide-cd,drive=tones,bus=ahci0.1"]
    cards = [Controller(1, 1), Controller(3, 0)] if args.stuck_reset else [Controller(1), Controller(3)]
    with tempfile.TemporaryDirectory() as work, ThreadPoolExecutor(2) as pool, ExitStack() as stack:
        servers = []
        for i, card in enumerate(cards):
            path = str(Path(work) / f"hda{i}")
            listener = stack.enter_context(socket.socket(socket.AF_UNIX))
            listener.bind(path)
            listener.listen(1)
            listener.settimeout(15)
            servers.append(pool.submit(card.serve, listener))
            extra += ["-device", json.dumps({"driver": "vfio-user-pci", "addr": f"{14+i:x}.0",
                      "socket": {"type": "unix", "path": path}})]
        args.adjust_qemu = lambda cmd: cmd + extra
        with boot(args, base / "anyos-uefi.img", fresh=True, cpus=4, standard_user=True) as guest:
            if args.playback:
                guest.open_terminal()
                for name in ("a", "b"):
                    result = guest.command(f"play /mnt/cdrom0/{name}.wav", 15)
                    check(b"Done." in result, "playback failed")
                    time.sleep(.7)
        for server in servers:
            server.result(timeout=5)
    log = (args.output / "verify.log").read_bytes()
    for card in cards:
        card.verify()
        ident = f"8086:02c8 class=04:{card.config[10]:02x}".encode()
        check(log.count(ident) == 1, f"guest did not enumerate {ident!r}")
    check(b"8086:2415 class=04:01" in log, "missing AC97 control")
    check(log.count(b"HDA: 8086:02c8 ") == 2, "wrong HDA selection")
    for action in (b"enter", b"leave"):
        check(log.count(b"HDA: Controller did not " + action + b" reset") == int(args.stuck_reset),
              "unexpected reset diagnostic")
    check(log.count(b"HDA: No codecs detected (STATESTS=0)") == (0 if args.stuck_reset else 2),
          "wrong codec count")
    check(log.count(b"AC97: NAMBAR=") == 1 and b"Audio: registered 'Intel AC'97'" in log,
          "legacy AC97 selection")
    if args.playback:
        analyze(args.audio_capture)
    errors = guest_diagnostics(log)
    check(not errors, str(errors))
    print("PASS both HDA cleanup sequences, legacy AC97 registered")


if __name__ == "__main__":
    main()
