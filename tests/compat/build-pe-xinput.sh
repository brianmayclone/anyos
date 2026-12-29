#!/usr/bin/env bash
# Build the dynamic Win64 probe and two controls in the same directory.
set -euo pipefail
out=${1:?output executable}
dir=$(dirname "$out")
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
source_file=$(dirname "$0")/windows_xinput.c
flags=(-O2 -ffreestanding -fno-stack-protector -Wall -Wextra -Werror)
link=(/nodefaultlib /entry:mainCRTStartup /subsystem:console)

printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS LoadLibraryA GetProcAddress FreeLibrary OutputDebugStringA ExitProcess > "$work/kernel32.def"
printf '%s\n' 'LIBRARY xinput1_3.dll' EXPORTS XInputGetState > "$work/xinput.def"
for dll in kernel32 xinput; do
    llvm-dlltool -m i386:x86-64 -d "$work/$dll.def" -l "$work/$dll.lib"
done
clang --target=x86_64-pc-windows-msvc "${flags[@]}" -c "$source_file" -o "$work/test.obj"
lld-link /machine:x64 "${link[@]}" /out:"$out" "$work/test.obj" "$work/kernel32.lib"
clang --target=x86_64-pc-windows-msvc "${flags[@]}" -DSTATIC_IMPORT -c "$source_file" -o "$work/static.obj"
lld-link /machine:x64 "${link[@]}" /out:"$dir/static.exe" "$work/static.obj" "$work/kernel32.lib" "$work/xinput.lib"

printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS LoadLibraryA@4 GetProcAddress@8 FreeLibrary@4 OutputDebugStringA@4 ExitProcess@4 > "$work/kernel86.def"
llvm-dlltool -m i386 -k -d "$work/kernel86.def" -l "$work/kernel86.lib"
clang --target=i686-pc-windows-msvc "${flags[@]}" -c "$source_file" -o "$work/test86.obj"
lld-link /machine:x86 "${link[@]}" /out:"$dir/xinput32.exe" "$work/test86.obj" "$work/kernel86.lib"
