# SPDX-License-Identifier: MIT
"""Run the HDA baseline with a synthetic ALSA source and file sink only.

Build hda_idle.rs with guest_probe.build_probe. Pass --probe FILE --build BASE
--nvme --output DIR and redirect stderr to DIR.qemu.log for the DMA trace.

Verbose kernels with the group power diagnostic must issue one query.
Use --legacy-no-power-query only with an older unmodified baseline such
as 5ba6077909d8. Injected kernels always require the query.

For --numbered-pause --trace-discard apply tests/audio/hda_discard.patch
in a disposable source tree and pass its verbose kernel via --power-kernel.
The probe expects one stale read. Logging after unlocking may affect timing.

For --overtake use the same patched kernel. Two short pauses with a read
between them must leave more than a ring unread within the 300 ms limit.
The numbered source must match the full observed backlog exactly.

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
from hda_idle_trace import (verify_denial, verify_capture, verify_input_only,
                            verify_input_release, verify_termination)
from hda_commands import check_power, completed, recovered


def parse_args():
    cli = parser()
    cli.add_argument("--probe", type=Path, required=True)
    mode = cli.add_mutually_exclusive_group()
    mode.add_argument("--kill-pending", action="store_true", help="terminate a pending requester and deny a fresh request")
    mode.add_argument("--kill-input", action="store_true", help="terminate the recording child during capture")
    mode.add_argument("--exit-input", action="store_true", help="exit during capture without an explicit stop")
    mode.add_argument("--overtake", action="store_true", help="force a numbered DMA overtake in two short pauses")
    mode.add_argument("--numbered-pause", action="store_true", help="measure source index gap across stale input discard")
    mode.add_argument("--numbered-input", action="store_true", help="check frame sequence through a short pause")
    mode.add_argument("--brief-input", action="store_true", help="read buffered input after a short pause")
    mode.add_argument("--pause-input", action="store_true", help="pause input reads beyond the stale data deadline")
    mode.add_argument("--input-only", action="store_true", help="capture synthetic input without output DMA")
    mode.add_argument("--replace-input", dest="sequence", action="store_const", const="replace",
                      help="record in the parent after terminating the recording child")
    mode.add_argument("--reopen-input", dest="sequence", action="store_const", const="reopen",
                      help="allow two consecutive single-use recordings")
    mode.add_argument("--retry-input", dest="sequence", action="store_const", const="retry",
                      help="deny then allow a new request on the same thread")
    mode.add_argument("--deny-reopen", dest="sequence", action="store_const", const="decline",
                      help="allow one recording then deny the next request on the same thread")
    mode.add_argument("--deny-only", action="store_true", help="refuse input without playing any audio")
    mode.add_argument("--rapid", action="store_true", help="play again as soon as the guest reports idle, without input")
    mode.add_argument("--deny", action="store_true", help="refuse synthetic input and require output only")
    kernel = cli.add_mutually_exclusive_group()
    kernel.add_argument("--legacy-no-power-query", action="store_true",
                        help="expect zero group queries on a pre-diagnostic baseline")
    kernel.add_argument("--power-kernel", type=Path, help="flat kernel with verbose group power diagnostics")
    cli.add_argument("--lost-power-reply", action="store_true",
                     help="expect a test kernel to skip rirb_read after submitting verb 0xf000f")
    cli.add_argument("--gain-trace", action="store_true",
                     help="match idle commands against the test-only gain trace")
    cli.add_argument("--monitor", type=Path, help="check the sound menu on a 1024x768 gain-trace fixture")
    cli.add_argument("--trace-discard", action="store_true", help="require hda_discard.patch for the numbered pause")
    args = cli.parse_args()
    if args.overtake:
        if not args.power_kernel:
            cli.error("--overtake requires --power-kernel with hda_discard.patch")
        args.trace_discard = True
    if args.trace_discard and not ((args.numbered_pause or args.overtake) and args.power_kernel):
        cli.error("--trace-discard requires --numbered-pause and --power-kernel")
    args.pause_input = args.pause_input or args.numbered_pause or args.overtake
    args.brief_input = args.brief_input or args.numbered_input
    args.capture_only = args.input_only or args.brief_input or args.pause_input or args.exit_input or args.kill_input or bool(args.sequence)
    args.expect_idle = args.deny_only or args.kill_pending
    if (args.capture_only or args.expect_idle) and args.gain_trace:
        cli.error("--gain-trace requires a final output stop")
    if args.monitor and not args.gain_trace:
        cli.error("--monitor needs --gain-trace")
    if args.gain_trace and (not args.power_kernel or args.lost_power_reply):
        cli.error("--gain-trace requires a diagnostic kernel without fault injection")
    if args.lost_power_reply and not args.power_kernel:
        cli.error("--lost-power-reply requires --power-kernel")
    return args


def main():
    args = parse_args()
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
    if args.numbered_input or args.numbered_pause or args.overtake:
        from hda_sequence import numbered_frames
        (args.output / "sound/tone.raw").write_bytes(numbered_frames(48000 * 60))
    devices[devices.index("intel-hda")] += ",debug=2"
    devices += ["-trace", "enable=hda_audio_overrun"]
    args.adjust_qemu = lambda command: command + devices
    exchanges = recovered if args.lost_power_reply else completed
    trace_path = Path(str(args.output) + ".qemu.log")
    qmp = str(args.output / "q")
    with boot(args, disk, fresh=True, qmp=qmp, cpus=4, online=False) as guest:
        with pointer(guest, qmp) as mouse:
            if args.sequence:
                mode = args.sequence
                first_allowed = mode != "retry"
                second = False

                def decide(*events):
                    # Check the trace up to the snapshot before each QMP click.
                    snapshot = trace_path.read_bytes()
                    lines = snapshot.decode(errors="replace").splitlines()
                    size = (args.output / "sound/played.raw").stat().st_size
                    if second and first_allowed:
                        verify_input_only(lines)
                        _, released = exchanges(lines, stream=0)
                        verify_input_release(released, size)
                        print("First release", [hex(v) for v in released])
                    else:
                        verify_denial(lines, size)
                    print("Idle before decision at trace byte", len(snapshot))
                    mouse(*events)

                guest.enter("hdaprobe " + mode)
                answer(guest, decide, args.output, "first", allow=first_allowed)
                if mode == "replace":
                    guest.wait(rb"HDA child \d+ status 4294967294 HDA synthetic frames=", 30)
                guest.wait(b"HDA second request pending", 30)
                second = True
                answer(guest, decide, args.output, "second", allow=mode != "decline")
                result = "child terminated" if mode == "replace" else f"{mode} only"
                guest.wait(f"PASS HDA {result}".encode(), 30)
            elif args.kill_pending:
                guest.enter("hdaprobe cancel")
                guest.wait(rb"HDA child \d+ status 4294967294 HDA child request pending", 15)
                guest.wait(b"HDA replacement request pending", 10)
                answer(guest, mouse, args.output, "replacement", allow=False)
                guest.wait(b"HDA synthetic input closed", 12)
                guest.wait(b"PASS HDA child terminated", 10)
            elif args.kill_input:
                guest.enter("hdaprobe terminate")
                answer(guest, mouse, args.output, "synthetic", allow=True)
                guest.wait(rb"HDA child \d+ status 4294967294 ", 30)
                guest.wait(b"PASS HDA child terminated", 10)
            elif args.exit_input:
                guest.enter("hdaprobe exit")
                tid = guest.wait(rb"spawn: '/System/bin/hdaprobe' -> T\d+ ", 15).split()[-1][1:]
                answer(guest, mouse, args.output, "synthetic", allow=True)
                guest.wait(b"HDA exiting without capture stop", 30)
                guest.wait(rb"lxe exit: tid=" + tid + rb" parent=\d+ code=0\b", 10)
                print("Capture owner exited", tid)
            elif args.input_only or args.brief_input or args.pause_input or args.deny_only:
                mode = "refuse" if args.deny_only else "input"
                if args.pause_input or args.brief_input:
                    mode = "pause" if args.pause_input else "brief"
                if args.numbered_input or args.numbered_pause or args.overtake:
                    mode = "overtake" if args.overtake else "gap" if args.numbered_pause else "numbered"
                guest.enter("hdaprobe " + mode)
                answer(guest, mouse, args.output, "synthetic", allow=not args.deny_only)
                success = f"PASS HDA {mode} only".encode()
                result = guest.wait(success + rb"|PANIC: panicked at [^\r\n]*hda_idle\.rs:", 30)
                check(result.endswith(success), "HDA probe panicked during " + mode)
            elif args.rapid:
                guest.enter("hdaprobe rapid")
                guest.wait(rb"PASS HDA rapid reopen [0-9]+ [0-9]+ [0-9]+ ms", 30)
            else:
                guest.enter("hdaprobe deny" if args.deny else "hdaprobe")
                answer(guest, mouse, args.output, "synthetic", allow=not args.deny)
                guest.wait(b"PASS HDA idle denied reopen" if args.deny else b"PASS HDA idle duplex reopen", 30)
            # Keep the controller visible after the final stream stop.
            time.sleep(3)
            if args.monitor:
                from hda_gain import check_menu
                check_menu(guest, mouse)
    log = guest.log.read_bytes()
    check(b"Audio: registered 'Intel HDA'" in log, "wrong audio route")
    if args.kill_input or args.kill_pending or args.sequence == "replace":
        verify_termination(log)
    diagnostics = guest_diagnostics(log)
    print("Guest diagnostics", diagnostics)
    trace = trace_path.read_text(errors="replace")
    count, tail = exchanges(trace.splitlines(), stream=0 if args.capture_only else 4)
    if args.expect_idle:
        print("Completed codec exchanges", count)
    else:
        print("Completed codec exchanges", count, "verbs after final stop", [hex(v) for v in tail])
    check_power(trace.splitlines(), queried=not args.legacy_no_power_query)
    if not args.legacy_no_power_query:
        expected = (b"HDA: power query failed, restarting link" if args.lost_power_reply else
                    b"HDA: group 1 power states=0x00000000 D0+D3=false")
        check(log.count(expected) == 1, "unexpected power probe result")
        print("PASS unread reply discarded" if args.lost_power_reply else "PASS no D3 advertised or requested")
    if args.gain_trace:
        from hda_gain import idle_reader
        tid = idle_reader(log, count, tail)
        print(f"PASS audiomon T{tid} read input gain in slots {count - len(tail) + 1}..{count}")
    if args.expect_idle:
        verify_denial(trace.splitlines(), (args.output / "sound/played.raw").stat().st_size)
        check(not diagnostics, "guest diagnostics")
        print("PASS HDA denial without stream activity")
        return
    if args.capture_only:
        skipped = verify_input_only(trace.splitlines(), runs=2 if args.sequence in ("reopen", "replace") else 1,
                          guest_log=log, pause=args.pause_input, brief=args.brief_input,
                          numbered_pause=args.numbered_pause, overtake=args.overtake)
        if args.trace_discard:
            from hda_sequence import verify_discard
            verify_discard(log, skipped, overtake=args.overtake)
        verify_input_release(tail, (args.output / "sound/played.raw").stat().st_size)
        check(not diagnostics, "guest diagnostics")
        print("PASS HDA capture and stop without playback")
        return
    verify_capture(trace.splitlines(), (args.output / "sound/played.raw").read_bytes(),
                   deny=args.deny or args.rapid, guest_log=log)
    check(not diagnostics, "guest diagnostics")
    mode_name = "rapid output only" if args.rapid else ("denied input" if args.deny else "duplex")
    print("PASS HDA playback, reopen and stop with", mode_name)


if __name__ == "__main__":
    main()
