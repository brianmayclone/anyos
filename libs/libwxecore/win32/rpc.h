// SPDX-License-Identifier: MIT
// RPC message ABI shared by the WXE local transport and MIDL dispatch.
#pragma once
#include <stddef.h>
#include <stdint.h>

typedef struct {
    uint8_t uuid[16];
    uint16_t major, minor;
} WxeRpcSyntax;
typedef WxeRpcSyntax RPC_SYNTAX_IDENTIFIER;

typedef struct {
    uintptr_t Handle;
    uint32_t DataRepresentation;
    void *Buffer;
    uint32_t BufferLength;
    uint32_t ProcNum;
    WxeRpcSyntax *TransferSyntax;
    void *RpcInterfaceInformation;
    void *ReservedForRuntime;
    void *ManagerEpv;
    void *ImportContext;
    uint32_t RpcFlags;
} RPC_MESSAGE;

typedef void (__stdcall *RPC_DISPATCH_FUNCTION)(RPC_MESSAGE *);
typedef struct {
    uint32_t DispatchTableCount;
    RPC_DISPATCH_FUNCTION *DispatchTable;
    intptr_t Reserved;
} RPC_DISPATCH_TABLE;

typedef struct {
    uint32_t Length;
    WxeRpcSyntax InterfaceId;
    WxeRpcSyntax TransferSyntax;
    RPC_DISPATCH_TABLE *DispatchTable;
    uint32_t RpcProtseqEndpointCount;
    void *RpcProtseqEndpoint;
    void *DefaultManagerEpv;
    const void *InterpreterInfo;
    uint32_t Flags;
} RPC_SERVER_INTERFACE;

_Static_assert(sizeof(WxeRpcSyntax) == 20, "RPC syntax ABI");
_Static_assert(sizeof(RPC_MESSAGE) == (sizeof(void *) == 8 ? 80 : 44), "RPC message ABI");
_Static_assert(sizeof(RPC_SERVER_INTERFACE) == (sizeof(void *) == 8 ? 96 : 68), "RPC interface ABI");

enum { WXE_RPC_MAX_BYTES = 256 * 1024 };
enum { WXE_COM_REFERENCE = 140 }; // an object in a message, see remote.h
void *wxe_rpc_alloc(uint32_t bytes);
void wxe_rpc_free(void *ptr);
// On success the client owns *output and must call wxe_rpc_free on it.
uint32_t wxe_rpc_call(uintptr_t binding, const WxeRpcSyntax *iid, uint32_t proc,
                      const void *input, uint32_t input_size, void **output, uint32_t *output_size);
uint32_t __stdcall I_RpcGetBuffer(RPC_MESSAGE *msg);
uint32_t __stdcall I_RpcFreeBuffer(RPC_MESSAGE *msg);
// Report an RPC fault to the caller without returning a successful reply.
void wxe_rpc_fault(RPC_MESSAGE *msg, uint32_t status);
