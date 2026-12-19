#!/usr/bin/env bash
# Build the tab control probes for both PE architectures without a Windows SDK.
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
build_tabs() {
    local out=$1 target=$2 machine=$3 arch=$4
    make_imports kernel32 GetModuleHandleA@4 ExitProcess@4
    local -a position=()
    if [[ $machine == x64 ]]; then
        position=(BeginDeferWindowPos@4 DeferWindowPos@32 EndDeferWindowPos@4 GetClientRect@8)
    fi
    make_imports user32 "${position[@]}" RegisterClassExW@4 CreateWindowExW@48 DefWindowProcW@16 DestroyWindow@4 SendMessageW@16 \
        SetTimer@16 SetCoalescableTimer@20 KillTimer@8 GetMessageTime@0 PeekMessageW@20 DispatchMessageW@4 MsgWaitForMultipleObjectsEx@20
    clang --target="$target-pc-windows-msvc" -O2 -ffreestanding -fno-stack-protector \
        -Wall -Wextra -Werror -c "$(dirname "$0")/windows_tabs.c" -o "$work/tabs.obj"
    lld-link /machine:"$machine" /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$out" \
        "$work/tabs.obj" "$work"/*.lib
}
build_tabs "$1" i686 x86 i386
if [[ -n ${2:-} ]]; then
    build_tabs "$2" x86_64 x64 i386:x86-64
fi
