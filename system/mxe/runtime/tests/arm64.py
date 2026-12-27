"""Run an ARM64 mxe-host on self-contained Mach-O fixtures under Linux."""
import argparse
import os
import subprocess
import tempfile
from pathlib import Path
from struct import pack

ARM64 = 0x0100000C
INTEL = 0x01000007
PAGE = 16384


def thin(cpu):
    header = pack("<8I", 0xFEEDFACF, cpu, 0, 2, 2, 96, 0x200000, 0)
    text = pack("<II16sQQQQIIII", 25, 72, b"__TEXT", 1 << 32, PAGE, 0, PAGE, 5, 5, 0, 0)
    main = pack("<IIQQ", 0x80000028, 24, 4096, 0)
    # mov w0, #42; ret. The Intel slice must never be reached.
    code = pack("<II", 0x52800540, 0xD65F03C0) if cpu == ARM64 else bytes(8)
    return ((header + text + main).ljust(4096, b"\0") + code).ljust(PAGE, b"\0")


def universal(wide, cpus):
    data = pack(">II", 0xCAFEBABF if wide else 0xCAFEBABE, len(cpus))
    for index, cpu in enumerate(cpus, 1):
        data += pack(">IIQQI" if wide else ">IIIII", cpu, 0, index * PAGE, PAGE, 14)
        if wide:
            data += bytes(4)
    return data.ljust(PAGE, b"\0") + b"".join(map(thin, cpus))


def cases():
    return [
        (thin(ARM64), 42),
        (thin(INTEL), 126),
        (universal(False, [INTEL, ARM64]), 42),
        (universal(True, [ARM64, INTEL]), 42),
        (universal(True, [INTEL, ARM64])[:-1], 126),
    ]


def build_tlv(output, root):
    here = Path(__file__).resolve().parent
    with tempfile.TemporaryDirectory() as folder:
        obj = Path(folder) / "tlv.o"
        # Same link-time interface as libraries.py. MXE supplies these symbols.
        stub = Path(folder) / "libSystem.tbd"
        stub.write_text("""--- !tapi-tbd
tbd-version: 4
targets: [ arm64-macos ]
install-name: '/usr/lib/libSystem.B.dylib'
exports:
  - targets: [ arm64-macos ]
    symbols: [ __tlv_bootstrap, _pthread_create, _pthread_join, dyld_stub_binder ]
...
""")
        subprocess.run([os.environ.get("MXE_CLANG", "clang"), "-target", "arm64-apple-macos11",
                        "-nostdlibinc", "-isystem", here.parents[1] / "include",
                        "-O2", "-c", here / "arm64_tlv.c", "-o", obj], check=True)
        subprocess.run([os.environ.get("MXE_LINKER", "ld64.lld"), "-arch", "arm64",
                        "-platform_version", "macos", "11.0", "11.0", "-fixup_chains",
                        "-syslibroot", root or folder, obj, stub, "-o", output], check=True)


def emit(folder, root):
    folder.mkdir(parents=True, exist_ok=True)
    for index, (data, _) in enumerate(cases()):
        (folder / f"case{index}.macho").write_bytes(data)
    build_tlv(folder / "case5.macho", root)


def test(host):
    # The original host smoke test remains usable without the cross tools.
    with tempfile.TemporaryDirectory() as folder:
        for index, (data, expected) in enumerate(cases()):
            path = Path(folder) / f"case{index}.macho"
            path.write_bytes(data)
            result = subprocess.run([host, path], timeout=5, capture_output=True)
            if result.returncode != expected:
                raise RuntimeError(f"{path.name}: exit {result.returncode}, expected {expected}, {result.stderr!r}")
    print(f"{len(cases())} Mach-O cases passed")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("host", nargs="?", type=Path, help="run the five prebuilt-format cases")
    mode.add_argument("--emit", type=Path, metavar="DIR",
                      help="write six fixtures with exit codes 42, 126, 42, 42, 126, 42")
    parser.add_argument("--root", type=Path, metavar="DIR", help="optional MXE linker sysroot")
    args = parser.parse_args()
    if args.emit:
        emit(args.emit.resolve(), args.root.resolve() if args.root else None)
    elif args.root:
        parser.error("--root requires --emit")
    else:
        test(args.host.resolve())
