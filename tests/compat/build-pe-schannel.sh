#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess >"$work/kernel32.def"
printf '%s\n' 'LIBRARY secur32.dll' EXPORTS AcquireCredentialsHandleA FreeCredentialsHandle InitializeSecurityContextA DeleteSecurityContext QuerySecurityPackageInfoW EnumerateSecurityPackagesA FreeContextBuffer DecryptMessage EncryptMessage InitSecurityInterfaceA QueryContextAttributesA >"$work/secur32.def"
printf '%s\n' 'LIBRARY ws2_32.dll' EXPORTS WSAStartup WSACleanup socket connect recv send closesocket getaddrinfo freeaddrinfo >"$work/ws2_32.def"
for dll in kernel32 secur32 ws2_32; do
    llvm-dlltool -m i386:x86-64 -d "$work/$dll.def" -l "$work/$dll.lib"
done
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
    "${@:2}" -c "$(dirname "$0")/windows_schannel.c" -o "$work/client.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$1" \
    "$work/client.obj" "$work/kernel32.lib" "$work/secur32.lib" "$work/ws2_32.lib"
