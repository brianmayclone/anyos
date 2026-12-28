"""Install three native UART modules and exchange binary packets on seven ports."""
from contextlib import ExitStack
from hashlib import sha256
from pathlib import Path
import shlex
import socket
import subprocess
import tempfile

from updates import ROOT, boot, build_probe, overlay, pack, parser, test_sign


def main():
    cli = parser()
    cli.add_argument("--version", required=True)
    cli.add_argument("--updater", type=Path, default=ROOT / "build/sysroot/System/bin/sysupdate")
    cli.add_argument("--release-image", type=Path, help="stock raw UEFI release image, tested in a private overlay")
    cli.add_argument("--live-kernel", type=Path, help="inject a test kernel and updater and require activation before reboot")
    mode = cli.add_mutually_exclusive_group()
    mode.add_argument("--folder", action="store_true", help="test local approval, activation and duplicate rejection")
    mode.add_argument("--preflight", action="store_true", help="preinstall packages only on the private overlay")
    mode.add_argument("--signed-catalog", type=Path, help="local production assets verified by the stock guest")
    mode.add_argument("--published", action="store_true", help="download via the guest's published release URL")
    args = cli.parse_args()
    base = (ROOT / "build/common-base/current").resolve(strict=True)
    print("Baseline", base.name)
    out = args.output = args.output.resolve()
    out.mkdir(parents=True, exist_ok=True)
    disk = out / "driver.qcow2"
    tool = build_probe(out, base / "buildsystem/anyelf", Path(__file__).with_suffix(".rs"), "uartcheck",
                       ["libdevices"])
    build = out / "build"
    subprocess.run(["bash", ROOT / "drivers/serial/pci16550/build.sh", build, "local" if args.folder else args.version], check=True)
    pkg = out / "test-catalog"
    pack(args.version, pkg, sorted(build.glob("PCI16550-*.ddv")))
    index = (pkg / "anyos-x86_64.drivers").read_text().splitlines()[2:]
    assert [line.split()[0] for line in index] == ["1b360002", "1b360003", "1b360004"]
    files = [(tool, "/System/bin/uartcheck")]
    if args.folder:
        if not args.live_kernel:
            cli.error("--folder requires --live-kernel")
        approvals = []
        for module in sorted(build.glob("PCI16550-*.ddv")):
            files.extend((f, f"/{module.name}/{f.name}") for f in module.iterdir())
            approvals.append("".join(sha256((module / f).read_bytes()).hexdigest()
                                     for f in ("Info.conf", "driver.kdrv")))
        approved = out / "approved.sha256"
        approved.write_text("\n".join(approvals) + "\n")
        files.append((approved, "/System/Drivers/approved.sha256"))
    elif args.preflight:
        for entry in index:
            pci = entry.split()[0]
            module = build / f"PCI16550-1b36-{pci[4:]}.ddv"
            path = f"/System/Drivers/system/managed-1b36-{pci[4:]}.ddv"
            files += [(f, f"{path}/{f.name}") for f in module.iterdir()]
    elif args.signed_catalog:
        for f in pkg.iterdir():
            assert f.read_bytes() == (args.signed_catalog / f.name).read_bytes()
        pkg = args.signed_catalog
    elif not args.published:
        if args.release_image:
            cli.error("Use --preflight, --signed-catalog or --published with an unmodified release")
        test_sign(args.updater, out, (pkg,))
        files.append((out / "updater", "/System/bin/sysupdate"))
    if not (args.published or args.preflight or args.folder):
        files += [(f, "/pkg/" + f.name) for f in pkg.iterdir()]
    if args.live_kernel:
        if args.release_image or not (args.signed_catalog or args.published or args.folder):
            cli.error("--live-kernel requires the shared baseline and a production catalog")
        files.extend([(args.live_kernel.resolve(), "/System/kernel.bin"),
                      (args.updater.resolve(), "/System/bin/sysupdate")])
    if args.release_image:
        from overlay_files import inject
        raw = args.release_image.resolve(strict=True)
        if disk.exists() or disk.is_symlink():
            raise FileExistsError(disk)
        subprocess.run(["qemu-img", "create", "-q", "-f", "qcow2", "-F", "raw", "-b", raw, disk], check=True)
        inject(raw, disk, files)
        print("Release under test", raw.name)
    else:
        overlay(base, disk, files)
        if args.live_kernel:
            from overlay_files import inject_esp_kernel
            inject_esp_kernel(base / "anyos-uefi.img", disk, args.live_kernel.resolve())
    args.persistent_overlay = True
    args.qemu = out / "qemu"
    with tempfile.TemporaryDirectory() as tmp:
        sockets = [Path(tmp) / str(i) for i in range(7)]
        extra = []
        for i, path in enumerate(sockets):
            extra += ["-chardev", f"socket,id=uart{i},path={path},server=on,wait=off"]
        for n in (1, 2, 4):
            device = "pci-serial" if n == 1 else f"pci-serial-{n}x"
            for p in range(n):
                suffix = "" if n == 1 else str(p + 1)
                device += f",chardev{suffix}=uart{n-1+p}"
            extra += ["-device", device]
        args.qemu.write_text('#!/bin/sh\nexec qemu-system-x86_64 "$@" ' + shlex.join(extra) + '\n')
        args.qemu.chmod(0o700)
        if args.folder:
            # Keep per-user login selection out of the installation overlay.
            args.persistent_overlay = False
            with boot(args, disk, fresh=True, online=False, standard_user=True) as guest:
                guest.open_terminal()
                assert b"PCI_RESTRICTED_OK" in guest.command("uartcheck restricted", timeout=60)
            (out / "verify.log").rename(out / "restricted.log")
            args.persistent_overlay = True
        if not args.preflight:
            source = "" if args.published else "-local /pkg"
            with boot(args, disk, fresh=True, online=args.published) as guest:
                if args.folder:
                    assert b"PCI_FOLDER_OK" in guest.command("uartcheck folder", timeout=60)
                for entry in ([] if args.folder else index):
                    pci, pin, size, _ = entry.split()
                    found = guest.command(f"sysupdate driver-check{source} {pci}", timeout=90)
                    assert f"DRIVER AVAILABLE {pin} {size}".encode() in found
                    result = guest.command(f"sysupdate driver-install{source} {pci} {pin}", timeout=90)
                    assert (b"DRIVER ACTIVE" if args.live_kernel else b"DRIVER INSTALLED") in result
                    print("PASS install", pci, flush=True)
                if args.live_kernel:
                    verify_ports(guest, sockets, "live")
            (out / "verify.log").rename(out / "install.log")
        with boot(args, disk, fresh=True, online=False) as guest:
            verify_ports(guest, sockets, "after boot")


def verify_ports(guest, sockets, phase):
    with ExitStack() as stack:
        peers = []
        for i, path in enumerate(sockets):
            peer = stack.enter_context(socket.socket(socket.AF_UNIX))
            peer.settimeout(4)
            peer.connect(str(path))
            peer.sendall(bytes([0, i, 255, 33, 63]))
            peers.append(peer)
        result = guest.command("uartcheck", timeout=60)
        assert b"PCI_UART_OK" in result
        for i, peer in enumerate(peers):
            assert peer.recv(5, socket.MSG_WAITALL) == bytes([79, 75, 255, 0, i])
            print("PASS full duplex", phase, i, flush=True)


if __name__ == "__main__":
    main()
