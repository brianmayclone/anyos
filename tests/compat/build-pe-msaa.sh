#!/usr/bin/env bash
# Build the standalone Win32 MSAA test without a Windows SDK.
set -euo pipefail
out=$1
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
make_imports() {
    local dll=$1
    shift
    {
        printf 'LIBRARY %s.dll\nEXPORTS\n' "$dll"
        printf ' %s\n' "$@"
    } > "$work/$dll.def"
    llvm-dlltool -m i386 -k -d "$work/$dll.def" -l "$work/$dll.lib"
}
make_imports kernel32 GetModuleHandleA@4 GetProcAddress@8 LoadLibraryW@4
make_imports user32 RegisterClassExW@4 CreateWindowExW@48 DefWindowProcW@16 DestroyWindow@4
make_imports ole32 CoInitializeEx@8 CoUninitialize@0 CoCreateInstance@20 CoTaskMemFree@4
make_imports oleaut32 SysAllocStringLen@8 SysStringLen@4 SysFreeString@4
make_imports oleacc AccessibleObjectFromWindow@16
clang --target=i686-pc-windows-msvc -O2 -ffreestanding -fno-stack-protector \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_msaa.c" -o "$work/msaa.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$out" \
    "$work/msaa.obj" "$work"/*.lib
