#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
src=$(dirname "$0")
mkdir -p "$1"
"${MCS:-mcs}" -platform:anycpu -optimize+ -out:"$1/managed.exe" "$src/windows_managed.cs"
"${MCS:-mcs}" -platform:x86 -optimize+ -out:"$1/required.exe" "$src/windows_managed.cs"
bash "$src/build-pe-strings32.sh" "$1/native.exe"
python3 - "$1" <<'PY'
from pathlib import Path
import sys
root = Path(sys.argv[1])
data = bytearray((root / "managed.exe").read_bytes())
offset = data.index(b"BSJB")
data[offset:offset+4] = b"BAD!"
(root / "broken.exe").write_bytes(data)
PY
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS LoadLibraryW VirtualQuery FreeLibrary ExitProcess >"$work/kernel32.def"
llvm-dlltool -m i386:x86-64 -d "$work/kernel32.def" -l "$work/kernel32.lib"
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
    -c "$src/windows_managed_image.c" -o "$work/check.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$1/imagecheck.exe" \
    "$work/check.obj" "$work/kernel32.lib"
