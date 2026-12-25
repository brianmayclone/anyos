#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-server-certificates.sh PE32.exe PE32+.exe
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
build() {
    local machine=$1 target=$2 arch=$3 out=$4 dll libs=()
    declare -A names=(
        [kernel32]="ExitProcess@4 GetLastError@0 Sleep@4"
        [winhttp]="WinHttpOpen@20 WinHttpConnect@16 WinHttpOpenRequest@28 WinHttpSetStatusCallback@16 WinHttpSendRequest@28 WinHttpReceiveResponse@8 WinHttpCloseHandle@4"
    )
    if [[ $machine == x64 ]]; then
        names[ws2_32]="WSAStartup socket connect recv send closesocket getaddrinfo freeaddrinfo"
        names[secur32]="AcquireCredentialsHandleA FreeCredentialsHandle InitializeSecurityContextA DeleteSecurityContext FreeContextBuffer QueryContextAttributesA"
        names[crypt32]="CertGetCertificateChain CertFreeCertificateChain CertFreeCertificateContext CertVerifyCertificateChainPolicy"
    fi
    for dll in "${!names[@]}"; do
        local list=(${names[$dll]})
        [[ $machine == x64 ]] && list=("${list[@]%@*}")
        printf '%s\n' "LIBRARY $dll.dll" EXPORTS "${list[@]}" >"$work/$dll.def"
        llvm-dlltool -m "$arch" -k -d "$work/$dll.def" -l "$work/$dll.lib"
        libs+=("$work/$dll.lib")
    done
    clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fno-builtin -fno-stack-protector -mno-stack-arg-probe \
        -Wall -Wextra -Werror -c "$(dirname "$0")/windows_server_certificates.c" -o "$work/test.obj"
    lld-link /machine:"$machine" /nodefaultlib /entry:start /subsystem:console /timestamp:0 \
        /out:"$out" "$work/test.obj" "${libs[@]}"
}
build x86 i686 i386 "$1"
build x64 x86_64 i386:x86-64 "$2"
