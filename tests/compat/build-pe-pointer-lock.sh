#!/usr/bin/env bash
# Build the probe for programs that capture the pointer.
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
imports() {
    local dll=$1
    shift
    { printf 'LIBRARY %s.dll\nEXPORTS\n' "$dll"; printf ' %s\n' "$@"; } > "$work/$dll.def"
    llvm-dlltool -m i386:x86-64 -d "$work/$dll.def" -l "$work/$dll.lib"
}
imports kernel32 GetModuleHandleA ExitProcess Sleep GetTickCount OutputDebugStringA
imports user32 GetClipCursor wsprintfA RegisterClassW CreateWindowExW DefWindowProcW PeekMessageW DispatchMessageW \
    ShowCursor ClipCursor SetCursorPos GetCursorPos GetClientRect ClientToScreen GetSystemMetrics \
    RegisterRawInputDevices GetRawInputData
flags=()
if [[ ${2:-} == --focus ]]; then flags+=(-DTEST_FOCUS); fi
clang "${flags[@]}" --target=x86_64-pc-windows-msvc -O2 -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_pointer_lock.c" -o "$work/test.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$1" "$work/test.obj" "$work"/*.lib
