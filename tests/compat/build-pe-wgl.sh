#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
options=()
case ${WXE_WGL_RESIZE:-none} in
    none) ;;
    viewport) options+=(-DTEST_VIEWPORT) ;;
    current) options+=(-DTEST_CURRENT) ;;
    rebind) options+=(-DTEST_REBIND) ;;
    *) echo "Unknown WXE_WGL_RESIZE mode" >&2; exit 2 ;;
esac
if [[ ${WXE_WGL_READBACK:-0} == 1 || ${WXE_WGL_RESIZE:-none} != none ]]; then
    options+=(-DTEST_SCANOUT -DTEST_READBACK)
    if [[ ${WXE_WGL_DELAY:-0} == 1 ]]; then
        options+=(-DTEST_DELAY)
    fi
elif [[ ${WXE_WGL_SCANOUT:-0} == 1 ]]; then
    options+=(-DTEST_SCANOUT)
fi
if [[ ${WXE_WGL_CORE43:-0} == 1 ]]; then
    options+=(-DTEST_CORE43)
fi
if [[ ${WXE_WGL_DRIVER:-virgl} == zink ]]; then
    options+=(-DTEST_ZINK)
fi
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess CreateThread WaitForSingleObject GetExitCodeThread CloseHandle GetModuleHandleA LoadLibraryA GetProcAddress Sleep OutputDebugStringA SetEnvironmentVariableW >"$work/kernel32.def"
printf '%s\n' 'LIBRARY user32.dll' EXPORTS RegisterClassExW GetClassNameW DefWindowProcW CreateWindowExW DestroyWindow ShowWindow GetClientRect GetWindowRect AdjustWindowRectEx SetWindowPos SetWindowLongW GetWindowLongW GetSystemMetrics ClientToScreen ScreenToClient PeekMessageW DispatchMessageW GetDC ReleaseDC WindowFromDC MonitorFromWindow >"$work/user32.def"
printf '%s\n' 'LIBRARY gdi32.dll' EXPORTS ChoosePixelFormat DescribePixelFormat GetPixelFormat SetPixelFormat SwapBuffers GetPixel >"$work/gdi32.def"
for dll in kernel32 user32 gdi32; do
    llvm-dlltool -m i386:x86-64 -d "$work/$dll.def" -l "$work/$dll.lib"
done
clang "${options[@]}" --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
    -c "$(dirname "$0")/${2:-windows_wgl.c}" -o "$work/wgl.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console \
    /out:"$1" "$work/wgl.obj" "$work/kernel32.lib" "$work/user32.lib" "$work/gdi32.lib"
