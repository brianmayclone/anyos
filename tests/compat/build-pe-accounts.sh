#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
out=$(realpath -m "${1:-accounts64.exe}")
cd "$(dirname "$0")"; t=$(mktemp -d); trap 'rm -rf $t' EXIT
mk() { printf '%s\n' "LIBRARY $1.dll" EXPORTS ${2} > $t/$1.def; llvm-dlltool -m i386:x86-64 -k -d $t/$1.def -l $t/$1.lib; }
mk kernel32 "ExitProcess GetLastError SetLastError GetCommandLineW GetStdHandle WriteFile CreateFileW ReadFile CloseHandle GetCurrentProcessId Sleep OpenProcess ReadProcessMemory TerminateProcess GetModuleHandleW"
mk user32 "CreateWindowExW RegisterClassW DefWindowProcW PeekMessageW DispatchMessageW SendMessageTimeoutW PostMessageW FindWindowW IsWindow SetWindowTextW DestroyWindow SetWindowPos ShowWindow IsWindowVisible GetWindowTextW GetWindowThreadProcessId PostThreadMessageW SetWindowsHookExW MessageBoxW SetForegroundWindow UpdateWindow"
mk advapi32 "OpenSCManagerW CreateServiceW StartServiceW DeleteService StartServiceCtrlDispatcherW RegisterServiceCtrlHandlerW SetServiceStatus"
clang --target=x86_64-pc-windows-msvc -O1 -ffreestanding -fno-stack-protector -fno-builtin -fshort-wchar -mno-stack-arg-probe -Wall -Wno-int-conversion -Wno-missing-braces -c windows_accounts.c -o $t/a.obj
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$out" $t/a.obj $t/*.lib
