#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS GetLastError@0 ExitProcess@4 CreateDirectoryW@8 \
    CreateDirectoryA@8 SetCurrentDirectoryA@4 RemoveDirectoryA@4 DeleteFileA@4 GetDiskFreeSpaceExA@16 \
    GetFileAttributesW@4 CreateFileW@28 CloseHandle@4 \
    GetSystemWow64DirectoryW@8 CopyFileExW@24 >"$work/kernel32.def"
printf '%s\n' 'LIBRARY advapi32.dll' EXPORTS InitializeSecurityDescriptor@8 \
    SetSecurityDescriptorDacl@16 SetSecurityDescriptorOwner@12 \
    ConvertStringSecurityDescriptorToSecurityDescriptorW@16 SetNamedSecurityInfoW@28 DecryptFileW@8 >"$work/advapi32.def"
printf '%s\n' 'LIBRARY comctl32.dll' EXPORTS 'InitCommonControls@0 @17 NONAME' >"$work/comctl32.def"
for dll in kernel32 advapi32 comctl32; do
    llvm-dlltool -m i386 -k -d "$work/$dll.def" -l "$work/$dll.lib"
done
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_directory32.c" -o "$work/directory.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$1" \
    "$work/directory.obj" "$work/kernel32.lib" "$work/advapi32.lib" "$work/comctl32.lib"
