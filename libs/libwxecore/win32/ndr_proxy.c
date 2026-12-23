// SPDX-License-Identifier: MIT
// Entry points of COM proxy and stub code. Programs with their own proxies
// import them even if every object lives in the calling process. Calls that
// would have to cross an apartment or a process raise RPC_S_CANNOT_SUPPORT.
#include "runtime.h"
void __stdcall RpcRaiseException(u32 status);

typedef int(__stdcall *Query)(void *, const void *, void **);
typedef u32(__stdcall *Count)(void *);
int WIN(IUnknown_QueryInterface_Proxy, 12) IUnknown_QueryInterface_Proxy(void *object, const void *id, void **out) {
    return (*(Query **)object)[0](object, id, out);
}
u32 WIN(IUnknown_AddRef_Proxy, 4) IUnknown_AddRef_Proxy(void *object) { return (*(Count **)object)[1](object); }
u32 WIN(IUnknown_Release_Proxy, 4) IUnknown_Release_Proxy(void *object) { return (*(Count **)object)[2](object); }

// An exception code becomes the HRESULT of the failed call.
u32 WIN(NdrProxyErrorHandler, 4) NdrProxyErrorHandler(u32 code) {
    return code & 0x80000000u ? code : 0x80070000u | (code & 0xffff);
}
// No class of the calling module is reachable through marshalling.
u32 WIN(NdrDllGetClassObject, 24) NdrDllGetClassObject(const void *id, const void *interface, void **out,
                                                       const void **files, const void *own, void *factory) {
    (void)id, (void)interface, (void)files, (void)own, (void)factory;
    if (out) *out = 0;
    return 0x80040111; // CLASS_E_CLASSNOTAVAILABLE
}
u32 WIN(CoRegisterPSClsid, 8) CoRegisterPSClsid(const void *id, const void *clsid) {
    return id && clsid ? 0x80004001u : 0x80070057u; // E_NOTIMPL, E_INVALIDARG
}

#define REMOTE(name) __declspec(noreturn) void WIN(name, 0) name(void) { RpcRaiseException(1764); __builtin_unreachable(); }
REMOTE(CStdStubBuffer_QueryInterface)
REMOTE(CStdStubBuffer_AddRef)
REMOTE(CStdStubBuffer_Connect)
REMOTE(CStdStubBuffer_Disconnect)
REMOTE(CStdStubBuffer_Invoke)
REMOTE(CStdStubBuffer_IsIIDSupported)
REMOTE(CStdStubBuffer_CountRefs)
REMOTE(CStdStubBuffer_DebugServerQueryInterface)
REMOTE(CStdStubBuffer_DebugServerRelease)
REMOTE(NdrCStdStubBuffer_Release)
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
