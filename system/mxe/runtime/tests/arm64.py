"""Run an ARM64 mxe-host on self-contained Mach-O fixtures under Linux."""
import subprocess
import sys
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


def test(host):
    cases = [
        (thin(ARM64), 42),
        (thin(INTEL), 126),
        (universal(False, [INTEL, ARM64]), 42),
        (universal(True, [ARM64, INTEL]), 42),
        (universal(True, [INTEL, ARM64])[:-1], 126),
    ]
    with tempfile.TemporaryDirectory() as folder:
        for index, (data, expected) in enumerate(cases):
            path = Path(folder) / f"case{index}.macho"
            path.write_bytes(data)
            result = subprocess.run([host, path], timeout=5, capture_output=True)
            if result.returncode != expected:
                raise RuntimeError(f"{path.name}: exit {result.returncode}, expected {expected}, {result.stderr!r}")
    print(f"{len(cases)} Mach-O cases passed")


if __name__ == "__main__":
    test(Path(sys.argv[1]).resolve())
