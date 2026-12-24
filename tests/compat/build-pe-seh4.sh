#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-seh4.sh OUT.exe: the program of windows_seh3.c with SEH4 frames,
# which clang only creates when the bitcode names that handler. Exit 0.
set -euo pipefail
src=$(cd "$(dirname "$0")" && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess@4 RaiseException@16 >"$tmp/kernel32.def"
printf '%s\n' 'LIBRARY msvcrt.dll' EXPORTS _except_handler4_common _vsnwprintf _itow wcsstr \
    __set_app_type __getmainargs '_acmdln DATA' >"$tmp/msvcrt.def"
printf '%s\n' 'LIBRARY rpcrt4.dll' EXPORTS I_RpcMapWin32Status@4 >"$tmp/rpcrt4.def"
for lib in kernel32 msvcrt rpcrt4; do llvm-dlltool -m i386 -k -d "$tmp/$lib.def" -l "$tmp/$lib.lib"; done
flags=(--target=i686-pc-windows-msvc -Os -fno-stack-protector -Wall -Wextra -Werror)
clang "${flags[@]}" -fexceptions -DSEH4 -S -emit-llvm "$src/windows_seh3.c" -o "$tmp/main.ll"
sed -i 's/_except_handler3/_except_handler4/g' "$tmp/main.ll"
clang --target=i686-pc-windows-msvc -Os -S "$tmp/main.ll" -o "$tmp/main.s"
# clang counts the cookie offsets from EBP. The handler of the C runtime counts
# from the end of the registration, which lies lower once registers are saved.
python3 - "$tmp/main.s" <<'PY'
import re, sys
path = sys.argv[1]
text = open(path).read()
frames = {}
for name, body in re.findall(r"^_(\w+):(.*?)-- End function", text, re.M | re.S):
    at = re.search(r"leal\s+-(\d+)\(%ebp\), %eax", body)
    if at and "L__ehtable$" + name in body:
        frames[name] = int(at[1]) - 16
def move(m):
    delta = frames[m[2]]
    return f"{m[1]}{int(m[3]) + delta}{m[4]}{delta}{m[5]}"
text, count = re.subn(r"(L__ehtable\$(\w+):\n(?:.*\n){2}\s+\.long\s+)(-?\d+)(.*\n\s+\.long\s+)0(\s)", move, text)
assert count == len(frames) == 3, (count, frames)
open(path, "w").write(text)
PY
clang --target=i686-pc-windows-msvc -c "$tmp/main.s" -o "$tmp/main.obj"
clang "${flags[@]}" -ffreestanding -fno-builtin -c "$src/windows_seh4.c" -o "$tmp/more.obj"
lld-link /machine:x86 /nodefaultlib /safeseh:no /entry:mainCRTStartup /subsystem:console \
    /out:"$1" "$tmp"/{main,more}.obj "$tmp"/{kernel32,msvcrt,rpcrt4}.lib
llvm-readobj --coff-imports "$1" | grep -q 'Symbol: _except_handler4_common '
