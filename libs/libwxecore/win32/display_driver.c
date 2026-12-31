// SPDX-License-Identifier: MIT
// gdi32 entry points that talk to a Windows display driver, for PE32 and PE32+.
// The kernel checks and serves them, see drivers/nt/wddm/user.rs. Without such
// a driver they refuse with an NTSTATUS, and libraries that ask one for vendor
// data take their default.
#include "dispatcher.h"
enum { INVALID_PARAMETER = 0xc000000du, NOT_SUPPORTED = 0xc00000bbu };

// In the order of the kernel, the position is the number of the call.
#define CALLS(X) \
    X(OpenAdapterFromLuid) \
    X(CloseAdapter) \
    X(EnumAdapters) \
    X(EnumAdapters2) \
    X(QueryAdapterInfo) \
    X(Escape)

#ifdef _M_IX86
static u32 kernel(u32 call, void *data) { return wxe_call(0x343, call, U(data), 0, 0); }
#else
DISPATCH_IMPORT u32 WxeDisplayDriver(u32, void *);
static u32 kernel(u32 call, void *data) { return WxeDisplayDriver(call, data); }
#endif
#define NUMBER(name) CALL_##name,
enum { CALLS(NUMBER) };
#define ENTRY(name) u32 WIN(D3DKMT##name, 4) D3DKMT##name(void *data) { return kernel(CALL_##name, data); }
CALLS(ENTRY)

typedef struct { uintptr_t dc; u32 adapter, luid[2], source; } OpenFromDc; // D3DKMT_OPENADAPTERFROMHDC
u32 WIN(D3DKMTOpenAdapterFromHdc, 4) D3DKMTOpenAdapterFromHdc(OpenFromDc *open) {
    if (!open || !open->dc) return INVALID_PARAMETER;
    open->adapter = open->luid[0] = open->luid[1] = open->source = 0;
    return NOT_SUPPORTED;
}
