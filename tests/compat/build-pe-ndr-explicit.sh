#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess@4 >"$work/kernel32.def"
printf '%s\n' 'LIBRARY rpcrt4.dll' EXPORTS RpcServerUseProtseqEpA@16 RpcServerRegisterIf@12 \
    RpcServerListen@12 RpcBindingFromStringBindingA@8 RpcBindingFree@4 RpcMgmtStopServerListening@4 \
    RpcMgmtWaitServerListen@0 RpcServerUnregisterIf@12 I_RpcGetBuffer@4 I_RpcSendReceive@4 NdrClientInitializeNew@16 \
    NdrServerInitializeNew@12 NdrGetBuffer@12 NdrSendReceive@8 NdrFreeBuffer@4 \
    NdrConformantStringBufferSize@12 NdrConformantStringMarshall@12 NdrConformantStringUnmarshall@16 \
    NdrPointerBufferSize@12 NdrPointerMarshall@12 NdrPointerFree@12 \
    >"$work/rpcrt4.def"
for dll in kernel32 rpcrt4; do
    llvm-dlltool -m i386 -k -d "$work/$dll.def" -l "$work/$dll.lib"
done
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_ndr_explicit.c" -o "$work/test.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console \
    /out:"${1:?output executable}" "$work/test.obj" "$work/kernel32.lib" "$work/rpcrt4.lib"
