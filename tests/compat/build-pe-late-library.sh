#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Usage: build-pe-late-library.sh late.exe  (late.dll and latenet.dll go beside it)
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' "LIBRARY kernel32.dll" EXPORTS ExitProcess LoadLibraryA GetProcAddress VirtualQuery VirtualProtect \
    ReadProcessMemory WriteProcessMemory GetCurrentProcess K32GetProcessMemoryInfo CopyFileA DeleteFileA CreateFileA \
    WriteFile GetFileSize CloseHandle GetStdHandle GetTickCount64 >"$work/kernel32.def"
llvm-dlltool -m i386:x86-64 -d "$work/kernel32.def" -l "$work/kernel32.lib"
flags=(--target=x86_64-pc-windows-msvc -O1 -ffreestanding -fno-stack-protector -fno-builtin -Wall -Wextra -Werror)
for name in late_dll late_library; do
    clang "${flags[@]}" -c "$here/windows_$name.c" -o "$work/$name.obj"
done
lld-link /dll /machine:x64 /nodefaultlib /entry:DllMain /dynamicbase /base:0x180000000 \
    /export:answer /export:blocks,DATA /export:marker,DATA /export:numbers,DATA \
    /out:"${1%/*}/late.dll" /implib:"$work/late.lib" "$work/late_dll.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$1" "$work/late_library.obj" "$work/kernel32.lib"
# A compiled .NET library has the header of the runtime in front of its code.
# Only the entry for it is made here, the loader does not look at the content.
python3 - "${1%/*}/late.dll" "${1%/*}/latenet.dll" <<'PY'
import struct, sys
data = bytearray(open(sys.argv[1], "rb").read())
optional = struct.unpack_from("<I", data, 0x3c)[0] + 24
sections = optional + struct.unpack_from("<H", data, optional - 4)[0]
text = next(at for at in range(sections, sections + 960, 40) if data[at:at + 6] == b".text\0")
start, _, stored = struct.unpack_from("<III", data, text + 12)
assert struct.unpack_from("<I", data, optional + 108)[0] == 16 and data[stored:stored + 4096] == b"\xcc" * 4096
struct.pack_into("<II", data, optional + 112 + 14 * 8, start + 0x410, 0x48)
open(sys.argv[2], "wb").write(data)
PY
