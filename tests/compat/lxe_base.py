#!/usr/bin/env python3
"""Check a preinstalled LXE image in a fresh, isolated anyOS snapshot."""
from pathlib import Path
import tempfile

from common_base import overlay
from linux_gui import boot, parser
from run import check


def main():
    cli = parser()
    args = cli.parse_args()
    args.output.mkdir(parents=True, exist_ok=True)
    if args.image:
        verify(args, args.image, "/dev/null")
        return
    with tempfile.TemporaryDirectory(dir=args.output) as folder:
        disk = Path(folder) / "test.qcow2"
        source = Path(folder) / "square.c"
        source.write_text(
            '#include <stdio.h>\n'
            'int square(int n) {return n*n;}\n'
            'int main(void) {printf("LXE square: %d\\n", square(7)); return 0;}\n'
        )
        overlay(args.build, disk, [(source, "/System/var/lxe/rootfs/opt/square.c")])
        verify(args, disk, "/opt/square.c")


def verify(args, disk, source):
    with boot(args, disk, fresh=True) as guest:
        def run(command):
            return guest.command("lxe run --user " + command)

        check(b"GNU bash" in run("/bin/bash --version"), "missing Bash")
        # Presence alone misses a launcher built under a non-default host
        # umask. The Linux guest needs access(X_OK) for its desktop helpers.
        run("/usr/bin/test -x /usr/local/bin/lxe-user")
        run("/usr/bin/test -s /etc/machine-id")
        run("/usr/bin/test -s /usr/bin/env")
        run("/usr/bin/test -s /etc/ssl/certs/ca-certificates.crt")
        root = "/usr/share/ca-certificates/mozilla/ISRG_Root_X1.crt"
        check(b": OK" in run(f"/usr/bin/openssl verify -no-CApath -no-CAstore {root}"),
              "OpenSSL could not load the default CA bundle")
        run("/usr/bin/apt --version")
        policy = run("/usr/bin/apt-cache policy gcc")
        check(b"Installed:" in policy and b"Installed: (none)" not in policy,
              "preinstalled GCC missing from dpkg status")
        run("/usr/bin/make --version")
        run("/usr/bin/gcc --version")
        guest.screenshot("tools")
        # A version banner alone misses access(X_OK) failures for cc1 and as.
        run(f"/usr/bin/gcc -x c -c -o /home/lxe-0/test.o {source}")
        run("/usr/bin/test -s /home/lxe-0/test.o")
        run("/usr/bin/readelf -h /home/lxe-0/test.o")
        if source == "/dev/null":
            # An existing image has no injected C source. Check the development
            # files directly and report this narrower scope in the summary.
            run("/usr/bin/test -s /usr/include/stdio.h")
            for name in ("Scrt1.o", "crti.o", "crtn.o", "libc.so", "libc_nonshared.a"):
                run(f"/usr/bin/test -s /usr/lib/x86_64-linux-gnu/{name}")
        else:
            check(b"square" in run("/usr/bin/nm /home/lxe-0/test.o"), "compiled symbol missing")
            # A relocatable object does not require the C startup files or libc.
            run("/usr/bin/gcc /home/lxe-0/test.o -o /home/lxe-0/square")
            check(b"LXE square: 49" in run("/home/lxe-0/square"), "linked C program failed")
        guest.screenshot("object")
    if source == "/dev/null":
        print("PASS offline LXE first launch, GCC object compilation and C development files (no link or execution test)")
    else:
        print("PASS offline LXE first launch, unprivileged C compilation, linking and execution")


if __name__ == "__main__":
    main()
