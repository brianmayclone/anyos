#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Usage: build-pe-setup-service.sh DIRECTORY [directories|directory-access|directory-reader]
set -euo pipefail
flags=()
case ${2:-service} in
    service) source=windows_setup_service.c; output=setupservice ;;
    directories) source=windows_setup_directories.c; output=setupdirs ;;
    directory-access) source=windows_setup_directories.c; output=dirwrite; flags=(-DLEAVE_SAMPLES) ;;
    directory-reader) source=windows_setup_reader.c; output=dirread ;;
    *) echo "Unknown setup service probe" >&2; exit 2 ;;
esac
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$1"
for bits in 32 64; do
    target=i686; machine=i386; arch=x86
    if [[ $bits == 64 ]]; then target=x86_64; machine=i386:x86-64; arch=x64; fi
    make_import() {
        local dll=$1
        shift
        printf '%s\n' "LIBRARY $dll.dll" EXPORTS "$@" >"$tmp/$dll.def"
        if [[ $bits == 64 ]]; then sed -i 's/@[0-9]*$//' "$tmp/$dll.def"; fi
        llvm-dlltool -m "$machine" -k -d "$tmp/$dll.def" -l "$tmp/$dll.lib"
    }
    make_import kernel32 FindFirstFileW@8 FindNextFileW@8 FindClose@4 LocalFree@4 GetLastError@0 ExitProcess@4 Sleep@4 CreateFileW@28 WriteFile@20 ReadFile@20 \
        CloseHandle@4 CopyFileW@12 DeleteFileW@4 CreateDirectoryW@8 RemoveDirectoryW@4 GetModuleFileNameW@12 \
        GetCommandLineW@0 WTSGetActiveConsoleSessionId@0 SetEnvironmentVariableW@8 GetEnvironmentVariableW@12 GetCurrentDirectoryW@8 TerminateProcess@8 GetExitCodeProcess@8 \
        OpenProcess@12 OpenThread@12 GetCurrentProcessId@0 GetCurrentThreadId@0 DuplicateHandle@28 ReadProcessMemory@20 WriteProcessMemory@20 VirtualAllocEx@20 VirtualProtect@16 VirtualQueryEx@16 SetEvent@4 CreateThread@24 GetExitCodeThread@8 CreateMutexW@12 OpenMutexW@12 CreateEventW@16 OpenEventW@12 WaitForSingleObject@8 CreateFileMappingW@24 \
        OpenFileMappingW@12 MapViewOfFile@20 UnmapViewOfFile@4 VirtualAlloc@16 GlobalMemoryStatusEx@4 CreateNamedPipeW@32 ConnectNamedPipe@8
    make_import advapi32 OpenSCManagerW@12 CreateServiceW@52 OpenServiceW@12 DeleteService@4 \
        StartServiceCtrlDispatcherW@4 RegisterServiceCtrlHandlerExW@12 SetServiceStatus@8 \
        RegCreateKeyExW@36 RegSetValueExW@24 RegCloseKey@4 AllocateAndInitializeSid@44 CheckTokenMembership@12 RegDeleteKeyW@8 \
        QueryServiceStatus@8 StartServiceW@12 OpenProcessToken@12 CreateRestrictedToken@36 CreateProcessAsUserW@44 \
        GetNamedSecurityInfoW@32 GetSecurityInfo@32 OpenThreadToken@16 SetThreadToken@8 GetSecurityDescriptorDacl@16 SetNamedSecurityInfoW@28 DuplicateTokenEx@24 GetTokenInformation@20 ImpersonateLoggedOnUser@4 ImpersonateNamedPipeClient@4 RevertToSelf@0 ConvertStringSecurityDescriptorToSecurityDescriptorW@16
    make_import ntdll NtQueryInformationProcess@20 NtOpenKey@12 NtClose@4 RtlFormatCurrentUserKeyPath@4
    make_import ole32 CoInitializeEx@8 CoRegisterClassObject@20 CoGetClassObject@20 CoGetCallContext@8
    make_import wtsapi32 WTSQueryUserToken@8
    make_import rpcrt4 RpcServerUseProtseqEpW@16 RpcServerListen@12 RpcBindingFromStringBindingW@8 \
        RpcBindingFree@4 RpcMgmtIsServerListening@4 \
        RpcServerRegisterIf@12 RpcServerRegisterIf3@32 RpcBindingInqAuthClientW@24 RpcBindingSetAuthInfoW@24 RpcImpersonateClient@4 RpcRevertToSelf@0 I_RpcSendReceive@4 \
        I_RpcGetBuffer@4 I_RpcFreeBuffer@4
    clang "${flags[@]}" --target="$target"-pc-windows-msvc -Os -ffreestanding -fno-stack-protector \
        -Wall -Wextra -Werror -c "$(dirname "$0")/$source" -o "$tmp/build.obj"
    lld-link /machine:"$arch" /nodefaultlib /entry:mainCRTStartup /subsystem:console \
        /out:"$1/${output}$bits.exe" "$tmp/build.obj" "$tmp"/*.lib
done
