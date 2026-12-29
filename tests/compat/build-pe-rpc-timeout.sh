#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
build() {
    local machine=$1 target=$2 arch=$3 out=$4
    local kernel=(Sleep@4 ExitProcess@4)
    local rpc=(RpcServerUseProtseqEpW@16 RpcServerRegisterIf2@28 RpcServerListen@12
        RpcServerUseProtseqEpA@16 RpcServerRegisterIf@12 RpcStringBindingComposeA@24
        RpcBindingFromStringBindingA@8 RpcStringFreeA@4
        RpcBindingFromStringBindingW@8 RpcBindingFree@4 RpcBindingCopy@8 RpcBindingSetOption@12
        RpcBindingToStringBindingW@8 RpcStringFreeW@4 RpcBindingSetAuthInfoW@24 RpcBindingInqAuthClientW@24
        RpcBindingInqOption@12 RpcMgmtStopServerListening@4 RpcMgmtWaitServerListen@0
        RpcServerUnregisterIf@12 I_RpcGetBuffer@4 I_RpcFreeBuffer@4 I_RpcSendReceive@4)
    if [[ $machine == x64 ]]; then
        kernel=("${kernel[@]%@*}")
        rpc=("${rpc[@]%@*}")
    fi
    printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS "${kernel[@]}" >"$work/kernel32.def"
    printf '%s\n' 'LIBRARY rpcrt4.dll' EXPORTS "${rpc[@]}" >"$work/rpcrt4.def"
    for dll in kernel32 rpcrt4; do
        llvm-dlltool -m "$arch" -k -d "$work/$dll.def" -l "$work/$dll.lib"
    done
    clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fno-stack-protector \
        -Wall -Wextra -Werror -c "$(dirname "$0")/windows_rpc_timeout.c" -o "$work/test.obj"
    lld-link /machine:"$machine" /nodefaultlib /entry:mainCRTStartup /subsystem:console \
        /out:"$out" "$work/test.obj" "$work/kernel32.lib" "$work/rpcrt4.lib"
}
build x86 i686 i386 "$1"
build x64 x86_64 i386:x86-64 "$2"
