#!/usr/bin/env python3
"""Offline Microsoft Office installer diagnostics on a disposable anyOS disk."""
import argparse
import hashlib
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import time

from linux_gui import boot
from run import check

# Keep the reproduction tied to known vendor media. No downloads, account
# interaction, automatic license acceptance or Windows binaries in the tree.
HASHES = {
    "odt": "28bc762075c758b5ef841fe94487565168deeed59f78ded5d5dfdfb08a9e827a",
    "setup.exe": "daea2a1c2beef16e88dded58916b9c4d816ff247e76ee5ebb41c3810fee16be1",
    "setup64": "2ec4b58e3dc672cab15f7222e3098594db305562ec50e1385c73faaf439858b1",
    "i640": "0299bac30e3d9e959339e8e847842cdd073f4a7eccecc2d9599844601655c490",
}
CONFIG = """<Configuration>
  <Add OfficeClientEdition="64" Channel="Current">
    <Product ID="O365ProPlusRetail"><Language ID="en-us" /></Product>
  </Add>
  <Display Level="Full" AcceptEULA="FALSE" />
</Configuration>
"""


def verify(path, kind):
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(chunk)
    check(digest.hexdigest() == HASHES[kind],
          f"unexpected {kind} SHA-256, see docs/wxe/office.md")


def stage(args, work):
    build = args.build.resolve()
    root = work / "root"
    shutil.copytree(build / "sysroot", root, symlinks=True)
    # Launch from the WXE profile so the PE sees a round-trippable DOS
    # module name. A native /System/bin path has no backslash component.
    drive = root / "System/var/wxe/drive_c"
    profile = drive / "Users/Default"
    office = profile / "odt"
    for folder in (drive, profile, office):
        check(folder.resolve() == folder, "unexpected link in private sysroot")
        folder.mkdir(parents=True, exist_ok=True)
        (folder / "odt.xml").write_text(CONFIG)
    commands = ["odt.exe", "setup.exe /configure odt.xml"]
    with (args.output / "stage.log").open("w") as log:
        def run(*cmd):
            subprocess.run(cmd, check=True, stdout=log, stderr=subprocess.STDOUT)

        if args.crypto_probe:
            probe = Path(__file__).with_name("build-pe-crypt.sh")
            run("bash", probe, office / "checkcrypt.exe")
            commands.insert(0, "checkcrypt.exe")
        if args.xml_probe:
            probe = Path(__file__).with_name("build-pe-xml.sh")
            run("bash", probe, office / "xml.exe")
            commands.insert(0, "xml.exe")

        shutil.copyfile(args.odt, office / "odt.exe")
        verify(office / "odt.exe", "odt")
        run("cabextract", "-F", "setup.exe", "-d", office, office / "odt.exe")
        verify(office / "setup.exe", "setup.exe")
        if args.setup64:
            shutil.copyfile(args.setup64, office / "setup64.exe")
            verify(office / "setup64.exe", "setup64")
            commands.append("setup64.exe")
        if args.i640:
            cab = work / "i640.cab"
            shutil.copyfile(args.i640, cab)
            verify(cab, "i640")
            run("cabextract", "-d", office / "c2r", cab)
            commands.extend(["c2r/officec2rclient.exe", "c2r/officeclicktorun.exe",
                             "c2r/integratedoffice.exe"])
        disk = work / "office.img"
        run(build / "buildsystem/mkimage", "--uefi", "--bootloader", build / "bootx64.efi",
            "--kernel", build / "kernel/x86_64-anyos/release/anyos_kernel.elf",
            "--output", disk, "--image-size", "4096", "--sysroot", root)
    return disk, commands


def process_result(output, timed_out):
    """Keep failures in workers visible even if the primary thread returned zero."""
    started = re.search(rb"wxe run: process \d+ exited with (\d+)", output)
    if not started and not timed_out:
        return None
    status = int(started[1]) if started else None
    result = "timeout after 60s" if timed_out else f"Windows exit {status}"
    missing = re.search(rb"WXE32: missing ([a-zA-Z0-9._!<>@-]{1,512})", output)
    exception = re.search(rb"WXE32: unhandled exception (0x[0-9a-fA-F]{8})", output)
    crash = re.search(rb"--- Thread Crash Report ---", output)
    failure = missing or exception or crash
    if missing:
        result += f"  missing {missing[1].decode('ascii')}"
    if exception:
        result += f"  unhandled {exception[1].decode('ascii')}"
    if crash:
        result += "  guest thread crashed"
    if (timed_out or status or failure) and not missing:
        # Optional probes can continue on another thread after an exception.
        # Only report the preceding lookup, without attributing causality.
        before = output[:failure.start()] if failure else output
        lookups = re.findall(rb"WXE32: unresolved (?:module |ordinal )?([a-zA-Z0-9._!@-]{1,144})", before)
        if lookups:
            result += f"  last preceding unresolved lookup {lookups[-1].decode('ascii')}"
    return result, not timed_out and status == 0 and not failure


def diagnose(guest, target):
    guest.enter("wxe run odt/" + target)
    timed_out = False
    try:
        output = guest.wait(guest.done.replace(b"code=0 ", rb"code=\d+ "), 60)
    except TimeoutError:
        # A modal prompt or worker wait must not prevent testing the
        # remaining executables. Never send input to a possible EULA.
        timed_out = True
        guest.screenshot("timeout")
        with guest.log.open("rb") as log:
            log.seek(guest.offset)
            output = log.read()
    time.sleep(.65)
    outcome = process_result(output, timed_out)
    if outcome is not None:
        result, success = outcome
        print(f"{target}  {result}", flush=True)
        return success
    check(re.search(rb"code=[1-9]\d* $", output), f"{target} missing PE result or launcher failure")
    if b"unsupported PE32 i386" in output:
        print(f"{target}  blocked by PE32 i386", flush=True)
    else:
        print(f"{target}  launch failed, see verify.log", flush=True)
    return False


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--odt", type=Path, required=True, help="Microsoft ODT 16.0.20527.20150")
    parser.add_argument("--setup64", type=Path, help="Office/Setup64.exe from 16.0.17928.20148")
    parser.add_argument("--i640", type=Path, help="Office/Data/16.0.17928.20148/i640.cab")
    parser.add_argument("--crypto-probe", action="store_true",
                        help="Check PE32 COM, registry, file versions and embedded signature metadata first")
    parser.add_argument("--xml-probe", action="store_true",
                        help="Check PE32 XMLDOM activation, local file loading and queries first")
    parser.add_argument("--output", type=Path, required=True, help="new directory for diagnostic logs")
    parser.add_argument("--build", type=Path, default=Path("build"))
    parser.add_argument("--qemu", default="qemu-system-x86_64")
    parser.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    args = parser.parse_args()
    args.output = args.output.resolve()
    check(not args.output.is_relative_to((args.build / "sysroot").resolve()),
          "keep the diagnostic output outside the distribution sysroot")
    args.output.mkdir(mode=0o700, parents=True)
    with tempfile.TemporaryDirectory(dir=args.output) as tmp:
        disk, commands = stage(args, Path(tmp))
        # Use a fresh snapshot for each executable. An exit can leave a
        # Click-to-Run child running or files in the virtual registry.
        results = []
        for target in commands:
            folder = args.output / Path(target.split()[0]).stem
            folder.mkdir(mode=0o700)
            run_args = argparse.Namespace(**vars(args))
            run_args.output = folder
            with boot(run_args, disk, online=False, fresh=True) as guest:
                guest.command("wxe setup")
                results.append(diagnose(guest, target))
    print("Installer diagnostics only. Word and Excel were not verified.")
    return 0 if all(results) else 1


if __name__ == "__main__":
    raise SystemExit(main())
