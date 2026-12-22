// SPDX-License-Identifier: MIT
// PE32 access to the Venus renderer for an optional 32-bit Vulkan driver.
// These private USER32 exports use cdecl like their Win64 counterparts. All
// tokens and mappings returned to a PE32 process fit in 32 bits.
#include "runtime.h"

enum { CAPS = 0x179, EXPORT = 0x181, IMPORT = 0x182, SEMAPHORE = 0x183, INSTANCE = 0x187, OP_IMPORT = 6 };

CRT u32 WxeVenusCaps(u32 *out, u32 bytes) { return wxe_call(CAPS, U(out), bytes, 0, 0); }
CRT u32 WxeVenusSemaphore(u32 handle) { return wxe_call(SEMAPHORE, handle, 0, 0, 0); }

// The service stores a 64-bit address. Narrow it for the caller's pointer.
static u32 import(u32 service, u32 handle, u32 bytes, u32 *address, u32 instance, u32 op) {
    if (!address) return 0;
    uint64_t wide = 0;
    u32 resource = wxe_call8(service, handle, bytes, U(&wide), instance, op, 0, 0, 0);
    if (!resource || wide > UINT32_MAX) return 0;
    *address = (u32)wide;
    return resource;
}
CRT u32 WxeVenusInstance(u32 a, u32 b, u32 c, u32 instance, u32 op) {
    if (op == OP_IMPORT) return import(INSTANCE, a, b, PTR(c), instance, op);
    return wxe_call8(INSTANCE, a, b, c, instance, op, 0, 0, 0);
}
CRT u32 WxeVenusExport(u32 memory, u32 bytes, u32 mapped) { return wxe_call(EXPORT, memory, bytes, mapped, 0); }
CRT u32 WxeVenusImport(u32 handle, u32 bytes, u32 *address) { return import(IMPORT, handle, bytes, address, 0, 0); }

// Shared-memory rings to this process's private VirGL renderer, or NULL.
// The service answers once per process. Direct3DCreate9 asks early to find
// out whether a renderer exists and leaves the rings for its provider.
static u32 virgl_rings;
int wxe_virgl_ready(void) {
    u32 rings = wxe_call(0x177, 0, 0, 0, 0);
    if (rings) __atomic_store_n(&virgl_rings, rings, __ATOMIC_RELEASE);
    return rings != 0;
}
void *WIN(WxeVirglOpen, 0) WxeVirglOpen(void) {
    u32 rings = __atomic_exchange_n(&virgl_rings, 0, __ATOMIC_ACQ_REL);
    return PTR(rings ? rings : wxe_call(0x177, 0, 0, 0, 0));
}
