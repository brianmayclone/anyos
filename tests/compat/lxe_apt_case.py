"""Install a cached LXE package with files that differ only in letter case."""
from pathlib import Path
import subprocess

from common_base import ROOT, overlay
from linux_gui import boot, parser
from overlay_files import inject_esp_kernel
from signed_index import CACHE as cache, entry, sign


def main():
    args = parser().parse_args()
    out = args.output = args.output.resolve()
    out.mkdir(parents=True)
    base = (ROOT / "current").resolve(strict=True)
    root = "/System/var/lxe/rootfs"
    binary = (args.build / "sysroot/System/bin/lxe").resolve(strict=True)
    contents = out / "fixture"
    (contents / "DEBIAN").mkdir(parents=True)
    control = ("Package: caseprobe\nVersion: 1\nArchitecture: all\n"
               "Maintainer: Test <test@example.invalid>\nDescription: case fixture\n"
               "Installed-Size: 8\n")
    (contents / "DEBIAN/control").write_text(control)
    (contents / "opt").mkdir()
    (contents / "opt/early").write_text("new payload")
    target = "usr/share/caseprobe/include"
    (contents / target).mkdir(parents=True)
    (contents / target / "Xpaint.h").write_bytes(b"A" * 623)
    (contents / target / "xpaint.h").write_bytes(b"B" * 4490)
    # Files of coreutils with the same names in other letters stay as they are.
    (contents / "usr/bin").mkdir(parents=True)
    (contents / "usr/bin/HEAD").symlink_to("true")
    (contents / "usr/bin/SORT").write_text("other sort\n")
    archive = out / "caseprobe.deb"
    subprocess.run(["dpkg-deb", "--root-owner-group", "-Zxz", "--build", contents, archive], check=True)
    newer = out / "caseprobe2.deb"
    (contents / "DEBIAN/control").write_text(control.replace("Version: 1", "Version: 2"))
    (contents / "usr/bin/HEAD").unlink()
    (contents / "usr/bin/HEAD").symlink_to("false")
    (contents / "usr/bin/SORT").write_text("newer sort\n")
    subprocess.run(["dpkg-deb", "--root-owner-group", "-Zxz", "--build", contents, newer], check=True)
    data = archive.read_bytes()
    program, index = sign(out, binary, entry(control, "caseprobe", data))
    disk = out / "test.qcow2"
    probe = out / "linux_case_names"
    subprocess.run(["cc", "-static", "-O2", Path(__file__).with_name("linux_case_names.c"),
                    "-o", probe], check=True)
    files = [(program, "/System/bin/lxe"), *index, (probe, root + "/opt/linux_case_names"),
             (archive, cache + "/caseprobe_1_caseprobe.deb"), (newer, cache + "/caseprobe_2_caseprobe.deb")]
    if args.kernel:
        files.append((args.kernel.resolve(strict=True), "/System/kernel.bin"))
    overlay(base, disk, files)
    if args.kernel:
        inject_esp_kernel((base / "anyos-uefi.img").resolve(), disk, args.kernel.resolve())
    with boot(args, disk, fresh=True, online=False) as guest:
        install = "lxe apt install -y caseprobe"
        for _ in range(2):  # again over the files of the first time
            guest.command(install)
            install = f"lxe pkg install {cache}/caseprobe_1_caseprobe.deb"
            assert b"PASS" in guest.command(f"lxe run /opt/linux_case_names /{target}")
            for name in ("head", "sort"):
                answer = guest.command(f"lxe run /usr/bin/{name} --version")
                assert f"{name} (GNU coreutils)".encode() in answer, answer
            assert b"-> true" in guest.command("lxe run /usr/bin/ls -l /usr/bin/HEAD")
            assert b"other sort" in guest.command("lxe run /usr/bin/cat /usr/bin/SORT")
        assert b"/include" in guest.command(f"/System/bin/cat {root}/var/lib/lxe/case-names")
        # A newer version replaces only its own files.
        guest.command(f"lxe pkg install {cache}/caseprobe_2_caseprobe.deb")
        assert b"newer sort" in guest.command("lxe run /usr/bin/cat /usr/bin/SORT")
        assert b"-> false" in guest.command("lxe run /usr/bin/ls -l /usr/bin/HEAD")
        guest.command("lxe apt remove -y caseprobe")
        listing = guest.command("lxe run /usr/bin/ls /usr/bin").replace(b"\r", b"").split()
        assert b"HEAD" not in listing and b"SORT" not in listing
        for name in ("head", "sort"):
            answer = guest.command(f"lxe run /usr/bin/{name} --version")
            assert f"{name} (GNU coreutils)".encode() in answer, answer
        print("PASS files that differ in letter case")


if __name__ == "__main__":
    main()
