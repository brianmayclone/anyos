#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-session.sh PE32.exe PE32+.exe
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
build() {
    local machine=$1 target=$2 arch=$3 out=$4 dll
    declare -A names=(
        [kernel32]="ExitProcess@4 GetLastError@0 GetComputerNameW@8 GetCurrentProcessId@0 ProcessIdToSessionId@8 WTSGetActiveConsoleSessionId@0 CloseHandle@4 SetEnvironmentVariableW@8 QueueUserWorkItem@12 Sleep@4 OpenProcess@12 GetProcessId@4 GetExitCodeProcess@8 WaitForSingleObject@8 GetModuleFileNameW@12 GetCommandLineW@0 CreateProcessW@40"
        [advapi32]="OpenThreadToken@16 GetTokenInformation@20 GetUserNameW@8 DuplicateTokenEx@24 ImpersonateLoggedOnUser@4 SetThreadToken@8 RevertToSelf@0 OpenProcessToken@12 InitializeSecurityDescriptor@8 SetSecurityDescriptorOwner@12 MakeSelfRelativeSD@12 MakeAbsoluteSD@44 MapGenericMask@8"
        [userenv]="LoadUserProfileW@8 UnloadUserProfile@8 CreateEnvironmentBlock@12 DestroyEnvironmentBlock@4"
        [wtsapi32]="WTSEnumerateSessionsA@20 WTSQuerySessionInformationA@20 WTSEnumerateSessionsW@20 WTSQuerySessionInformationW@20 WTSQueryUserToken@8 WTSFreeMemory@4 WTSEnumerateProcessesW@20 WTSEnumerateProcessesA@20"
    )
    for dll in "${!names[@]}"; do
        local list=(${names[$dll]})
        [[ $machine == x64 ]] && list=("${list[@]%@*}")
        printf '%s\n' "LIBRARY $dll.dll" EXPORTS "${list[@]}" >"$work/$dll.def"
        llvm-dlltool -m "$arch" -k -d "$work/$dll.def" -l "$work/$dll.lib"
    done
    clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fno-builtin -fno-stack-protector -mno-stack-arg-probe \
        -Wall -Wextra -Werror -c "$(dirname "$0")/windows_session.c" -o "$work/test.obj"
    lld-link /machine:"$machine" /nodefaultlib /entry:start /subsystem:console /timestamp:0 \
        /out:"$out" "$work/test.obj" "$work"/{kernel32,advapi32,wtsapi32,userenv}.lib
}
build x86 i686 i386 "$1"
build x64 x86_64 i386:x86-64 "$2"
