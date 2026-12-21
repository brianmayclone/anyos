#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Inject the resulting directory as a unit and run many.exe from it.
set -euo pipefail
out=${1:?output directory required}
here=$(dirname "$0")
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$out"
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS LoadLibraryA GetProcAddress ExitProcess \
    GetModuleFileNameA CreateThread WaitForSingleObject GetExitCodeThread CloseHandle >"$tmp/kernel32.def"
llvm-dlltool -m i386:x86-64 -d "$tmp/kernel32.def" -l "$tmp/kernel32.lib"
cc=(clang --target=x86_64-pc-windows-msvc -O2 -ffreestanding -fno-stack-protector -c)
"${cc[@]}" -DLIBRARY "$here/windows_dll.c" -o "$tmp/dll.obj"
lld-link /dll /nodefaultlib /entry:dllmain /out:"$tmp/template.dll" "$tmp/dll.obj" "$tmp/kernel32.lib"
for n in {000..299}; do cp "$tmp/template.dll" "$out/probe$n.dll"; done
"${cc[@]}" -Wall -Wextra -Werror "$here/windows_many_modules.c" -o "$tmp/test.obj"
lld-link /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$out/many.exe" "$tmp/test.obj" "$tmp/kernel32.lib"
