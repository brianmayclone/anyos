# SPDX-License-Identifier: MIT
"""Run the HDA baseline with a synthetic ALSA source and file sink only.

Build hda_idle.rs with guest_probe.build_probe. Pass --probe FILE --build BASE
--nvme --output DIR and redirect stderr to DIR.qemu.log for the DMA trace.

For --gain-trace apply tests/audio/hda_gain.patch to a disposable source
tree, build the kernel there and pass its flat image via --power-kernel.
Use verbose boot. The patch records successful input gain reads under the
HDA lock. The slot match requires one codec, no reset and no ring wrap.
"""
import json
import time
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "compat"))
from common_base import DISK, overlay
from overlay_files import inject_esp_kernel
from linux_gui import boot, parser
from qmp_mouse import pointer
from run import check, guest_diagnostics
from synthetic_microphone import answer, microphone
from hda_idle_trace import verify_capture
from hda_commands import completed, recovered


def main():
    cli = parser()
    cli.add_argument("--probe", type=Path, required=True)
    cli.add_argument("--deny", action="store_true", help="refuse synthetic input and require output only")
    cli.add_argument("--power-kernel", type=Path, help="flat kernel with verbose group power diagnostics")
    cli.add_argument("--lost-power-reply", action="store_true",
                     help="expect a test kernel to skip rirb_read after submitting verb 0xf000f")
    cli.add_argument("--gain-trace", action="store_true",
                     help="match idle commands against the test-only gain trace")
    cli.add_argument("--monitor", type=Path, help="check the sound menu on a 1024x768 gain-trace fixture")
    args = cli.parse_args()
    if args.monitor and not args.gain_trace:
        cli.error("--monitor needs --gain-trace")
    if args.gain_trace and (not args.power_kernel or args.lost_power_reply):
        cli.error("--gain-trace requires a diagnostic kernel without fault injection")
    if args.lost_power_reply and not args.power_kernel:
        cli.error("--lost-power-reply requires --power-kernel")
    base = args.build.resolve(strict=True)
    print("Baseline", json.loads((base / "manifest.json").read_text())["commit"])
    args.output = args.output.resolve()
    args.output.mkdir(parents=True)
    disk = args.output / "vm.qcow2"
    files = [(args.probe.resolve(strict=True), "/System/bin/hdaprobe")]
    if args.power_kernel:
        files.append((args.power_kernel.resolve(strict=True), "/System/kernel.bin"))
    if args.monitor:
        files.append((args.monitor.resolve(strict=True), "/System/audiomon"))
    overlay(base, disk, files)
    if args.power_kernel:
        inject_esp_kernel(base / DISK, disk, args.power_kernel)
    devices = microphone(args.output / "sound")
    devices[devices.index("intel-hda")] += ",debug=2"
    devices += ["-trace", "enable=hda_audio_overrun"]
    args.adjust_qemu = lambda command: command + devices
    qmp = str(args.output / "q")
    with boot(args, disk, fresh=True, qmp=qmp, cpus=4, online=False) as guest:
        with pointer(guest, qmp) as mouse:
            guest.enter("hdaprobe deny" if args.deny else "hdaprobe")
            answer(guest, mouse, args.output, "synthetic", allow=not args.deny)
            guest.wait(b"PASS HDA idle denied reopen" if args.deny else b"PASS HDA idle duplex reopen", 30)
            # Keep the controller visible after the final output stop.
            time.sleep(3)
            if args.monitor:
                from hda_gain import check_menu
                check_menu(guest, mouse)
    log = guest.log.read_bytes()
    check(b"Audio: registered 'Intel HDA'" in log, "wrong audio route")
    diagnostics = guest_diagnostics(log)
    print("Guest diagnostics", diagnostics)
    trace = Path(str(args.output) + ".qemu.log").read_text(errors="replace")
    count, tail = (recovered if args.lost_power_reply else completed)(trace.splitlines())
    print("Completed codec exchanges", count, "verbs after final stop", [hex(v) for v in tail])
    if args.power_kernel:
        check(trace.count("verb 0x001f000f") == 1, "expected one group capability query")
        check("verb 0x00170503" not in trace, "unexpected group D3 request")
        expected = (b"HDA: power query failed, restarting link" if args.lost_power_reply else
                    b"HDA: group 1 power states=0x00000000 D0+D3=false")
        check(log.count(expected) == 1, "unexpected power probe result")
        print("PASS unread reply discarded" if args.lost_power_reply else "PASS no D3 advertised or requested")
    if args.gain_trace:
        from hda_gain import idle_reader
        tid = idle_reader(log, count, tail)
        print(f"PASS audiomon T{tid} read input gain in slots {count - len(tail) + 1}..{count}")
    verify_capture(trace.splitlines(), (args.output / "sound/played.raw").read_bytes(), deny=args.deny)
    check(not diagnostics, "guest diagnostics")
    print("PASS HDA playback, reopen and stop with", "denied input" if args.deny else "duplex")


if __name__ == "__main__":
    main()
