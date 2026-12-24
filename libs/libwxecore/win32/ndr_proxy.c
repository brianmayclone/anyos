// SPDX-License-Identifier: MIT
// Entry points of COM proxy and stub code. Programs with their own proxies
// import them even if every object lives in the calling process. Calls that
// would have to cross an apartment or a process raise RPC_S_CANNOT_SUPPORT.
#include "runtime.h"
void __stdcall RpcRaiseException(u32 status);

// An exception code becomes the HRESULT of the failed call.
u32 WIN(NdrProxyErrorHandler, 4) NdrProxyErrorHandler(u32 code) {
    return code & 0x80000000u ? code : 0x80070000u | (code & 0xffff);
}
u32 WIN(CoRegisterPSClsid, 8) CoRegisterPSClsid(const void *id, const void *clsid) {
    return id && clsid ? 0x80004001u : 0x80070057u; // E_NOTIMPL, E_INVALIDARG
}

#define REMOTE(name) __declspec(noreturn) void WIN(name, 0) name(void) { RpcRaiseException(1764); __builtin_unreachable(); }
REMOTE(NdrCStdStubBuffer2_Release)
REMOTE(NdrStubForwardingFunction)
REMOTE(NdrClearOutParameters)
REMOTE(NdrInterfacePointerBufferSize)
REMOTE(NdrInterfacePointerFree)
REMOTE(NdrInterfacePointerMarshall)
REMOTE(NdrInterfacePointerUnmarshall)
REMOTE(NdrPointerUnmarshall)
REMOTE(NdrProxyInitialize)
REMOTE(NdrProxyGetBuffer)
REMOTE(NdrProxyFreeBuffer)
REMOTE(NdrProxySendReceive)
REMOTE(NdrSimpleStructBufferSize)
REMOTE(NdrSimpleStructMarshall)
REMOTE(NdrSimpleStructUnmarshall)
REMOTE(NdrSimpleTypeMarshall)
REMOTE(NdrSimpleTypeUnmarshall)
REMOTE(NdrStubInitialize)
REMOTE(NdrStubGetBuffer)
REMOTE(NdrUserMarshalBufferSize)
REMOTE(NdrUserMarshalFree)
REMOTE(NdrUserMarshalMarshall)
REMOTE(NdrUserMarshalUnmarshall)
REMOTE(BSTR_UserSize)
REMOTE(BSTR_UserMarshal)
REMOTE(BSTR_UserUnmarshal)
REMOTE(BSTR_UserFree)
REMOTE(VARIANT_UserSize)
REMOTE(VARIANT_UserMarshal)
REMOTE(VARIANT_UserUnmarshal)
REMOTE(VARIANT_UserFree)
REMOTE(LPSAFEARRAY_UserSize)
REMOTE(LPSAFEARRAY_UserMarshal)
REMOTE(LPSAFEARRAY_UserUnmarshal)
REMOTE(LPSAFEARRAY_UserFree)
