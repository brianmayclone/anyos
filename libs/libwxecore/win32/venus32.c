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
void *WIN(WxeVirglOpen, 0) WxeVirglOpen(void) { return PTR(wxe_call(0x177, 0, 0, 0, 0)); }
