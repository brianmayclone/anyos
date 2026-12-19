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
    "msroot2011": "847df6a78497943f27fc72eb93f9a637320a02b561d0a91b09e87a7807ed7c61",
    "msroot2010": "df545bf919a2439c36983b54cdfc903dfa4f37d3996d8d84b4c31eec6f3c163e",
    "odt": "28bc762075c758b5ef841fe94487565168deeed59f78ded5d5dfdfb08a9e827a",
    "setup.exe": "daea2a1c2beef16e88dded58916b9c4d816ff247e76ee5ebb41c3810fee16be1",
    "dvd": "904975153a6b622162103b4793b1de0d1cc4ec9507e783e6b6025e7658be7b20",
    "setup32": "0d3430a02a560459ad5c0d02fe0872d4f794b6247537da4274f3c13f48c764e9",
    "setup64": "2ec4b58e3dc672cab15f7222e3098594db305562ec50e1385c73faaf439858b1",
    "v32": "ac9a7979451678f35f0ac04a29fa78aca189fa4a9d2dee615bafae930153cf5b",
    "v64": "1077e6a67ca29ca7b38e888480bbca9c4835240cc2bbd881a4e8d8cc97042d54",
    "i320": "f6fec1d4df65055bca7bb36b0743eefa6cefb1b98878b21888a7cf4a0def097d",
    "inspector": "b7fa6bfcb0b15d4ed424ce7332357b6bf40dcc7b8817d04c3a64f3b4f695fa07",
    "i640": "0299bac30e3d9e959339e8e847842cdd073f4a7eccecc2d9599844601655c490",
}
RETAIL_LAUNCH = "setup.exe /autorun"
CATALOG_CRLS = {
    "MicRooCerAut2011_2011_03_22.crl": "root2011.crl",
    "MicCodSigPCA2011_2011-07-08.crl": "codesign2011.crl",
}
TRUST_CRLS = {
    "MicRooCerAut_2010-06-23.crl": "root.crl",
    "MicCodSigPCA_2010-07-06.crl": "codesign.crl",
    "Microsoft Time-Stamp PCA 2010(1).crl": "timestamp.crl",
}
RETAIL_FILES = {
    "Setup.exe": "dvd",
    "Office/Setup32.exe": "setup32",
    "Office/Setup64.exe": "setup64",
    "Office/Data/v32.cab": "v32",
    "Office/Data/v64.cab": "v64",
    "Office/Data/16.0.17928.20148/i320.cab": "i320",
    "Office/Data/16.0.17928.20148/i640.cab": "i640",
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


def stage_payload(source, office, *, only=None, german=False):
    """Stage only the files pinned for the selected x64 release."""
    manifest = Path(__file__).with_name("office_x64_de.sha256" if german else "office_x64.sha256")
    version = "16.0.18025.20140" if german else "16.0.17928.20148"
    for line in manifest.read_text(encoding="ascii").splitlines():
        expected, relative = line.split("  ")
        check(re.fullmatch(rf"Office/Data/(?:{re.escape(version)}/)?[A-Za-z0-9][A-Za-z0-9._-]*",
                           relative), "invalid Office media path")
        if only is not None and relative != only:
            continue
        src, dst = source / relative, office / relative
        check(src.is_file() and src.resolve().is_relative_to(source.resolve()),
              f"missing or external media file {relative}")
        check(dst.resolve() == dst and not dst.exists(), "unexpected Office payload destination")
        dst.parent.mkdir(parents=True, exist_ok=True)
        digest = hashlib.sha256()
        with src.open("rb") as f, dst.open("xb") as out:
            for chunk in iter(lambda: f.read(1024 * 1024), b""):
                digest.update(chunk)
                out.write(chunk)
        check(digest.hexdigest() == expected, f"unexpected x64 media SHA-256 for {relative}")
        if only is not None:
            return
    check(only is None, "missing Office probe file in x64 media manifest")
    if german:
        data = office / "Office/Data"
        with (data / f"v64_{version}.cab").open("rb") as src, (data / "v64.cab").open("xb") as dst:
            shutil.copyfileobj(src, dst)


def trust_crls(directory, sources=TRUST_CRLS):
    # Expiring revocation data cannot be hash-pinned. The verifier checks
    # the current signed list for each CA against the pinned root.
    for source, target in sources.items():
        path = directory / source
        check(path.is_file(), f"missing {source}")
        with path.open("rb") as stream:
            data = stream.read(1024 * 1024 + 1)
        check(0 < len(data) <= 1024 * 1024, f"invalid {source} size")
        yield target, data


def stage_retail(source, profile, *, cabinets_only=False):
    # Preserve the relative layout used by the root launcher. Only copy
    # the bootstrap files listed here, never a full mounted volume.
    for relative, kind in RETAIL_FILES.items():
        # Do not let the retail launcher collide with the separate ODT
        # setup.exe on a case-insensitive guest volume.
        if cabinets_only and not relative.endswith(".cab"):
            continue
        target = profile / relative
        check(target.resolve() == target and not target.exists(), "unexpected retail destination")
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(source / relative, target)
        verify(target, kind)


def stage(args, work):
    build = args.build.resolve()
    root = work / "root"
    shared = (build / "manifest.json").is_file() and (build / "anyos-uefi.img").is_file()
    if not shared:
        shutil.copytree(build / "sysroot", root, symlinks=True)
    # Launch from the WXE profile so the PE sees a round-trippable DOS
    # module name. A native /System/bin path has no backslash component.
    drive = root / "System/var/wxe/drive_c"
    profile = drive / "Users/Default"
    office = profile / "odt"
    german = getattr(args, "odt_de_root", None)
    payload = bool(german) or getattr(args, "odt_payload", False)
    config = CONFIG
    if getattr(args, "odt_local", False):
        config = CONFIG.replace(
            '<Add ', r'<Add SourcePath="C:\Users\Default\odt" Version="16.0.17928.20148" AllowCdnFallback="FALSE" ')
    if german:
        config = config.replace('ID="en-us"', 'ID="de-de"').replace("16.0.17928.20148", "16.0.18025.20140")
    for folder in (drive, profile, office):
        check(folder.resolve() == folder, "unexpected link in private sysroot")
        folder.mkdir(parents=True, exist_ok=True)
        (folder / "odt.xml").write_text(config)
    commands = []
    with (args.output / "stage.log").open("w") as log:
        def run(*cmd):
            subprocess.run(cmd, check=True, stdout=log, stderr=subprocess.STDOUT)

        if args.crypto_probe:
            probe = Path(__file__).with_name("build-pe-crypt.sh")
            run("bash", probe, office / "checkcrypt.exe", office / "checkcrypt64.exe")
            commands[:0] = ["checkcrypt.exe", "checkcrypt64.exe"]
        if args.xml_probe:
            probe = Path(__file__).with_name("build-pe-xml.sh")
            run("bash", probe, office / "xml.exe", office / "xml64.exe")
            commands[:0] = ["xml.exe", "xml64.exe"]
        if args.msaa_probe:
            probe = Path(__file__).with_name("build-pe-msaa.sh")
            run("bash", probe, office / "msaa.exe", office / "msaa64.exe")
            commands[:0] = ["msaa.exe", "msaa64.exe"]

        if args.odt:
            shutil.copyfile(args.odt, office / "odt.exe")
            verify(office / "odt.exe", "odt")
            run("cabextract", "-F", "setup.exe", "-d", office, office / "odt.exe")
            verify(office / "setup.exe", "setup.exe")
            commands.extend(["odt.exe", "setup.exe /configure odt.xml"])
        if args.retail_root:
            stage_retail(args.retail_root, profile)
            # Test catalog metadata without copying gigabytes of stream data.
            if args.crypto_probe and not payload:
                for name in ("stream.x64.x-none.dat.cat", "i640.cab.cat"):
                    catalog = "Office/Data/16.0.17928.20148/" + name
                    if (args.retail_root / catalog).exists():
                        stage_payload(args.retail_root, office, only=catalog)
        if args.retail_root or german:
            if getattr(args, "trust_root", None):
                # Private guest only. Never change host or system trust.
                folder = drive / "Windows" / "WXETrust"
                check(folder.resolve() == folder, "unexpected link in trust material path")
                folder.mkdir(parents=True, exist_ok=False)
                root_cert = folder / "msroot2010.crt"
                shutil.copyfile(args.trust_root, root_cert)
                verify(root_cert, "msroot2010")
                if getattr(args, "trust_crls", None):
                    for target, data in trust_crls(args.trust_crls):
                        (folder / target).write_bytes(data)
                if getattr(args, "catalog_root", None):
                    cert = folder / "msroot2011.crt"
                    shutil.copyfile(args.catalog_root, cert)
                    verify(cert, "msroot2011")
                    for target, data in trust_crls(args.trust_crls, CATALOG_CRLS):
                        (folder / target).write_bytes(data)
        if german:
            stage_payload(german, office, german=True)
            verify(office / "setup.exe", "setup.exe")
        if args.retail_root:
            if getattr(args, "odt_local", False):
                stage_retail(args.retail_root, office, cabinets_only=True)
                if payload:
                    stage_payload(args.retail_root, office)
                verify(office / "setup.exe", "setup.exe")
            if getattr(args, "cabinet_probe", False):
                run(Path(__file__).with_name("build-pe-office-cab.sh"), office / "checkcab.exe")
                commands.insert(0, "checkcab.exe")
            if args.inspector_probe:
                # This is a separate dependency probe. The stock medium
                # keeps the managed helper inside the installation cabinet.
                name = "InspectorOfficeGadget.exe"
                cabinet = next(profile / file for file, kind in RETAIL_FILES.items() if kind == "i320")
                run("cabextract", "-F", name, "-d", office, cabinet)
                verify(office / name, "inspector")
                commands.append("inspectorofficegadget.exe isinstalled --displayname microsoft.office.desktop")
            commands.append(RETAIL_LAUNCH)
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
        if shared:
            from common_base import DISK, overlay
            check(not payload or (build / DISK).stat().st_size >= 12288 << 20,
                  "full Office media requires a shared base of at least 12 GiB")
            disk = work / "office.qcow2"
            overlay(build, disk, [(drive, "/System/var/wxe/drive_c")])
            return disk, commands
        disk = work / "office.img"
        run(build / "buildsystem/mkimage", "--uefi", "--bootloader", build / "bootx64.efi",
            "--kernel", build / "kernel/x86_64-anyos/release/anyos_kernel.elf",
            "--output", disk, "--image-size", "12288" if payload else "4096", "--sysroot", root)
    return disk, commands


def click_to_run_workers(output):
    for child in re.finditer(rb"wxe spawn: '[^'\r\n]*/OfficeClickToRun\.exe' -> T(\d+) \(pe32\+", output, re.I):
        pattern = rb"lxe exit: tid=" + child[1] + rb" parent=\d+ code=(\d+)\b"
        child_log = output[child.end():]
        ended = re.search(pattern, child_log)
        fault = re.search(rb"--- Thread Crash Report ---[^\n]*\n[^\n]*\bTID:\s*" + child[1] + rb"\b", child_log)
        yield pattern, ended, fault


def installer_timeout(target, payload, override):
    if override is not None:
        return override
    if payload and target == "setup.exe /configure odt.xml":
        return 1800
    return 60


def process_result(output, timed_out, timeout=60):
    """Keep failures in workers visible even if the primary thread returned zero."""
    started = re.search(rb"wxe run: process \d+ exited with (\d+)", output)
    if not started and not timed_out:
        return None
    status = int(started[1]) if started else None
    result = f"timeout after {timeout}s" if timed_out else f"Windows exit {status}"
    missing = re.search(rb"WXE32: missing ([a-zA-Z0-9._!<>@-]{1,512})", output)
    # Keep a separate diagnostic for each worker failure. A later optional
    # lookup must never be attached to a previous delay-load exception.
    events = re.compile(
        rb"WXE32: unresolved (?:module |ordinal )?(?P<lookup>[a-zA-Z0-9._!@-]{1,144})"
        rb"|WXE(?P<bits>32|64): unhandled exception (?P<exception>0x[0-9a-fA-F]{8})"
        rb"(?: delay import (?P<delay>[a-zA-Z0-9._?@$-]{1,100}"
        rb"(?:!(?:[a-zA-Z0-9._?@$-]{1,100}|#[0-9]{1,5}))?)(?=\r?\n|$))?"
        rb"(?: C\+\+ stage (?P<stage>catch-boundary|cleanup|dispatch|handler|orphan-rethrow|"
        rb"recursion|stack-end|terminate|unwind)(?: C\+\+ type (?P<type>[a-zA-Z0-9._?@$-]{1,100}))?"
        rb"(?=\r?\n|$))?"
        rb"|(?P<crash>--- Thread Crash Report ---)"
        rb"|(?P<abort>WXE32: abort(?:\r?\n|$))")
    failure = bool(missing)
    if missing:
        result += f"  missing {missing[1].decode('ascii')}"
    lookup = None
    for event in events.finditer(output):
        if event["lookup"]:
            lookup = event["lookup"].decode("ascii")
            continue
        failure = True
        if event["exception"]:
            arch = "PE32+ " if event["bits"] == b"64" else ""
            result += f"  {arch}unhandled {event['exception'].decode('ascii')}"
            if event["bits"] == b"64" and event["delay"]:
                result += f"  delay import {event['delay'].decode('ascii')}"
            if (event["bits"] == b"64" and event["stage"] and
                    event["exception"].lower() == b"0xe06d7363"):
                result += f"  C++ stage {event['stage'].decode('ascii')}"
                if event["type"]:
                    result += f"  type {event['type'].decode('ascii')}"
        elif event["crash"]:
            result += "  guest thread crashed"
        else:
            result += "  CRT abort"
        if lookup and (event["bits"] == b"32" or event["abort"]):
            result += f"  last preceding unresolved lookup {lookup}"
        lookup = None
    if lookup and (timed_out or status) and not failure:
        result += f"  last preceding unresolved lookup {lookup}"
    success = not timed_out and status == 0 and not failure
    # A launcher can exit cleanly while its real bootstrap fails. Match
    # only children observed in this run and require the complete TID.
    for _, ended, fault in click_to_run_workers(output):
        if fault and (not ended or fault.start() < ended.start()):
            result += "  OfficeClickToRun.exe main thread crashed"
            success = False
        elif ended:
            code = int(ended[1])
            result += f"  OfficeClickToRun.exe exit {code:#x}"
            success = success and code == 0
        else:
            result += "  OfficeClickToRun.exe started, result pending"
            success = False
    return result, success


def retail_child(output):
    child = re.search(rb"(?i)wxe spawn: '[^'\r\n]*/office/setup(32|64)\.exe' -> T(\d+) ", output)
    if child is None:
        return None
    return child[1], rb"lxe exit: tid=" + child[2] + rb" parent=\d+ code=(\d+) "


def diagnose(guest, target, timeout=60):
    guest.enter("wxe run " + (target if target == RETAIL_LAUNCH else "odt/" + target))
    timed_out = False
    begin = guest.offset
    deadline = time.monotonic() + timeout
    try:
        output = guest.wait(guest.done.replace(b"code=0 ", rb"code=\d+ "), timeout)
        if target == RETAIL_LAUNCH:
            # ShellExecuteEx can release the child and return immediately.
            # A zero exit from the DVD launcher alone proves no installation.
            child = retail_child(output)
            if child and not re.search(child[1], output):
                output += guest.wait(child[1], max(0, deadline - time.monotonic()))
        # A detached deployment may continue after the setup launcher exits.
        # Recheck the entire run after each wait: workers can spawn more workers
        # and finish out of order. Never reset the original time budget.
        if target == "setup.exe /configure odt.xml":
            while True:
                workers = list(click_to_run_workers(output))
                if any(fault for _, _, fault in workers):
                    break
                pending = next((pattern for pattern, ended, _ in workers if not ended), None)
                if pending is None:
                    break
                output += guest.wait(pending + rb"\s", max(0, deadline - time.monotonic()))
    except TimeoutError:
        # A modal prompt or worker wait must not prevent testing the
        # remaining executables. Never send input to a possible EULA.
        timed_out = True
        guest.screenshot("timeout")
        with guest.log.open("rb") as log:
            log.seek(begin)
            output = log.read()
    time.sleep(.65)
    outcome = process_result(output, timed_out, timeout)
    if outcome is not None:
        result, success = outcome
        if target == RETAIL_LAUNCH:
            child = retail_child(output)
            if not child:
                result += "  no retail child observed"
                success = False
            else:
                bits, pattern = child
                status = re.search(pattern, output)
                result += f"  Setup{bits.decode()}.exe exit {int(status[1]) if status else 'unknown'}"
                success = success and status is not None and int(status[1]) == 0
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
    parser.add_argument("--installer-timeout", type=int,
                        help="override seconds per invocation (1800 for full ODT deployment, 60 otherwise)")
    parser.add_argument("--odt", type=Path, help="Microsoft ODT 16.0.20527.20150")
    parser.add_argument("--odt-de-root", type=Path,
                        help="Root containing pinned Office/Data x64 de-DE 16.0.18025.20140 files")
    parser.add_argument("--retail-root", type=Path, help="Root of mounted en-US retail 16.0.17928.20148 media")
    parser.add_argument("--cabinet-probe", action="store_true",
                        help="Check all four pinned retail cabinets through the PE32 FDI API")
    parser.add_argument("--odt-local", action="store_true",
                        help="Stage the local retail cabinets beside the extracted deployment tool")
    parser.add_argument("--odt-payload", action="store_true",
                        help="Include pinned x64 retail streams and catalogs in the local ODT source")
    parser.add_argument("--inspector-probe", action="store_true",
                        help="Also test the managed desktop package inspector from the retail cabinet")
    parser.add_argument("--setup64", type=Path, help="Office/Setup64.exe from 16.0.17928.20148")
    parser.add_argument("--i640", type=Path, help="Office/Data/16.0.17928.20148/i640.cab")
    parser.add_argument("--crypto-probe", action="store_true",
                        help="Check PE32 COM, registry and file versions, and both PE signature and chain APIs first")
    parser.add_argument("--trust-root", type=Path,
                        help="Provision pinned Microsoft Root CA 2010 DER in the private retail guest")
    parser.add_argument("--catalog-root", type=Path,
                        help="Also stage pinned Microsoft Root CA 2011 with CRLs " + ", ".join(CATALOG_CRLS))
    parser.add_argument("--trust-crls", type=Path,
                        help="Directory with current signed DER lists: " + ", ".join(TRUST_CRLS))
    parser.add_argument("--msaa-probe", action="store_true",
                        help="Check PE32 and PE32+ MSAA annotation and window identity, optionally without Office media")
    parser.add_argument("--xml-probe", action="store_true",
                        help="Check PE32 and PE32+ XMLDOM activation, local file loading and queries")
    parser.add_argument("--output", type=Path, required=True, help="new directory for diagnostic logs")
    parser.add_argument("--build", type=Path, default=Path("build"))
    parser.add_argument("--qemu", default="qemu-system-x86_64")
    parser.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    args = parser.parse_args()
    if args.installer_timeout is not None and args.installer_timeout < 1:
        parser.error("--installer-timeout must be positive")
    if not (args.odt or args.retail_root or args.msaa_probe or args.xml_probe):
        parser.error("provide --odt, --retail-root, --msaa-probe or --xml-probe")
    if args.cabinet_probe and not args.retail_root:
        parser.error("--cabinet-probe requires --retail-root")
    if args.odt_de_root:
        if not args.odt or args.retail_root or args.odt_payload:
            parser.error("--odt-de-root requires --odt and a separate run from the retail medium")
        args.odt_local = True
    if args.trust_root and not (args.retail_root or args.odt_de_root):
        parser.error("--trust-root requires --retail-root or --odt-de-root")
    if args.catalog_root and not args.trust_crls:
        parser.error("--catalog-root requires --trust-crls")
    if args.trust_crls and not args.trust_root:
        parser.error("--trust-crls requires --trust-root")
    if args.odt_payload:
        args.odt_local = True
    if args.odt_local and not (args.odt and (args.retail_root or args.odt_de_root)):
        parser.error("--odt-local requires --odt and --retail-root")
    if args.inspector_probe and not args.retail_root:
        parser.error("--inspector-probe requires --retail-root")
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
            folder = args.output / ("retail" if target == RETAIL_LAUNCH else Path(target.split()[0]).stem)
            folder.mkdir(mode=0o700)
            run_args = argparse.Namespace(**vars(args))
            run_args.output = folder
            with boot(run_args, disk, online=False, fresh=True) as guest:
                guest.command("wxe setup")
                budget = installer_timeout(target, args.odt_payload or args.odt_de_root, args.installer_timeout)
                results.append(diagnose(guest, target, budget))
    print("Installer diagnostics only. Word and Excel were not verified.")
    return 0 if all(results) else 1


if __name__ == "__main__":
    raise SystemExit(main())
