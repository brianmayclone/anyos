#!/usr/bin/env bash
set -euo pipefail
out=${1:-checkcrypt.exe}
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

make_imports() {
    local dll=$1
    shift
    {
        printf 'LIBRARY %s.dll\nEXPORTS\n' "$dll"
        printf ' %s\n' "$@"
    } > "$tmp/$dll.def"
    llvm-dlltool -m i386 -k -d "$tmp/$dll.def" -l "$tmp/$dll.lib"
}
make_imports kernel32 OpenThread@12 CreateThread@24 GetCurrentThreadId@0 ResumeThread@4 GetExitCodeThread@8 \
    GetThreadPriority@4 SetThreadPriority@8 WaitForSingleObject@8 GetShortPathNameA@12 GetShortPathNameW@12 \
    GetCurrentProcessId@0 CreateFileW@28 CloseHandle@4 \
    ExitProcess@4 GetLastError@0 GetFileAttributesW@4 GetProcessHeap@0 HeapAlloc@12 HeapFree@12
make_imports ole32 CLSIDFromString@8 CLSIDFromProgID@8 CoInitializeEx@8 CoGetApartmentType@8 CoUninitialize@0 \
    CoInitializeSecurity@36 CoQueryAuthenticationServices@8 CoRegisterClassObject@20 \
    CoRevokeClassObject@4 CoGetClassObject@20 CoCreateInstance@20
make_imports advapi32 RegOpenKeyA@12 RegOpenKeyExA@20 RegCreateKeyExA@36 RegSetValueExA@24 \
    RegGetValueW@28 RegQueryInfoKeyA@48 RegOpenKeyExW@20 RegCreateKeyExW@36 RegSetValueExW@24 \
    RegDeleteValueW@8 RegCloseKey@4 RegQueryInfoKeyW@48 RegEnumValueW@32 RegEnumKeyExW@32 RegEnumKeyW@16 RegEnumKeyA@16 RegEnumKeyExA@32
make_imports version GetFileVersionInfoSizeA@8 GetFileVersionInfoSizeW@8 GetFileVersionInfoA@16 \
    GetFileVersionInfoW@16 VerQueryValueA@16 VerQueryValueW@16 GetFileVersionInfoSizeExW@12 \
    GetFileVersionInfoSizeExA@12 GetFileVersionInfoExW@20 GetFileVersionInfoExA@20
make_imports bcrypt BCryptHash@28 BCryptDuplicateHash@20 BCryptDeriveKeyPBKDF2@40 BCryptOpenAlgorithmProvider@16 BCryptCloseAlgorithmProvider@8 BCryptCreateHash@28 \
    BCryptHashData@16 BCryptFinishHash@16 BCryptDestroyHash@4 BCryptGetProperty@24 BCryptGenRandom@16
make_imports msdelta ApplyDeltaB@36 CreateDeltaB@96 DeltaFree@4
make_imports rstrtmgr RmStartSession@12 RmRegisterResources@28 RmGetList@20 RmEndSession@4 RmShutdown@12 RmRestart@12 RmAddFilter@20 RmRemoveFilter@16 RmGetFilterList@16 RmCancelCurrentTask@4
make_imports crypt32 CryptQueryObject@44 CertCloseStore@8 CryptMsgClose@4 CryptMsgGetParam@20 \
    CryptMsgOpenToDecode@24 CryptMsgUpdate@16 CryptDecodeObject@28 CertNameToStrW@20 \
    CertVerifyCertificateChainPolicy@16
make_imports wintrust WinVerifyTrust@12 WinVerifyTrustEx@12 WTHelperProvDataFromStateData@4 WTHelperGetProvSignerFromChain@16 \
    CryptCATOpen@20 CryptCATClose@4 CryptCATEnumerateCatAttr@8 \
    CryptCATAdminAcquireContext@12 CryptCATAdminReleaseContext@8 CryptCATAdminAddCatalog@16 \
    CryptCATAdminRemoveCatalog@12 CryptCATAdminReleaseCatalogContext@12 CryptCATCatalogInfoFromContext@12 \
    CryptCATAdminEnumCatalogFromHash@20
clang --target=i686-pc-windows-msvc -O2 -ffreestanding -fno-stack-protector \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_crypt.c" -o "$tmp/probe.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$out" \
    "$tmp/probe.obj" "$tmp/kernel32.lib" "$tmp/ole32.lib" "$tmp/crypt32.lib" "$tmp/advapi32.lib" "$tmp/version.lib" \
    "$tmp/bcrypt.lib" "$tmp/msdelta.lib" "$tmp/rstrtmgr.lib" "$tmp/wintrust.lib"

if [[ -n ${2:-} ]]; then
    for dll in kernel32 crypt32 bcrypt msdelta rstrtmgr wintrust; do
        sed -E 's/@[0-9]+$//' "$tmp/$dll.def" > "$tmp/${dll}64.def"
        llvm-dlltool -m i386:x86-64 -d "$tmp/${dll}64.def" -l "$tmp/${dll}64.lib"
    done
    printf ' DuplicateHandle\n' >> "$tmp/kernel3264.def"
    llvm-dlltool -m i386:x86-64 -d "$tmp/kernel3264.def" -l "$tmp/kernel3264.lib"
    printf 'LIBRARY ucrtbase.dll\nEXPORTS\n memset\n memcpy\n' > "$tmp/crt64.def"
    llvm-dlltool -m i386:x86-64 -d "$tmp/crt64.def" -l "$tmp/crt64.lib"
    clang --target=x86_64-pc-windows-msvc -O2 -ffreestanding -fno-stack-protector \
        -Wall -Wextra -Werror -c "$(dirname "$0")/windows_crypt.c" -o "$tmp/probe64.obj"
    lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$2" \
        "$tmp/probe64.obj" "$tmp/kernel3264.lib" "$tmp/crypt3264.lib" "$tmp/bcrypt64.lib" "$tmp/msdelta64.lib" \
        "$tmp/rstrtmgr64.lib" "$tmp/wintrust64.lib" "$tmp/crt64.lib"
fi
