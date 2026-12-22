#!/usr/bin/env bash
set -eu
src=$(cd "$(dirname "$0")" && pwd)
out=${1:-build/mosaic}
mkdir -p "$out"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
cc -static -O2 "$src/linux.c" -lxcb -lXau -lXdmcp -o "$out/mosaic"
library() {
    local dll=$1
    shift
    { printf 'LIBRARY %s.dll\nEXPORTS\n' "$dll"; printf ' %s\n' "$@"; } >"$tmp/$dll.def"
    llvm-dlltool -m i386:x86-64 -d "$tmp/$dll.def" -l "$tmp/$dll.lib"
}
library KERNEL32 CreateFileA WriteFile CloseHandle ExitProcess
library USER32 AdjustWindowRect RegisterClassA CreateWindowExA ShowWindow GetDC GetMessageA DispatchMessageA DefWindowProcA PostQuitMessage
library GDI32 SetDIBitsToDevice
clang --target=x86_64-pc-windows-msvc -O2 -ffreestanding -fno-stack-protector -c "$src/windows.c" -o "$tmp/editor.obj"
lld-link /entry:mainCRTStartup /subsystem:windows /nodefaultlib /out:"$out/mosaic.exe" "$tmp/editor.obj" "$tmp"/*.lib
