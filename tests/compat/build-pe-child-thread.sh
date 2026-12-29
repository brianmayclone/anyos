#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-child-thread.sh OUT32 OUT64 [creation|attach|clipboard|clipboard-process|clipboard-replace|clipboard-overlap|focus|focus-edit|focus-keys|focus-translate|focus-switch|sibling|raise|divide|tray|tray-divide|tray-click]. MINGW_INCLUDE is the folder of windows.h.
# 32 bits do not create a child in a window of another thread yet.
set -euo pipefail
defines=()
case ${3:-destruction} in
    destruction) probe=windows_child_thread.c ;;
    creation) probe=windows_child_thread_create.c ;;
    attach) probe=windows_attach_process.c ;;
    clipboard) probe=windows_clipboard_thread.c ;;
    clipboard-overlap) probe=windows_clipboard_process.c; defines=(-DCLIP_REPLACE -DCLIP_OVERLAP) ;;
    clipboard-replace) probe=windows_clipboard_process.c; defines=(-DCLIP_REPLACE) ;;
    clipboard-process) probe=windows_clipboard_process.c ;;
    focus-switch) probe=windows_thread_focus.c; defines=(-DFOCUS_EDIT -DFOCUS_SWITCH) ;;
    focus-translate) probe=windows_thread_focus.c; defines=(-DFOCUS_EDIT -DFOCUS_KEYS -DFOCUS_TRANSLATE) ;;
    focus-keys) probe=windows_thread_focus.c; defines=(-DFOCUS_EDIT -DFOCUS_KEYS) ;;
    focus-edit) probe=windows_thread_focus.c; defines=(-DFOCUS_EDIT) ;;
    focus) probe=windows_thread_focus.c ;;
    sibling) probe=windows_ui_sibling.c ;;
    raise) probe=windows_ui_sibling.c; defines=(-DSIBLING_RAISE) ;;
    divide) probe=windows_ui_sibling.c; defines=(-DSIBLING_DIVIDE) ;;
    tray) probe=windows_ui_sibling.c; defines=(-DSIBLING_TRAY) ;;
    tray-click) probe=windows_ui_sibling.c; defines=(-DSIBLING_TRAY -DSIBLING_CLICK) ;;
    tray-divide) probe=windows_ui_sibling.c; defines=(-DSIBLING_TRAY -DSIBLING_DIVIDE) ;;
    *) echo "Unknown thread test" >&2; exit 2 ;;
esac
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
printf '%s\n' 'LIBRARY KERNEL32.dll' EXPORTS ExitProcess@4 GetLastError@0 GetCurrentThreadId@0 GetModuleHandleW@4 CreateThread@24 CreateEventW@16 SetEvent@4 GetTickCount@0 CloseHandle@4 InterlockedIncrement@4 >"$tmp/kernel32.def"
printf '%s\n' 'LIBRARY USER32.dll' EXPORTS IsWindow@4 GetWindowThreadProcessId@8 GetParent@4 DestroyWindow@4 DefWindowProcW@16 CreateWindowExW@48 PeekMessageW@20 GetMessageW@16 DispatchMessageW@4 RegisterClassW@4 MsgWaitForMultipleObjects@20 PostQuitMessage@4 SendMessageW@16 PostMessageW@16 >"$tmp/user32.def"
printf '%s\n' 'LIBRARY msvcrt.dll' EXPORTS printf puts fflush >"$tmp/msvcrt.def"
if [[ ${3:-} == tray* ]]; then
    printf '%s\n' CreateIcon@28 DestroyIcon@4 >>"$tmp/user32.def"
    printf '%s\n' 'LIBRARY SHELL32.dll' EXPORTS Shell_NotifyIconW@8 >"$tmp/shell32.def"
fi
if [[ ${3:-} == *divide || $probe == windows_attach_process.c || $probe == windows_clipboard_process.c ]]; then
    printf '%s\n' GetCommandLineW@0 GetModuleFileNameW@12 CreateProcessW@40 GetExitCodeProcess@8 >>"$tmp/kernel32.def"
fi
if [[ ${3:-} == raise ]]; then
    printf '%s\n' RaiseException@16 >>"$tmp/kernel32.def"
fi
if [[ $probe == windows_clipboard_*.c ]]; then
    printf "%s\n" WaitForSingleObject@8 GetExitCodeThread@8 SetLastError@4 >>"$tmp/kernel32.def"
    printf "%s\n" OpenClipboard@4 EmptyClipboard@0 CloseClipboard@0 GetOpenClipboardWindow@0 GetClipboardOwner@0 >>"$tmp/user32.def"
fi
if [[ ${3:-} == clipboard-replace || ${3:-} == clipboard-overlap ]]; then
    printf "%s\n" GlobalAlloc@8 GlobalSize@4 GlobalLock@4 GlobalUnlock@4 >>"$tmp/kernel32.def"
    printf "%s\n" GetClipboardSequenceNumber@0 RegisterClipboardFormatW@4 IsClipboardFormatAvailable@4 GetClipboardData@4 SetClipboardData@8 >>"$tmp/user32.def"
fi
if [[ $probe == windows_attach_process.c ]]; then
    printf "%s\n" WaitForSingleObject@8 GetExitCodeThread@8 SetLastError@4 >>"$tmp/kernel32.def"
    printf "%s\n" AttachThreadInput@12 PostThreadMessageW@16 >>"$tmp/user32.def"
fi
if [[ $probe == windows_thread_focus.c ]]; then
    printf "%s\n" Sleep@4 WaitForSingleObject@8 GetExitCodeThread@8 OutputDebugStringA@4 >>"$tmp/kernel32.def"
    printf "%s\n" TranslateMessage@4 GetWindowTextW@12 SetFocus@4 GetFocus@0 SetActiveWindow@4 GetActiveWindow@0 AttachThreadInput@12 ShowWindow@8 >>"$tmp/user32.def"
fi
if [[ $probe == windows_ui_sibling.c ]]; then
    printf '%s\n' Sleep@4 WaitForSingleObject@8 GetExitCodeThread@8 OutputDebugStringA@4 >>"$tmp/kernel32.def"
    printf '%s\n' GetDC@4 ReleaseDC@8 FillRect@12 ShowWindow@8 IsWindowVisible@4 >>"$tmp/user32.def"
    printf '%s\n' 'LIBRARY GDI32.dll' EXPORTS CreateSolidBrush@4 DeleteObject@4 >"$tmp/gdi32.def"
fi
printf '%s\n' '__declspec(dllimport) void __stdcall ExitProcess(unsigned);' 'int main(void);' \
    'void __main(void) {}' 'void start(void) { ExitProcess((unsigned)main()); }' >"$tmp/start.c"
for target in i686 x86_64; do
    arch=i386 output=$1 flags=(/machine:x86 /safeseh:no)
    if [[ $target == x86_64 ]]; then
        arch=i386:x86-64 output=$2 flags=(/machine:x64)
        sed -i -E 's/@[0-9]+$//; /^InterlockedIncrement$/d' "$tmp"/*.def
    fi
    for def in "$tmp"/*.def; do llvm-dlltool -m "$arch" -k -d "$def" -l "${def%.def}.lib"; done
    for source in "$(dirname "$0")/$probe" "$tmp/start.c"; do
        clang --target="$target-w64-windows-gnu" -isystem "${MINGW_INCLUDE:-/usr/share/mingw-w64/include}" -D__USE_MINGW_ANSI_STDIO=0 \
            "${defines[@]}" -Os -fno-stack-protector -mno-stack-arg-probe -Wall -Wextra -Werror -c "$source" -o "$tmp/$(basename "$source" .c).obj"
    done
    lld-link /nodefaultlib /subsystem:console /entry:start "${flags[@]}" /out:"$output" "$tmp"/*.obj "$tmp"/*.lib
done
