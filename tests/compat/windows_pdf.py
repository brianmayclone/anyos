#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Open a generated two-page file with an external x64 SumatraPDF portable build."""
import argparse
import hashlib
from pathlib import Path
import tempfile
import time

from common_base import overlay
from linux_gui import boot
from qmp_mouse import SCREEN, pointer
from run import check


def fixture():
    # A large marker makes the visual assertion independent of fonts, the
    # guest window position, the dock and the exact zoom chosen by the reader.
    objects = [b"<</Type/Catalog/Pages 2 0 R>>", b"<</Type/Pages/Count 2/Kids [3 0 R 4 0 R]>>"]
    for index in (5, 6):
        objects.append(b"<</Type/Page/Parent 2 0 R/MediaBox [0 0 300 400]/Contents %d 0 R"
                       b"/Resources << /Font << /F1 7 0 R >> >> >>" % index)
    for page, color in enumerate((b"1 0 0", b"0 0 1"), start=1):
        content = color + b" rg 20 100 200 100 re f BT /F1 24 Tf 30 300 Td (Page %d) Tj ET\n" % page
        objects.append(b"<</Length %d>>\nstream\n" % len(content) + content + b"endstream")
    objects.append(b"<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>")
    data = b"%PDF-1.4\n"
    xref = b"xref\n0 8\n0000000000 65535 f \n"
    for index, obj in enumerate(objects, start=1):
        xref += b"%010d 00000 n \n" % len(data)
        data += b"%d 0 obj\n" % index + obj + b"\nendobj\n"
    return data + xref + b"trailer\n<</Size 8/Root 1 0 R>>\nstartxref\n%d\n%%%%EOF\n" % len(data)


def stage(args, work):
    with args.exe.open("rb") as stream:
        print("SumatraPDF SHA-256", hashlib.file_digest(stream, "sha256").hexdigest(), flush=True)
    pdf = work / "two-pages.pdf"
    pdf.write_bytes(fixture())
    files = [(args.exe, "/System/bin/pdfprobe.exe"), (pdf, "/System/var/wxe/drive_c/two-pages.pdf")]
    if args.wxe:
        files.append((args.wxe, "/System/bin/wxe"))
    disk = work / "pdf.qcow2"
    overlay(args.build / "common-base" / args.base, disk, files)
    return disk


def expect_page(guest, name, marker, other, *, min_samples=600, max_samples=None):
    path = guest.log.with_suffix(".ppm")
    try:
        for _ in range(60):
            guest.send(f'screendump "{path}"')
            header, sep, pixels = path.read_bytes().partition(b"\n255\n")
            check(sep and header.startswith(b"P6\n") and len(pixels) % 3 == 0,
                  "unexpected QEMU screendump format")
            # Sample complete RGB pixels. Offset byte matches would identify
            # runs of pure red as blue if shifted by one channel.
            counts = {marker: 0, other: 0}
            for offset in range(0, len(pixels), 3 * 19):
                color = pixels[offset:offset + 3]
                if color in counts:
                    counts[color] += 1
            size = counts[marker]
            if (size > min_samples and counts[other] < 60
                    and (max_samples is None or size < max_samples)):
                print(name, "marker samples", size, flush=True)
                guest.screenshot(name)
                return size
            time.sleep(.25)
        guest.screenshot(name + "-failed")
        raise TimeoutError(f"missing PDF marker for {name}")
    finally:
        path.unlink(missing_ok=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("exe", type=Path, help="SumatraPDF portable x64 executable")
    parser.add_argument("--build", type=Path, default=Path("build"))
    parser.add_argument("--base", choices=("clean", "lxe", "current"), default="clean")
    parser.add_argument("--wxe", type=Path, help="override WXE only in the private overlay")
    parser.add_argument("--qemu", default="qemu-system-x86_64")
    parser.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    parser.add_argument("--zoom", action="store_true", help="also check zoom out and back in")
    args = parser.parse_args()
    if args.zoom:
        check(SCREEN == (1024, 768), "zoom requires the 1024x768 compatibility desktop")
    args.output = Path(tempfile.mkdtemp(dir=args.build.resolve(), prefix="pdf-"))
    print("Logs and screenshots", args.output, flush=True)
    with tempfile.TemporaryDirectory(dir=args.output) as tmp:
        disk = stage(args, Path(tmp))
        qmp = str(args.output / "zoom.qmp") if args.zoom else None
        with boot(args, disk, fresh=True, qmp=qmp) as guest:
            guest.command("wxe setup")
            guest.enter("wxe run /system/bin/pdfprobe.exe two-pages.pdf")
            red, blue = bytes((255, 0, 0)), bytes((0, 0, 255))
            expect_page(guest, "first", red, blue)
            guest.key("pgdn")
            expect_page(guest, "next", blue, red)
            guest.key("home")
            expect_page(guest, "home", red, blue)
            guest.key("end")
            expect_page(guest, "last", blue, red)
            if args.zoom:
                guest.key("home")
                initial = expect_page(guest, "before-zoom", red, blue)
                # Toolbar positions for portable 3.6.1 at 100% desktop scale.
                # Require a visible reduction and a return to the original
                # area, allowing for pixel rounding and the sampling stride.
                with pointer(guest, qmp) as mouse:
                    mouse((551, 93), "left-down", "left-up")
                    expect_page(guest, "zoom-out", red, blue, max_samples=initial * .90)
                    mouse((571, 93), "left-down", "left-up")
                    expect_page(guest, "zoom-in", red, blue,
                                min_samples=initial * .97, max_samples=initial * 1.03)
                print("PASS SumatraPDF toolbar zoom out and back")
    print("PASS SumatraPDF rendered both pages with keyboard navigation")


if __name__ == "__main__":
    main()
