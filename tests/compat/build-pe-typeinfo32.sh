#!/bin/sh
# SPDX-License-Identifier: MIT
set -eu
out=${1:?output executable}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess@4 >"$work/kernel32.def"
printf '%s\n' 'LIBRARY oleaut32.dll' EXPORTS 'LoadRegTypeLib@20 @162 NONAME' >"$work/oleaut32.def"
for dll in kernel32 oleaut32; do
    llvm-dlltool -m i386 -k -d "$work/$dll.def" -l "$work/$dll.lib"
done
(
    cd "$work"
    python3 - <<'PY'
from pathlib import Path
from struct import pack_into

# Two SLTG directory entries. The type block physically precedes the library.
ty = 36 + 16 + 24 + 9
ref = ty + 34
base = br"*\R12*#4"  # IDispatch in stdole, import at names offset 0x12
members = ref + 79 + 8 + 2 + len(base) + 1
body = members + 9
method = body + 22
option = method + 38
tail = option + 26
lib = tail + 54
data = bytearray(lib + 112)
def put(at, fmt, *values):
    pack_into("<" + fmt, data, at, *values)

put(0, "4s4H", b"SLTG", 3, 9, 24, 2)
put(40, "H", 9)
put(44, "IHH", lib - ty, 13, 1)
data[52:76] = b"\x01CompObj\0dir\0ABCDEFGHIJ\0"
put(ty, "H", 0x501)
put(ty + 2, "I", ref - ty)
put(ty + 10, "I", members - ty)
put(ty + 26, "H", 0x1140 << 3)
data[ty + 29] = 3
# The local ABI decoder requires an explicit, resolvable base interface.
data[ref] = 0xdf
put(ref + 68, "I", 8)
put(ref + 87, "H", len(base))
data[ref + 89:members - 1] = base
data[members - 1] = 0xdf
put(body - 4, "I", tail - body)
put(body, "HH", 0x4a, 0xffff)
# HRESULT Read([in] LONG, [in] VARIANT_BOOL, [out, retval] LONG*).
put(method, "BBHHI", 0x4c, 0x12, option - body, 6, 42)
put(method + 14, "HBBHH", 44, 3 * 8 + 4, 128, 25, 7 * 4)
put(method + 22, "8H", 0xffff, 3, 0xffff, 11, 0xfffe, 56, 0x4080 | 26, 3)
# HRESULT Option([in, optional] VARIANT*).
put(option, "BBHHI", 0x4c, 0x12, 0xffff, 11, 43)
put(option + 14, "HBBHH", option + 22 - body, 1 * 8 + 4, 128 | 2, 25, 8 * 4)
put(option + 22, "HH", 0xffff, 0xe00 | 12)
put(tail, "H", 2)
put(tail + 4, "H", 1)
put(tail + 8, "H", method - body)
put(tail + 40, "H", 9 * 4)
put(lib, "H", 0x51cc)
put(lib + 6, "3H", 0xffff, 0xffff, 0xffff)
put(lib + 16, "H", 1)
put(lib + 26, "HH4I", 1, 2, 0x45585761, 0, 0xc0, 0x46000000)
put(lib + 110, "H", 1)
data.extend(bytes(162 + 2 + 0x216 - 112))
put(lib + 112, "H10sH", 10, b"ABCDEFGHIJ", 0xffff)
put(lib + 140, "4IHIH", 0x45585762, 0, 0xc0, 0x46000000, 4, 162, 0xffff)
data.extend(b"ITest\0Read\0Option\0")
data.extend(br"*\G{00020430-0000-0000-C000-000000000046}#1.0#" + b"\0")
put(36, "I", len(data) - lib)
Path("test.tlb").write_bytes(data)
PY
    echo '1 TYPELIB "test.tlb"' >test.rc
    llvm-rc /fo test.res test.rc
)
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_typeinfo32.c" -o "$work/client.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console \
    /out:"$out" "$work/client.obj" "$work/test.res" "$work"/*.lib
