#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS Sleep@4 GetCurrentThreadId@0 GetModuleHandleA@4 LoadLibraryW@4 CreateThread@24 \
    WaitForSingleObject@8 CloseHandle@4 ExitProcess@4 >"$work/kernel32.def"
printf '%s\n' 'LIBRARY user32.dll' EXPORTS PostMessageW@16 SetWindowLongW@12 GetWindowLongW@8 CallWindowProcW@20 SendMessageA@16 SendMessageW@16 GetWindow@8 GetTopWindow@4 GetDlgItem@8 GetWindowTextLengthW@4 SetWindowTextW@8 EnumChildWindows@12 GetWindowPlacement@8 SystemParametersInfoW@16 GetWindowRect@8 \
    EndDialog@8 DialogBoxParamW@20 IsWindowVisible@4 MapWindowPoints@16 ClientToScreen@8 MapDialogRect@8 CreateDialogParamW@20 DestroyWindow@4 GetParent@4 >"$work/user32.def"
for dll in kernel32 user32; do
    llvm-dlltool -m i386 -k -d "$work/$dll.def" -l "$work/$dll.lib"
done
cat >"$work/dialog.rc" <<'RC'
101 DIALOG 0, 0, 140, 42
STYLE 0x80C80000
CAPTION "Progress"
BEGIN
    CONTROL "Label", 1001, "Static", 0x50000000, 5, 24, 125, 12
    CONTROL "", 1000, "msctls_progress32", 0x50800000, 5, 6, 125, 12
END
102 DIALOG 1, 2, 100, 25
STYLE 0x50000400
BEGIN
    CONTROL "Page", 2001, "Static", 0x50000000, 5, 6, 50, 12
END
103 DIALOG 1, 2, 100, 25
STYLE 0x50000400
BEGIN
    CONTROL "Page", 2001, "RichEdit20W", 0x50000804, 5, 6, 50, 12
END
RC
(cd "$work" && llvm-rc /fo dialog.res dialog.rc)
subsystem=console
flags=()
if [[ ${2:-} == --idle ]]; then
    subsystem=windows
    flags=(-DIDLE_TEST)
elif [[ ${2:-} == --progress ]]; then
    flags=(-DPROGRESS_TEST)
fi
clang "${flags[@]}" --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_sent32.c" -o "$work/sent.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:"$subsystem" /out:"$1" \
    "$work/sent.obj" "$work/dialog.res" "$work/kernel32.lib" "$work/user32.lib"
