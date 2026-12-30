#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-runas.sh FOLDER: runas and needs in 32 and 64 bits, and oldsetup.exe
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
kernel32="ExitProcess@4 GetCommandLineW@0 GetLastError@0 GetCurrentProcessId@0 GetModuleFileNameW@12 CreateProcessW@40
    CreateFileW@28 WriteFile@20 ReadFile@20 CloseHandle@4 DeleteFileW@4 CopyFileW@12 MoveFileExW@12 WaitForSingleObject@8
    GetExitCodeProcess@8 TerminateProcess@8 OpenProcess@12 GetProcessId@4 CreateNamedPipeW@32 ConnectNamedPipe@8
    CreateThread@24 Sleep@4 GetCurrentProcess@0 GetEnvironmentVariableW@12 SetEnvironmentVariableW@8"
manifest() {
    printf '%s' '<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">' \
        '<!-- <requestedExecutionLevel level="requireAdministrator"/> -->' \
        '<trustInfo xmlns="urn:schemas-microsoft-com:asm.v3"><security><requestedPrivileges>' \
        "<requestedExecutionLevel level=\"$1\" uiAccess=\"false\"/>" \
        '</requestedPrivileges></security></trustInfo></assembly>' >"$work/$1.manifest"
}
manifest asInvoker
manifest requireAdministrator
library() {  # MACHINE NAME FUNCTIONS
    local list=($3)
    [[ $1 == i386 ]] || list=("${list[@]%@*}")
    printf '%s\n' "LIBRARY $2.dll" EXPORTS "${list[@]}" >"$work/$2.def"
    llvm-dlltool -m "$1" -k -d "$work/$2.def" -l "$work/$2.lib"
}
build() {
    local bits=$1 machine=$2 target=$3 arch=$4
    library "$arch" kernel32 "$kernel32"
    library "$arch" advapi32 "OpenProcessToken@12 GetTokenInformation@20 CreateRestrictedToken@36 SetTokenInformation@16 CreateProcessAsUserW@44"
    library "$arch" user32 "CreateWindowExW@48 FindWindowW@8 PostMessageW@16"
    library "$arch" shell32 "ShellExecuteExW@4 IsUserAnAdmin@0"
    clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fshort-wchar -fno-builtin -fno-stack-protector \
        -mno-stack-arg-probe -Wall -Wextra -Werror -c "$here/windows_runas.c" -o "$work/test.obj"
    for kind in runas:asInvoker needs:requireAdministrator; do
        lld-link /machine:"$machine" /nodefaultlib /entry:mainCRTStartup /subsystem:console /timestamp:0 \
            /manifest:embed /manifestuac:no /manifestinput:"$work/${kind#*:}.manifest" \
            /out:"$out/${kind%:*}$bits.exe" "$work/test.obj" "$work"/{kernel32,advapi32,shell32,user32}.lib
    done
    [[ $bits == 64 ]] || lld-link /machine:"$machine" /nodefaultlib /entry:mainCRTStartup /subsystem:console /timestamp:0 \
        /manifest:no /out:"$out/oldsetup.exe" "$work/test.obj" "$work"/{kernel32,advapi32,shell32,user32}.lib
}
out=$1
mkdir -p "$out"
build 32 x86 i686 i386
build 64 x64 x86_64 i386:x86-64
