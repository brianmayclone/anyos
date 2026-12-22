#!/bin/sh
# SPDX-License-Identifier: MIT
set -eu
out=${1:?output executable}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
def() {
    dll=$1
    shift
    printf '%s\n' "LIBRARY $dll.dll" EXPORTS "$@" >"$work/$dll.def"
    llvm-dlltool -m i386 -k -d "$work/$dll.def" -l "$work/$dll.lib"
}
def kernel32 ExitProcess@4 CreateThread@24 WaitForSingleObject@8 GetExitCodeThread@8 \
    CloseHandle@4 GetCurrentThreadId@0 GetTickCount@0
def ole32 CoInitializeEx@8 CoUninitialize@0 CoMarshalInterThreadInterfaceInStream@12 \
    CoGetInterfaceAndReleaseStream@12
def user32 PeekMessageW@20 TranslateMessage@4 DispatchMessageW@4
# Synthetic Win32 MSFT ITest::Read and IOther::Read([in] LONG, [out] LONG*), slot 7.
(
    cd "$work"
    python3 - <<'PY'
from pathlib import Path
from struct import pack_into

directory = 92
typeinfo = directory + 15 * 16
guid = typeinfo + 200
names = guid + 48
desc = names + 60
body = desc + 8
data = bytearray(body + 128)
def put(offset, *words):
    pack_into("<" + "I" * len(words), data, offset, *words)

data[:4] = b"MSFT"
put(4, 0x10002)
put(20, 0x41)
put(32, 2)
put(84, 0, 100)
for index, start, size in [(0, typeinfo, 200), (5, guid, 48), (7, names, 60), (9, desc, 8)]:
    put(directory + 16 * index, start, size)
for i in range(2):
    ty = typeinfo + i * 100
    put(ty, 4 | i << 16, body + i * 64)
    put(ty + 24, 1)
    put(ty + 44, i * 24, 0x1140, i * 20)
    put(ty + 76, 32 << 16 | 1)
    put(guid + i * 24, 0x45585751 + i, 0, 0xc0, 0x46000000, i * 100)
    put(body + i * 64, 48, 48, 0x80190019, 0, 28, 0x409, 2,
        0x80030003, 0xffffffff, 1, 0, 0xffffffff, 2, 42 + i, 40, 0)
for off, name in [(names, b"ITest"), (names + 20, b"IOther"), (names + 40, b"Read")]:
    data[off + 8] = len(name)
    data[off + 12:off + 12 + len(name)] = name
put(desc, 26, 0x80030003)
Path("test.tlb").write_bytes(data)
PY
    echo '1 TYPELIB "test.tlb"' >test.rc
    llvm-rc /fo test.res test.rc
)
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_sta_proxy.c" -o "$work/client.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console \
    /out:"$out" "$work/client.obj" "$work/test.res" "$work"/*.lib
