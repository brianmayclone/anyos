# SPDX-License-Identifier: MIT
"""Metal through the graphics service. Pass --macos-programs DIR to tests/drivers/nt/card.py.

DIR contains mxe-host with MXE_METAL=trace, metal-x86_64 and metal-arm64 built
from tests/mxe/metal.m, Shotcut.app and a minute of silent testsrc2 as card.mp4.
Build the Windows graphics service with --trace-submits. Generate the silent clip
with ffmpeg -f lavfi -i testsrc2=s=480x270:r=12:d=60 -vf FILTER -an card.mp4.
FILTER is six comma-separated drawbox=X:Y:160:24:COLOR:t=fill filters, at Y=16
and Y=230 with red at X=0, lime at X=160 and blue at X=320 in each band.
Run this module directly for the control with no installed display driver.
The model uses a Windows CPU driver. Only the hardware run can establish RTX use.
"""
import re
import time

from linux_graphics_card import PROCESSOR, WORKER, device_name, frame, changed
from run import check

PROBES = {"x86_64": "/Users/Shared/mi", "arm64": "/Users/Shared/ma"}
REPORT = re.compile(r'^MXE_CARD name="([^"\r\n]+)" pixel=ff0000ff compute=966 elapsed_us=([1-9]\d*) failures=0(?=\r?$|\[[0-9]+\])', re.M)


def files(folder, local=False):
    items = [("mxe-host", "/System/mxe/bin/mxe-host")]
    items.extend(("metal-" + arch, path) for arch, path in PROBES.items())
    if not local:
        items.extend([("Shotcut.app", "/Applications/Shotcut.app"), ("card.mp4", "/Users/Shared/card.mp4")])
    return [((folder / name).resolve(strict=True), dest) for name, dest in items]


def verify(data, model=False, local=False, app=False):
    """Match the Metal device to the selected backend and submit function for this run."""
    text = data.decode(errors="replace")
    check("MXE Metal FAIL" not in text, "failed Metal presentation")
    devices = re.findall(r'MXE Metal: (Venus|local) device "([^"\r\n]+)"', text)
    check(devices and len(set(devices)) == 1, "missing or conflicting Metal device traces")
    route, name = devices[0]
    if local:
        check(route == "local" and PROCESSOR.search(name) and "Venus" not in name and WORKER not in data,
              "expected local software rendering without the driver")
    else:
        check(route == "Venus" and WORKER in data, "missing Venus worker")
        actual = device_name(name, model)
        check(name == f"Virtio-GPU Venus ({actual})", "unexpected Venus device name")
        check(f"graphics service: {actual} is ready" in text, "service device differs from Metal")
        # Only a successful submission by this client counts. Periodic kernel
        # samples can still belong to a previous worker or one warming up.
        start = text.index("MXE Metal:")
        end = len(text) if app else text.find("MXE_CARD ")
        check(end > start, "missing Metal result after the device trace")
        submits = re.findall(r"graphics submit: worker=([1-9]\d*) module=(\S+)\r?$", text[start:end], re.M)
        opened = re.findall(r"graphics open: worker=([1-9]\d*)\r?$", text[:start], re.M)
        # Other desktop clients may open a worker without drawing. Require
        # the most recent open before Metal and exactly one submit trace.
        check(opened and text[:start].count("graphics open:") == len(opened) and
              text.count("graphics submit:") == len(submits) == 1 and submits[0][0] == opened[-1],
              "expected one submitting worker for this Metal instance")
        expected = "real.dll" if model else "nvoglv64.dll"
        check(submits[0][1].lower() == expected, "missing or wrong Vulkan submit module")
        if model:
            check(PROCESSOR.search(actual), "expected the CPU model")
        else:
            check(re.search(r"\bNVIDIA\b.*\bRTX 5090\b", actual), "expected the NVIDIA RTX 5090")
        name = actual
    elapsed = None
    if not app:
        matches = REPORT.findall(text)
        check(text.count("MXE_CARD ") == len(matches) == 1 and matches[0][0] == name, "wrong MTLDevice, pixels, compute or timing")
        elapsed = int(matches[0][1])
    return name, elapsed


# The clip has two identical red/green/blue bands around the moving video.
BANDS = re.compile(rb"(?:[\xb0-\xff][\x00-\x50]{2}){24,}(?:...){0,5}"
                   rb"(?:[\x00-\x50][\xb0-\xff][\x00-\x50]){24,}(?:...){0,5}"
                   rb"(?:[\x00-\x50]{2}[\xb0-\xff]){24,}", re.S)


def region(size, pixels):
    width, height = size
    stride = width * 3
    rows = []
    for y in range(0, height, 4):
        match = BANDS.search(pixels, y * stride, (y + 1) * stride)
        if match and match.start() % 3 == 0:
            rows.append((y, match.start() % stride, match.end() - match.start()))
    if len(rows) >= 4:
        top, x, span = rows[0]
        bottom, other, last = rows[-1]
        if abs(x - other) < 9 and abs(span - last) < 12 and span // 8 < bottom - top < span // 5:
            return x, top, bottom, span


def preview(guest, left):
    """Compare only moving content between the two stationary test bands."""
    before = None
    while left() > 8:
        size, pixels = frame(guest, "video")
        box = region(size, pixels)
        if box:
            x, top, bottom, span = box
            stride = 3 * size[0]
            clip = b"".join(pixels[i:i+span] for i in range(top*stride+x, bottom*stride+x, stride))
            if before and before[0] == box and (count := changed(before[1], clip)) > 500:
                guest.screenshot("shotcut")
                return count
            before = box, clip
        time.sleep(.4)
    guest.screenshot("no-preview")
    raise TimeoutError("no moving Shotcut preview")


def prove(guest, output, left, model=False, photos=True, local=False):
    check(photos or local, "Shotcut requires preview captures")
    results = []
    mode = "local" if local else "model" if model else "RTX"
    guest.enter("export MXE_METAL=trace")
    for arch, path in PROBES.items():
        guest.enter("export MXE_ARCH=" + arch)
        start = guest.log.stat().st_size
        guest.command(f"mxe run {path} --card", left(), expected_status=0)
        data = guest.log.read_bytes()[start:]
        (output / (arch + ".log")).write_bytes(data)
        name, elapsed = verify(data, model, local)
        if not results:
            first = name
        check(name == first, "Metal devices differ between architectures")
        results.append(f"MXE {mode} {arch} {name} four pixels, 32 squares, {elapsed} us")
        print(results[-1], flush=True)
    if not local:
        start = guest.log.stat().st_size
        guest.enter("mxe run /Applications/Shotcut.app/Contents/MacOS/Shotcut /Users/Shared/card.mp4")
        count = preview(guest, left)
        guest.key("ctrl-q")
        guest.wait(guest.done, left())
        data = guest.log.read_bytes()[start:]
        (output / "shotcut.log").write_bytes(data)
        name, _ = verify(data, model, app=True)
        check(name == first, "Shotcut chose a different device")
        results.append(f"MXE {mode} Shotcut {name} {count} changed pixels")
    return results


def control():
    """Use a fresh private overlay on the same display image with no NT driver."""
    import argparse
    from pathlib import Path
    import subprocess
    import linux_gui
    from overlay_files import inject

    cli = argparse.ArgumentParser(description=control.__doc__)
    cli.add_argument("--disk", type=Path, required=True)
    cli.add_argument("--macos-programs", type=Path, required=True)
    cli.add_argument("--output", type=Path, required=True)
    cli.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    args = cli.parse_args()
    base = args.disk.resolve(strict=True)
    out = args.output.resolve()
    out.mkdir(parents=True)
    disk = out / "control.qcow2"
    subprocess.run(["qemu-img", "create", "-q", "-f", "qcow2", "-F", "raw", "-b", base, disk], check=True)
    try:
        inject(base, disk, files(args.macos_programs, local=True))
        boot = argparse.Namespace(output=out, qemu="qemu-system-x86_64", ovmf=args.ovmf, host_gpu=None)
        with linux_gui.boot(boot, disk, fresh=False) as guest:
            prove(guest, out, lambda: 70, local=True)
    finally:
        disk.unlink(missing_ok=True)


if __name__ == "__main__":
    control()
