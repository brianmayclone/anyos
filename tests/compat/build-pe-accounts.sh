#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# usage: build-pe-accounts.sh PE32.exe PE32+.exe
set -euo pipefail
out32=$(realpath -m "$1") out64=$(realpath -m "$2")
cd "$(dirname "$0")"; t=$(mktemp -d); trap 'rm -rf $t' EXIT
declare -A names=(
    [kernel32]='ExitProcess@4 GetLastError@0 SetLastError@4 GetCommandLineW@0 GetStdHandle@4 WriteFile@20 CreateFileW@28 ReadFile@20 CloseHandle@4 GetCurrentProcessId@0 Sleep@4 OpenProcess@12 ReadProcessMemory@20 TerminateProcess@8 GetModuleHandleW@4 CreateProcessW@40 GetModuleFileNameW@12'
    [user32]='CreateWindowExW@48 RegisterClassW@4 DefWindowProcW@16 PeekMessageW@20 DispatchMessageW@4 SendMessageTimeoutW@28 PostMessageW@16 FindWindowW@8 IsWindow@4 SetWindowTextW@8 DestroyWindow@4 SetWindowPos@28 ShowWindow@8 IsWindowVisible@4 GetWindowTextW@12 GetWindowThreadProcessId@8 PostThreadMessageW@16 SetWindowsHookExW@16 MessageBoxW@16 SetForegroundWindow@4 UpdateWindow@4 InvalidateRect@12'
    [advapi32]='OpenSCManagerW@12 CreateServiceW@52 StartServiceW@12 DeleteService@4 StartServiceCtrlDispatcherW@4 RegisterServiceCtrlHandlerW@8 SetServiceStatus@8'
    [shell32]='Shell_NotifyIconW@8'
    [comdlg32]='GetOpenFileNameW@4'
)
for bits in 32 64; do
    if [[ $bits == 32 ]]; then machine=i386 target=i686 link=x86 out=$out32; else machine=i386:x86-64 target=x86_64 link=x64 out=$out64; fi
    for dll in "${!names[@]}"; do
        list=${names[$dll]}
        if [[ $bits == 64 ]]; then list=$(sed 's/@[0-9]*//g' <<< "$list"); fi
        printf '%s\n' "LIBRARY $dll.dll" EXPORTS $list > "$t/$dll.def"
        llvm-dlltool -m $machine -k -d "$t/$dll.def" -l "$t/$dll.lib"
    done
    clang --target=$target-pc-windows-msvc -O1 -ffreestanding -fno-stack-protector -fno-builtin -fshort-wchar -mno-stack-arg-probe -Wall -Wno-int-conversion -Wno-missing-braces -c windows_accounts.c -o "$t/a.obj"
    lld-link /machine:$link /nodefaultlib /entry:mainCRTStartup /subsystem:console /safeseh:no /out:"$out" "$t/a.obj" "$t"/*.lib
done
