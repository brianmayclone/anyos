#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Run large.exe alongside large.dll from the same directory under WXE.
set -euo pipefail
out=${1:?output directory}
mkdir -p "$out"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY KERNEL32.dll' EXPORTS ExitProcess GetCommandLineW GetModuleFileNameW \
    CreateProcessW WaitForSingleObject GetExitCodeProcess CloseHandle >"$work/kernel32.def"
llvm-dlltool -m i386:x86-64 -d "$work/kernel32.def" -l "$work/kernel32.lib"
src="$(dirname "$0")/windows_large_import.c"
cc=(clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror)
"${cc[@]}" -c -DFIXTURE "$src" -o "$work/dll.obj"
"${cc[@]}" -c "$src" -o "$work/test.obj"
# Force a DLL rebase. Keep an unreferenced payload after the final section.
lld-link /machine:x64 /nodefaultlib /dll /noentry /base:0x140000000 /out:"$out/large.dll" \
    /implib:"$work/large.lib" "$work/dll.obj"
truncate -s +1048576 "$out/large.dll"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console /base:0x140000000 \
    /out:"$out/large.exe" "$work/test.obj" "$work"/*.lib
