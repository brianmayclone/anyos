#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-rpc-account.sh PE32+.exe
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
libs=()
while read -r dll names; do
    printf '%s\n' "LIBRARY $dll.dll" EXPORTS $names >"$work/$dll.def"
    llvm-dlltool -m i386:x86-64 -d "$work/$dll.def" -l "$work/$dll.lib"
    libs+=("$work/$dll.lib")
done <<'L'
kernel32 CreateDirectoryW CreateEventW ExitProcess GetCommandLineW GetCurrentProcessId GetCurrentThreadId OpenProcess OpenThread GetLastError SetEvent Sleep WaitForSingleObject
advapi32 ConvertStringSecurityDescriptorToSecurityDescriptorW GetUserNameW RegCloseKey RegCreateKeyExW RegDeleteTreeW RegSetValueExW
ole32 CoCreateInstance CoInitializeEx
oleaut32 LoadTypeLibEx QueryPathOfRegTypeLib RegisterTypeLibForUser UnRegisterTypeLibForUser
rpcrt4 I_RpcFreeBuffer I_RpcGetBuffer I_RpcSendReceive RpcBindingFree RpcBindingFromStringBindingW RpcBindingSetAuthInfoW RpcImpersonateClient RpcMgmtStopServerListening RpcMgmtWaitServerListen RpcRevertToSelf RpcServerListen RpcServerRegisterIf RpcServerUseProtseqEpW
L
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-builtin -fno-stack-protector -mno-stack-arg-probe \
    -fshort-wchar -Wall -Wextra -Werror -c "$(dirname "$0")/windows_rpc_account.c" -o "$work/test.obj"
lld-link /machine:x64 /nodefaultlib /entry:start /subsystem:console /timestamp:0 /out:"$1" "$work/test.obj" "${libs[@]}"
