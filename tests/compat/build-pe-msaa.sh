#!/usr/bin/env bash
# Build the MSAA probes for both PE architectures without a Windows SDK.
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
make_imports() {
    local dll=$1
    shift
    {
        printf 'LIBRARY %s.dll\nEXPORTS\n' "$dll"
        if [[ $machine == x86 ]]; then
            printf ' %s\n' "$@"
        else
            printf ' %s\n' "${@%@*}"
        fi
    } > "$work/$dll.def"
    llvm-dlltool -m "$arch" -k -d "$work/$dll.def" -l "$work/$dll.lib"
}
build_msaa() {
    local out=$1 target=$2 machine=$3 arch=$4
    make_imports kernel32 GetModuleHandleA@4 GetProcAddress@8 LoadLibraryW@4 ExitProcess@4
    make_imports user32 RegisterClassExW@4 CreateWindowExW@48 DefWindowProcW@16 DestroyWindow@4
    make_imports ole32 CoInitializeEx@8 CoUninitialize@0 CoCreateInstance@20 CoTaskMemFree@4
    make_imports oleaut32 SysAllocStringLen@8 SysStringLen@4 SysFreeString@4
    make_imports oleacc AccessibleObjectFromWindow@16 CreateStdAccessibleObject@16 \
        LresultFromObject@12 ObjectFromLresult@16 WindowFromAccessibleObject@8
    clang --target="$target-pc-windows-msvc" -O2 -ffreestanding -fno-stack-protector \
        -Wall -Wextra -Werror -c "$(dirname "$0")/windows_msaa.c" -o "$work/msaa.obj"
    lld-link /machine:"$machine" /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$out" \
        "$work/msaa.obj" "$work"/*.lib
}
build_msaa "$1" i686 x86 i386
if [[ -n ${2:-} ]]; then
    build_msaa "$2" x86_64 x64 i386:x86-64
fi
