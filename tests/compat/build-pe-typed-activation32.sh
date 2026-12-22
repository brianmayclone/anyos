#!/bin/sh
# SPDX-License-Identifier: MIT
set -eu
out=${1:?output directory}
mkdir -p "$out"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
def() {
    dll=$1
    shift
    printf '%s\n' "LIBRARY $dll.dll" EXPORTS "$@" >"$work/$dll.def"
    llvm-dlltool -m i386 -k -d "$work/$dll.def" -l "$work/$dll.lib"
}
def kernel32 ExitProcess@4 GetCommandLineW@0 GetCurrentThreadId@0 GetTickCount@0 \
    CreateProcessW@40 WaitForSingleObject@8 GetExitCodeProcess@8 CloseHandle@4
def ole32 CoInitializeEx@8 CoUninitialize@0 CoRegisterClassObject@20 CoRevokeClassObject@4 CoCreateInstance@20
def advapi32 RegCreateKeyExW@36 RegSetValueExW@24 RegCloseKey@4 RegDeleteTreeW@8
def user32 PeekMessageW@20 TranslateMessage@4 DispatchMessageW@4
(
    cd "$work"
    python3 - <<'PY'
from pathlib import Path
from struct import pack_into

# Synthetic dual interface, slot 7, HRESULT Read([in] LONG, [out] LONG*).
directory = 88
typeinfo = directory + 15 * 16
guid = typeinfo + 100
names = guid + 48
desc = names + 40
body = desc + 8
data = bytearray(body + 64)
def put(offset, *words):
    pack_into("<" + "I" * len(words), data, offset, *words)

data[:4] = b"MSFT"
put(4, 0x10002, 24)
put(20, 0x41, 1)
put(32, 1)
for index, start, size in [(0, typeinfo, 100), (5, guid, 48), (7, names, 40), (9, desc, 8)]:
    put(directory + 16 * index, start, size)
put(typeinfo, 4, body)
put(typeinfo + 24, 1)
put(typeinfo + 44, 0, 0x1140, 0)
put(typeinfo + 76, 32 << 16 | 1)
put(guid, 0x45585773, 0, 0xc0, 0x46000000, 0)
put(guid + 24, 0x45585774, 0, 0xc0, 0x46000000, 0xfffffffe)
for offset, name in [(0, b"ITyped"), (20, b"Read")]:
    data[names + offset + 8] = len(name)
    data[names + offset + 12:names + offset + 12 + len(name)] = name
put(desc, 26, 0x80030003)
put(body, 48, 48, 0x80190019, 0, 28, 0x409, 2,
    0x80030003, 0xffffffff, 1, 0, 0xffffffff, 2, 42, 20, 0)
Path("test.tlb").write_bytes(data)
PY
    echo '1 TYPELIB "test.tlb"' >test.rc
    llvm-rc /fo test.res test.rc
)
for name in typed typedm; do
    set --
    if [ "$name" = typedm ]; then set -- -DMULTI; fi
    clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector \
        -Wall -Wextra -Werror "$@" -c "$(dirname "$0")/windows_typed_activation32.c" -o "$work/test.obj"
    lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console \
        /out:"$out/$name.exe" "$work/test.obj" "$work/test.res" "$work"/*.lib
done
