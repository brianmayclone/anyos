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
# Synthetic Win32 MSFT ITest::Read([in] LONG, [out] LONG*), slot 7.
(
    cd "$work"
    python3 - <<'PY'
from pathlib import Path
from struct import pack_into

directory = 88
typeinfo = directory + 15 * 16
guid = typeinfo + 100
names = guid + 24
desc = names + 40
body = desc + 8
data = bytearray(body + 64)
def put(offset, *words):
    pack_into("<" + "I" * len(words), data, offset, *words)

data[:4] = b"MSFT"
put(4, 0x10002)
put(20, 0x41)
put(32, 1)
for index, start, size in [(0, typeinfo, 100), (5, guid, 24), (7, names, 40), (9, desc, 8)]:
    put(directory + 16 * index, start, size)
put(typeinfo, 4, body)
put(typeinfo + 24, 1)
put(typeinfo + 48, 0x1140)
put(typeinfo + 76, 32 << 16 | 1)
data[guid:guid+16] = bytes.fromhex("5157584500000000c000000000000046")
for off, name in [(names, b"ITest"), (names + 20, b"Read")]:
    data[off + 8] = len(name)
    data[off + 12:off + 12 + len(name)] = name
put(desc, 26, 0x80030003)
put(body, 48, 48, 0x80190019, 0, 28, 0x409, 2,
    0x80030003, 0xffffffff, 1, 0, 0xffffffff, 2, 42, 20, 0)
Path("test.tlb").write_bytes(data)
PY
    echo '1 TYPELIB "test.tlb"' >test.rc
    llvm-rc /fo test.res test.rc
)
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_sta_proxy.c" -o "$work/client.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console \
    /out:"$out" "$work/client.obj" "$work/test.res" "$work"/*.lib
