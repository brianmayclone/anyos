#!/usr/bin/env bash
# build-pe-pointer-lock.sh OUTPUT.exe [--focus|hidden|motion|edge|edge-remove] (hidden needs a stationary mouse)
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
imports() {
    local dll=$1
    shift
    { printf 'LIBRARY %s.dll\nEXPORTS\n' "$dll"; printf ' %s\n' "$@"; } > "$work/$dll.def"
    llvm-dlltool -m i386:x86-64 -d "$work/$dll.def" -l "$work/$dll.lib"
}
kernel=(GetModuleHandleA ExitProcess Sleep GetTickCount OutputDebugStringA)
flags=()
case ${2:-} in
    edge|edge-remove)
        flags=(-DTEST_EDGE)
        extra=(GetFocus GetSystemMetrics RegisterRawInputDevices GetRawInputData)
        if [[ $2 == edge-remove ]]; then
            flags+=(-DREMOVE_RAW)
            kernel+=(CreateThread WaitForSingleObject CloseHandle)
        fi ;;
    hidden) flags=(-DHIDDEN_ONLY); extra=(GetFocus GetCapture) ;;
    motion) flags=(-DHIDDEN_ONLY -DMOTION); extra=(GetFocus GetCapture RegisterRawInputDevices GetRawInputData) ;;
    --focus) flags=(-DTEST_FOCUS); extra=(GetClipCursor ClipCursor GetSystemMetrics RegisterRawInputDevices GetRawInputData) ;;
    '') extra=(ClipCursor GetSystemMetrics RegisterRawInputDevices GetRawInputData) ;;
    *) echo "unknown pointer mode: $2" >&2; exit 2 ;;
esac
imports kernel32 "${kernel[@]}"
imports user32 wsprintfA RegisterClassW CreateWindowExW DefWindowProcW PeekMessageW DispatchMessageW \
    ShowCursor SetCursorPos GetCursorPos GetClientRect ClientToScreen "${extra[@]}"
clang --target=x86_64-pc-windows-msvc -O2 -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
    "${flags[@]}" -c "$(dirname "$0")/windows_pointer_lock.c" -o "$work/test.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$1" "$work/test.obj" "$work"/*.lib
