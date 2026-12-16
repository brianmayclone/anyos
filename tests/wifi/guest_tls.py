#!/usr/bin/env python3
"""Build a standalone EAP-TLS test and run fresh offline transcripts on anyOS."""
import argparse
import json
import os
from pathlib import Path
import shutil
import socket
import subprocess
import sys
import tempfile
import time

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
sys.path.insert(0, str(HERE.parent / "compat"))
from run import Guest


def build_binary(work, output, native):
    """Build separate, private Cargo projects outside the main workspace."""
    name = "tlstest" if native else "record"
    src = HERE / ("tls_guest.rs" if native else "record.rs")
    project = work / name
    project.mkdir()
    manifest = project / "Cargo.toml"
    manifest.write_text(
        f'[package]\nname="{name}"\nversion="0.1.0"\nedition="2021"\n[workspace]\n'
        f'[[bin]]\nname="{name}"\npath={json.dumps(str(src))}\n'
        '[profile.release]\npanic="abort"\n[dependencies]\n'
        'libwifi={path=' + json.dumps(str(REPO / 'libs/libwifi')) + ',features=["bearssl"]}\n'
        + ('anyos_std={path=' + json.dumps(str(REPO / 'libs/stdlib')) + '}\n'
           if native else 'zeroize="1.9"\n')
    )
    target = output / "private-target"
    env = dict(os.environ, ANYOS_VERSION=(REPO / "VERSION").read_text().strip(),
               WIFI_FIXTURE_SCRIPT=str(HERE / "fixtures.sh"))
    command = ["cargo", "build", "--release", "--offline", "--quiet", "-j2",
               "--manifest-path", manifest, "--target-dir", target]
    if native:
        env["RUSTFLAGS"] = "-C link-arg=-T" + str(REPO / "libs/stdlib/link.ld")
        command.extend(["--target", REPO / "x86_64-anyos-user.json",
                        "-Zbuild-std=core,alloc", "-Zbuild-std-features=compiler-builtins-mem"])
        target = target / "x86_64-anyos-user"
    with (output / (name + "-build.log")).open("w") as log:
        subprocess.run(command, cwd=REPO, env=env, stdout=log, stderr=log, check=True)
    return target / "release" / (name + (".elf" if native else ""))


def prepare(work, output, build):
    recorder = build_binary(work, output, False)
    program = build_binary(work, output, True)
    root = work / "sysroot"
    shutil.copytree(build / "sysroot", root, symlinks=True)
    fixtures = root / "System/etc/tlsfixture"
    fixtures.mkdir(mode=0o700)
    subprocess.run([recorder, fixtures], check=True)
    (fixtures / "time").write_bytes(int(time.time()).to_bytes(8, "big"))
    subprocess.run([build / "buildsystem/anyelf", "bin", program,
                    root / "System/bin/tlstest"], check=True)
    disk = work / "private.img"
    with (output / "mkimage.log").open("w") as log:
        subprocess.run([build / "buildsystem/mkimage", "--uefi", "--bootloader",
                        build / "bootx64.efi", "--kernel",
                        build / "kernel/x86_64-anyos/release/anyos_kernel.elf",
                        "--output", disk, "--image-size", "4096", "--sysroot", root],
                       stdout=log, stderr=log, check=True)
    shutil.rmtree(root)
    return disk


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--qemu", help="explicit KVM-capable QEMU binary or wrapper")
    parser.add_argument("--tcg", action="store_true", help="force software CPU emulation")
    parser.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    parser.add_argument("--build", type=Path, default=REPO / "build")
    parser.add_argument("--output", type=Path, default=REPO / "build/diagnose/eaptls/guest")
    args = parser.parse_args()
    output = args.output.resolve()
    output.mkdir(parents=True, exist_ok=True)
    log = output / "serial.log"
    log.unlink(missing_ok=True)
    os.umask(0o077)
    with tempfile.TemporaryDirectory(prefix="anyos-eaptls-", dir=output) as temp:
        disk = prepare(Path(temp), output, args.build.resolve())
        with tempfile.TemporaryDirectory() as monitor_dir, socket.socket(socket.AF_UNIX) as sock:
            monitor = str(Path(monitor_dir) / "qemu")
            tcg = args.tcg or (not args.qemu and not os.access("/dev/kvm", os.R_OK | os.W_OK))
            cpu = ["-accel", "tcg", "-cpu", "max"] if tcg else ["-enable-kvm", "-cpu", "host"]
            cmd = [args.qemu or "qemu-system-x86_64", *cpu, "-smp", "2" if tcg else "4", "-m", "2048",
                   "-display", "none", "-vga", "std", "-no-reboot", "-nic", "none",
                   "-drive", f"if=pflash,readonly=on,format=raw,file={args.ovmf}",
                   "-drive", f"if=none,id=os,format=raw,snapshot=on,file={disk}",
                   "-device", "ahci,id=ahci0", "-device", "ide-hd,drive=os,bus=ahci0.0",
                   "-serial", f"file:{log}", "-monitor", f"unix:{monitor},server=on,wait=off"]
            with subprocess.Popen(cmd) as proc:
                try:
                    sock.settimeout(8)
                    for _ in range(100):
                        if proc.poll() is not None:
                            raise RuntimeError(f"QEMU exited during boot with {proc.returncode}")
                        try:
                            sock.connect(monitor)
                            break
                        except (FileNotFoundError, ConnectionRefusedError):
                            time.sleep(.1)
                    else:
                        raise TimeoutError("QEMU monitor did not become ready")
                    guest = Guest(proc, sock, log, tcg)
                    guest.login(False)
                    out = guest.command("tlstest", 60 if tcg else 15)
                    guest.screenshot("eap-tls")
                    for marker in (b"TLS12 ClientHello", b"EAP-TLS fragmentation and CertificateVerify",
                                   b"EAP-Success PMK", b"RFC5216 MSK", b"reject DNS", b"reject CA",
                                   b"reject expiry", b"reject corrupt Finished", b"reject server-only TLS"):
                        if b"PASS " + marker not in out:
                            raise RuntimeError(f"missing {marker!r} in {log}")
                    if b"GUEST_EAP_TLS_OK" not in out:
                        raise RuntimeError(f"incomplete guest run in {log}")
                    print("GUEST_EAP_TLS_OK")
                finally:
                    proc.terminate()
                    proc.wait(timeout=10)


if __name__ == "__main__":
    main()
