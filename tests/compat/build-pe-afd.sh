#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS Sleep ExitProcess GetLastError CloseHandle CreateThread WaitForSingleObject GetTickCount CreateIoCompletionPort SetFileCompletionNotificationModes GetQueuedCompletionStatusEx >"$work/kernel32.def"
printf '%s\n' 'LIBRARY ntdll.dll' EXPORTS NtCreateFile NtClose NtCreateKeyedEvent NtReleaseKeyedEvent NtWaitForKeyedEvent NtDeviceIoControlFile NtCancelIoFileEx RtlNtStatusToDosError >"$work/ntdll.def"
printf '%s\n' 'LIBRARY ws2_32.dll' EXPORTS WSACreateEvent WSACloseEvent WSAWaitForMultipleEvents WSAEventSelect WSAEnumNetworkEvents WSAStartup WSACleanup socket connect bind getsockname listen accept recv send closesocket WSAIoctl >"$work/ws2_32.def"
for dll in kernel32 ntdll ws2_32; do
    llvm-dlltool -m i386:x86-64 -d "$work/$dll.def" -l "$work/$dll.lib"
done
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_afd.c" -o "$work/client.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$1" \
    "$work/client.obj" "$work/kernel32.lib" "$work/ntdll.lib" "$work/ws2_32.lib"
