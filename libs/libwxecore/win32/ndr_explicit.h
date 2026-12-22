// SPDX-License-Identifier: MIT
// Win32 MIDL ABI used by explicit (non-interpreted) NDR32 stubs.
#pragma once
#include "rpc.h"
#include "dispatcher.h"

typedef struct {
    const RPC_SERVER_INTERFACE *RpcInterfaceInformation;
    void *(__stdcall *pfnAllocate)(size_t);
    void (__stdcall *pfnFree)(void *);
    const void *implicit, *rundown, *generic, *expr, *xmit;
    const uint8_t *pFormatTypes;
    int32_t fCheckBounds;
    uint32_t Version;
    const void *pMallocFreeStruct;
    int32_t MIDLVersion;
    const void *CommFaultOffsets, *aUserMarshalQuadruple, *NotifyRoutineTable;
    uintptr_t mFlags;
    const void *CsRoutineTables, *ProxyServerInfo, *pExprInfo;
} MIDL_STUB_DESC;

typedef struct {
    RPC_MESSAGE *RpcMsg;
    uint8_t *Buffer, *BufferStart, *BufferEnd, *BufferMark;
    uint32_t BufferLength, MemorySize;
    uint8_t *Memory;
    uint8_t IsClient, Pad;
    uint16_t uFlags2;
    int32_t ReuseBuffer;
    void *pAllocAllNodesContext, *pPointerQueueState;
    int32_t IgnoreEmbeddedPointers;
    uint8_t *PointerBufferMark;
    uint8_t CorrDespIncrement, uFlags;
    uint16_t UniquePtrCount;
    uintptr_t MaxCount;
    uint32_t Offset, ActualCount;
    void *(__stdcall *pfnAllocate)(size_t);
    void (__stdcall *pfnFree)(void *);
    uint8_t *StackTop, *pPresentedType, *pTransmitType;
    uintptr_t SavedHandle;
    const MIDL_STUB_DESC *StubDesc;
    void *FullPtrXlatTables;
    uint32_t FullPtrRefId, PointerLength;
    unsigned reservedLow:9, fBufferValid:1, reservedHigh:22;
    uint32_t dwDestContext;
    void *pvDestContext, *SavedContextHandles;
    int32_t ParamNumber;
    void *pRpcChannelBuffer, *pArrayInfo, *SizePtrCountArray, *SizePtrOffsetArray;
    void *SizePtrLengthArray, *pArgQueue;
    uint32_t dwStubPhase;
    // Newer MIDL versions extend the common prefix. Never write these
    // fields on behalf of an older generated caller.
    uintptr_t extension[15];
} MIDL_STUB_MESSAGE;

_Static_assert(offsetof(MIDL_STUB_MESSAGE, BufferLength) == 20, "NDR32 buffer size");
_Static_assert(offsetof(MIDL_STUB_MESSAGE, pfnAllocate) == 72, "NDR32 allocator");
_Static_assert(offsetof(MIDL_STUB_MESSAGE, StubDesc) == 96, "NDR32 descriptor");
_Static_assert(offsetof(MIDL_STUB_MESSAGE, dwDestContext) == 116, "NDR32 flags");

void __stdcall RpcRaiseException(uint32_t);
static inline void wxe_ndr_raise(uint32_t status) { RpcRaiseException(status); }

// On the server I_RpcGetBuffer replaces the RPC message's input buffer
// with its output allocation. Generated code resets Buffer, not BufferStart.
static inline int wxe_ndr_fits(const MIDL_STUB_MESSAGE *s, uint32_t n) {
    if (!s || !s->RpcMsg || !s->RpcMsg->Buffer || !s->Buffer) return 0;
    uintptr_t start = (uintptr_t)s->RpcMsg->Buffer, pos = (uintptr_t)s->Buffer;
    uint32_t size = s->RpcMsg->BufferLength;
    return size <= WXE_RPC_MAX_BYTES && size <= UINTPTR_MAX - start &&
           pos >= start && pos - start <= size && n <= size - (pos - start);
}

void __stdcall NdrClientInitializeNew(RPC_MESSAGE *, MIDL_STUB_MESSAGE *, const MIDL_STUB_DESC *, uint32_t);
uint8_t *__stdcall NdrServerInitializeNew(RPC_MESSAGE *, MIDL_STUB_MESSAGE *, const MIDL_STUB_DESC *);
uint8_t *__stdcall NdrGetBuffer(MIDL_STUB_MESSAGE *, uint32_t, uintptr_t);
uint8_t *__stdcall NdrSendReceive(MIDL_STUB_MESSAGE *, uint8_t *);
void __stdcall NdrConvert(MIDL_STUB_MESSAGE *, const uint8_t *);
void __stdcall NdrFreeBuffer(MIDL_STUB_MESSAGE *);
