#!/usr/bin/env bash
# Build the probe for WASAPI playback, fibers and CRT formatting.
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
imports() {
    local dll=$1
    shift
    { printf 'LIBRARY %s.dll\nEXPORTS\n' "$dll"; printf ' %s\n' "$@"; } > "$work/$dll.def"
    llvm-dlltool -m i386:x86-64 -d "$work/$dll.def" -l "$work/$dll.lib"
}
imports kernel32 ExitProcess CreateEventW WaitForSingleObject ConvertThreadToFiber CreateFiber SwitchToFiber \
    DeleteFiber ConvertFiberToThread IsThreadAFiber
imports ole32 CoInitializeEx CoCreateInstance CoTaskMemFree
imports msvcrt sprintf strcmp
clang --target=x86_64-pc-windows-msvc -O2 -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_wasapi.c" -o "$work/test.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$1" "$work/test.obj" "$work"/*.lib
