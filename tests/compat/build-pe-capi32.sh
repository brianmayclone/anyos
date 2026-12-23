#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS GetLastError@0 ExitProcess@4 LocalFree@4 >"$work/kernel32.def"
printf '%s\n' 'LIBRARY advapi32.dll' EXPORTS CryptAcquireContextA@20 CryptAcquireContextW@20 CryptGenRandom@12 CryptGenKey@16 CryptImportKey@24 CryptExportKey@24 CryptDestroyKey@4 CryptEncrypt@28 CryptDecrypt@24 CryptSetKeyParam@16 CryptSetHashParam@16 CryptGetUserKey@12 CryptSignHashW@24 CryptVerifySignatureW@24 CryptCreateHash@20 CryptHashData@16 CryptGetHashParam@20 CryptDestroyHash@4 CryptReleaseContext@8 InitializeSecurityDescriptor@8 GetSecurityDescriptorControl@12 SetSecurityDescriptorDacl@16 SetSecurityDescriptorOwner@12 SetSecurityDescriptorGroup@12 GetSecurityDescriptorOwner@12 GetSecurityDescriptorGroup@12 GetSecurityDescriptorSacl@16 GetSecurityDescriptorDacl@16 GetSecurityDescriptorLength@4 IsValidSecurityDescriptor@4 InitializeAcl@12 AddAce@20 GetAclInformation@16 MakeSelfRelativeSD@12 SetEntriesInAclW@16 >"$work/advapi32.def"
for dll in kernel32 advapi32; do
    llvm-dlltool -m i386 -k -d "$work/$dll.def" -l "$work/$dll.lib"
done
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_capi32.c" -o "$work/capi.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$1" \
    "$work/capi.obj" "$work/kernel32.lib" "$work/advapi32.lib"
