"""Check linked ARM64 WXE fixtures offline with the production PE reader and LLVM."""
import argparse
from pathlib import Path
import re
import subprocess
import tempfile

REPO = Path(__file__).resolve().parents[3]
PREFLIGHT = r'''
extern crate alloc;
#[allow(dead_code, unused_imports)]
#[path = "libs/libwxecore/src/pe.rs"]
mod pe;

fn main() {
    for name in std::env::args().skip(1) {
        let data = std::fs::read(&name).unwrap();
        let image = pe::inspect_arm64(&data).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(image.is_dll, name.ends_with(".dll"), "{name}");
        assert_eq!(image.entry_rva == 0, image.is_dll, "{name}");
    }
}
'''

KERNEL = {"NtClose", "NtTerminateProcess", "NtTerminateThread", "WxeCreateThread",
          "WxeGetExitCodeThread", "WxeThreadExit", "WxeWaitForSingleObject",
          "RtlRaiseException", "RtlAddVectoredExceptionHandler", "RtlAddVectoredContinueHandler",
          "RtlRemoveVectoredExceptionHandler", "RtlRemoveVectoredContinueHandler", "WxeVirtualQuery"}
CRT = {"NtTerminateProcess", "WxeRawAlloc", "WxeRawFree", "WxeRawRealloc", "WxeRawSize"}
IMPORTS = {
    "ntdll.dll": {},
    "vcruntime140.dll": {},
    "oleaut32.dll": {},
    "kernel32.dll": {"ntdll.dll": KERNEL},
    "kernelbase.dll": {"ntdll.dll": KERNEL},
    "msvcrt.dll": {"ntdll.dll": CRT},
    "ucrtbase.dll": {"ntdll.dll": CRT},
    "wxe-ntdll.exe": {"ntdll.dll": {"NtTerminateProcess"}},
    "wxe-seh.exe": {
        "ntdll.dll": {"RtlCaptureContext", "RtlLookupFunctionEntry", "__C_specific_handler"},
        "kernel32.dll": {"AddVectoredExceptionHandler", "RemoveVectoredExceptionHandler",
                         "ExitProcess", "RaiseException", "VirtualQuery"},
    },
    "wxe-threads.exe": {"kernel32.dll": {"CreateThread", "WaitForSingleObject",
                                         "GetExitCodeThread", "CloseHandle", "ExitProcess"}},
    "wxe-x18.exe": {"kernel32.dll": {"CreateThread", "WaitForSingleObject",
                                         "GetExitCodeThread", "CloseHandle", "ExitProcess"}},
}


def check_imports(folder):
    exports = {}
    for image, expected in IMPORTS.items():
        text = subprocess.check_output(["llvm-readobj", "--coff-imports", "--coff-exports",
                                        folder / image], text=True)
        imports = {}
        for record in re.findall(r"^Import \{\n(.*?)^\}", text, re.M | re.S):
            dll = re.search(r"^  Name: (\S+)", record, re.M)[1].lower()
            imports.setdefault(dll, set()).update(re.findall(r"^  Symbol: (\S+)", record, re.M))
        if imports != expected or "DelayImport {" in text:
            raise SystemExit(f"{image}: unexpected imports {imports}, expected {expected}")
        exports[image] = set(re.findall(r"^Export \{\n  Ordinal: \d+\n  Name: (\S+)", text, re.M))
    required = {"KiUserExceptionDispatcher", "RtlVirtualUnwind", "RtlUnwindEx",
                "RtlRestoreContext", "RtlAddFunctionTable", "RtlDeleteFunctionTable"}
    missing = required - exports["ntdll.dll"]
    if missing:
        raise SystemExit(f"ntdll.dll lacks {sorted(missing)}")
    for image, deps in IMPORTS.items():
        for dll, names in deps.items():
            missing = names - exports[dll]
            if missing:
                raise SystemExit(f"{image}: {dll} lacks {sorted(missing)}")


def check_services(path):
    # Compare instruction words independently of the generator and disassembler aliases.
    text = subprocess.check_output(["llvm-objdump", "-d", path], text=True)
    symbols = re.split(r"^[0-9a-fA-F]+ <([^>]+)>:\n", text, flags=re.M)
    code = dict(zip(symbols[1::2], symbols[2::2]))

    def expect(name, *words):
        actual = re.findall(r"^\s*[0-9a-f]+:\s+([0-9a-f]{8})\s", code.get(name, ""), re.M)
        if [int(v, 16) for v in actual[:len(words)]] != list(words):
            raise SystemExit(f"{name}: missing or incorrect ARM64 instructions {actual[:len(words)]}")

    svc, ret, brk = 0xd4000001, 0xd65f03c0, 0xd4200000
    services = {
        "NtTerminateProcess": 1, "NtTerminateThread": 2, "NtClose": 3,
        "NtContinue": 0x13, "NtRaiseException": 0x14, "WxeVirtualQuery": 0x228,
        "NtReadFile": 4, "NtWriteFile": 5, "WxeRawAlloc": 0x200,
        "WxeRawFree": 0x201, "WxeRawRealloc": 0x202, "WxeRawSize": 0x203,
        "WxeWaitForSingleObject": 0x274, "WxeCreateThread": 0x27a,
        "WxeGetExitCodeThread": 0x27c,
    }
    for name, number in services.items():
        expect(name, 0x52800008 | (number << 5), svc, ret)  # mov w8, #number
    # Forward W0 to W1 and load the full-width -1 / -2 pseudohandle in X0.
    expect("WxeProcessExit", 0x2a0003e1, 0x92800000, 0x52800028, svc, brk)
    expect("WxeThreadExit", 0x2a0003e1, 0x92800020, 0x52800048, svc, brk)
    expect("RtlGetCurrentPeb", 0xf9403240, ret)  # ldr x0, [x18, #0x60]


def check(folder):
    with tempfile.TemporaryDirectory() as work:
        tool = Path(work) / "preflight"
        subprocess.run(["rustc", "--edition=2021", "--cfg", "test", "-Ccodegen-units=1",
                        "-o", tool, "-"], input=PREFLIGHT, text=True, cwd=REPO, check=True)
        subprocess.run([tool, *(folder / name for name in IMPORTS)], check=True)
    check_imports(folder)
    check_services(folder / "ntdll.dll")
    print(f"PASS {len(IMPORTS)} PE images, imports, service numbers, exit thunks and PEB access")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path)
    check(parser.parse_args().folder.resolve())
