#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-manifest-file.sh FOLDER : manifest-file.exe and two DLLs for one folder (PE32+)
set -euo pipefail
out=$1
here=$(dirname "$0")
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$out"
flags=(--target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-builtin -fno-stack-protector -fshort-wchar -Wall -Wextra -Werror)
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess GetLastError SetDefaultDllDirectories LoadLibraryW GetProcAddress >"$work/k.def"
llvm-dlltool -m i386:x86-64 -d "$work/k.def" -l "$work/k.lib"
echo '__declspec(dllexport) int __stdcall answer(void) { return 42; }' >"$work/dll.c"
clang "${flags[@]}" -c "$work/dll.c" -o "$work/dll.obj"
for name in named other; do
    lld-link /machine:x64 /nodefaultlib /noentry /dll /timestamp:0 /out:"$out/wxe-manifest-$name.dll" "$work/dll.obj"
done
cat >"$work/app.manifest" <<'M'
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
<assemblyIdentity type="win32" name="ManifestFile" version="1.0.0.0"/>
<file name="wxe-manifest-named.dll"/>
</assembly>
M
printf '1 24 "%s"\n' "$work/app.manifest" >"$work/app.rc"
llvm-rc /fo "$work/app.res" "$work/app.rc"
clang "${flags[@]}" -c "$here/windows_manifest_file.c" -o "$work/app.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console /timestamp:0 /manifest:no \
    /out:"$out/manifest-file.exe" "$work/app.obj" "$work/app.res" "$work/k.lib"
