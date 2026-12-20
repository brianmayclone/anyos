#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess Sleep OutputDebugStringA GetModuleHandleA >"$work/kernel32.def"
printf '%s\n' 'LIBRARY user32.dll' EXPORTS RegisterClassExW CreateWindowExW DefWindowProcW DestroyWindow \
    RegisterDeviceNotificationW RegisterDeviceNotificationA UnregisterDeviceNotification PeekMessageW MsgWaitForMultipleObjectsEx >"$work/user32.def"
for dll in kernel32 user32; do
    llvm-dlltool -m i386:x86-64 -d "$work/$dll.def" -l "$work/$dll.lib"
done
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_device_notify.c" -o "$work/client.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$1" \
    "$work/client.obj" "$work/kernel32.lib" "$work/user32.lib"
