// SPDX-License-Identifier: MIT
// PE32 has no DXGI adapters. The Vulkan loader calls the factory function
// without a null check, because the system DLL always exists on Windows.
#include "runtime.h"
enum { UNSUPPORTED = 0x887a0004u, INVALID_CALL = 0x887a0001u };
static u32 factory(void **out) {
    if (!out) return INVALID_CALL;
    *out = NULL;
    return UNSUPPORTED;
}
u32 WIN(CreateDXGIFactory, 8) CreateDXGIFactory(const void *iid, void **out) {
    (void)iid;
    return factory(out);
}
u32 WIN(CreateDXGIFactory1, 8) CreateDXGIFactory1(const void *iid, void **out) {
    (void)iid;
    return factory(out);
}
u32 WIN(CreateDXGIFactory2, 12) CreateDXGIFactory2(u32 flags, const void *iid, void **out) {
    (void)flags;
    (void)iid;
    return factory(out);
}
