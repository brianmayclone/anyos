#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-wxe-unwind.sh PE32+.exe [SENTINEL.exe]
# The second program ends its function table with a lone 0xffffffff, as the
# precompiled images of .NET 11 do.
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
declare -A names=(
    [kernel32]="ExitProcess RaiseException EnumSystemLocalesW"
    [vcruntime140]="__C_specific_handler"
    [rpcrt4]="RpcRaiseException"
)
for dll in "${!names[@]}"; do
    printf '%s\n' "LIBRARY $dll.dll" EXPORTS ${names[$dll]} >"$work/$dll.def"
    llvm-dlltool -m i386:x86-64 -k -d "$work/$dll.def" -l "$work/$dll.lib"
done
clang --target=x86_64-pc-windows-msvc -fms-extensions -funwind-tables -Os -ffreestanding -fno-stack-protector \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_wxe_unwind.c" -o "$work/test.obj"
lld-link /machine:x64 /nodefaultlib /entry:start /subsystem:console /timestamp:0 \
    /out:"$1" "$work/test.obj" "$work"/{kernel32,rpcrt4,vcruntime140}.lib
[ -n "${2:-}" ] || exit 0
python3 - "$1" "$2" <<'PY'
import struct, sys
image = bytearray(open(sys.argv[1], "rb").read())
nt = struct.unpack_from("<I", image, 60)[0]
optional = nt + 24
rva, size = struct.unpack_from("<II", image, optional + 136)
sections = optional + struct.unpack_from("<H", image, nt + 20)[0]
for i in range(struct.unpack_from("<H", image, nt + 6)[0]):
    at = sections + 40 * i
    virtual, start, raw, offset = struct.unpack_from("<IIII", image, at + 8)
    if start <= rva < start + raw:
        assert rva - start + size + 4 <= raw
        struct.pack_into("<I", image, offset + rva - start + size, 0xffffffff)
        struct.pack_into("<I", image, at + 8, max(virtual, rva - start + size + 4))
        break
else:
    sys.exit("no function table")
struct.pack_into("<I", image, optional + 140, size + 4)
open(sys.argv[2], "wb").write(image)
PY
