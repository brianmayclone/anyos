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
    CloseHandle@4 GetCurrentThreadId@0 GetTickCount@0 Sleep@4
def ole32 CoInitializeEx@8 CoUninitialize@0 CoMarshalInterThreadInterfaceInStream@12 \
    CoGetInterfaceAndReleaseStream@12 CreateStreamOnHGlobal@12 CoMarshalInterface@24 \
    CoUnmarshalInterface@12 CoReleaseMarshalData@4
def oleaut32 SysAllocStringLen@8 SysStringLen@4 SysFreeString@4
def user32 PeekMessageW@20 TranslateMessage@4 DispatchMessageW@4
# Two dual Read methods at slot 7, plus a local IUnknown service provider
# at slots 3..5. Build its method records separately from the WXL2 codec.
(
    cd "$work"
    python3 - <<'PY'
from pathlib import Path
from struct import pack_into

directory = 96
typeinfo = directory + 15 * 16
guid = typeinfo + 300
names = guid + 72
desc = names + 148
body = desc + 40
data = bytearray(body + 128 + 208)
def put(offset, *words):
    pack_into("<" + "I" * len(words), data, offset, *words)

data[:4] = b"MSFT"
put(4, 0x10002)
put(20, 0x41)
put(32, 3)
put(84, 0, 100, 200)
for index, start, size in [(0, typeinfo, 300), (5, guid, 72), (7, names, 148), (9, desc, 40)]:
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
for offset, name in [(0, b"ITest"), (20, b"IOther"), (40, b"Read"),
                     (60, b"IProvider"), (84, b"QueryService"),
                     (108, b"Register"), (128, b"Revoke")]:
    off = names + offset
    data[off + 8] = len(name)
    data[off + 12:off + 12 + len(name)] = name
# LONG*, user-defined GUID*, and void**.
put(desc, 26, 0x80030003, 26, 16, 29, 0, 26, 32, 26, 0x80180018)
ty = typeinfo + 200
start = body + 128
put(ty, 3 | (2 << 16), start)
put(ty + 24, 3)
put(ty + 44, 48, 0x100, 60)
put(ty + 76, 24 << 16 | 1)
put(guid + 48, 0x45585753, 0, 0xc0, 0x46000000, 200)
params = [[(8, 1), (8, 1), (24, 2)],
          [(8, 1), (8, 1), (0x800d000d, 1), (0, 2)],
          [(0x80030003, 1)]]
offsets = []
cursor = start + 4
for i, args in enumerate(params):
    offsets.append(cursor - start - 4)
    size = 24 + 12 * len(args)
    put(cursor, size | (i << 16), 0x80190019, 0, (i + 3) * 4, 0x409, len(args))
    for j, (vt, flags) in enumerate(args):
        put(cursor + 24 + 12 * j, vt, 0xffffffff, flags)
    cursor += size
put(start, cursor - start - 4)
put(cursor, 0x60010000, 0x60010001, 0x60010002, 84, 108, 128, *offsets)
assert cursor + 36 == len(data)
Path("test.tlb").write_bytes(data)
PY
    echo '1 TYPELIB "test.tlb"' >test.rc
    llvm-rc /fo test.res test.rc
)
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_sta_proxy.c" -o "$work/client.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console \
    /out:"$out" "$work/client.obj" "$work/test.res" "$work"/*.lib
