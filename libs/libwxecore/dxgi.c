// SPDX-License-Identifier: MIT
// Win64 DXGI discovery. The WXE software Direct2D renderer is not a D3D
// device. Until a device provider is registered the adapter list is empty.
#include <stdint.h>
#include <stddef.h>

typedef uint32_t Hr;
typedef struct { uint32_t a; uint16_t b, c; uint8_t d[8]; } Guid;
typedef struct {
    const void *const *methods;
    unsigned refs;
} Factory;

__declspec(dllimport) uintptr_t GetProcessHeap(void);
__declspec(dllimport) void *HeapAlloc(uintptr_t, unsigned, size_t);
__declspec(dllimport) int HeapFree(uintptr_t, unsigned, void *);

enum {
    POINTER = 0x80004003, NO_INTERFACE = 0x80004002, NO_MEMORY = 0x8007000e,
    INVALID_CALL = 0x887a0001, NOT_FOUND = 0x887a0002, UNSUPPORTED = 0x887a0004,
};
static const Guid unknown = {0,0,0,{0xc0,0,0,0,0,0,0,0x46}};
static const Guid object = {0xaec22fb8,0x76f3,0x4639,{0x9b,0xe0,0x28,0xeb,0x43,0xa6,0x7a,0x2e}};
static const Guid factory = {0x7b7166ec,0x21c7,0x44ae,{0xb2,0x1a,0xc9,0xae,0x32,0x1a,0xe3,0x69}};
static const Guid factory1 = {0x770aae78,0xf26f,0x4dba,{0xa8,0x29,0x25,0x3c,0x83,0xd1,0xb3,0x87}};
static int matches(const Guid *a, const Guid *b) {
    return !__builtin_memcmp(a, b, sizeof(*a));
}
static unsigned retain(Factory *f) {
    return __atomic_add_fetch(&f->refs, 1, __ATOMIC_RELAXED);
}
static unsigned release(Factory *f) {
    unsigned n = __atomic_sub_fetch(&f->refs, 1, __ATOMIC_ACQ_REL);
    if (!n) HeapFree(GetProcessHeap(), 0, f);
    return n;
}
static Hr query(Factory *f, const Guid *iid, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!iid) return POINTER;
    if (!matches(iid, &unknown) && !matches(iid, &object) &&
        !matches(iid, &factory) && !matches(iid, &factory1))
        return NO_INTERFACE;
    retain(f);
    *out = f;
    return 0;
}
static Hr private_data(Factory *f, const Guid *id, unsigned size, const void *data) {
    (void)f; (void)id; (void)size; (void)data;
    return UNSUPPORTED;
}
static Hr private_interface(Factory *f, const Guid *id, void *data) {
    return private_data(f, id, sizeof(data), data);
}
static Hr read_data(Factory *f, const Guid *id, unsigned *size, void *data) {
    (void)f; (void)data;
    if (!size || !id) return INVALID_CALL;
    *size = 0;
    return NOT_FOUND;
}
static Hr parent(Factory *f, const Guid *id, void **out) {
    (void)f; (void)id;
    if (!out) return INVALID_CALL;
    *out = NULL;
    return NO_INTERFACE;
}
static Hr enumerate(Factory *f, unsigned index, void **out) {
    (void)f; (void)index;
    if (!out) return INVALID_CALL;
    *out = NULL;
    return NOT_FOUND;
}
static Hr associate(Factory *f, uintptr_t hwnd, unsigned flags) {
    (void)f; (void)hwnd; (void)flags;
    return UNSUPPORTED;
}
static Hr association(Factory *f, uintptr_t *out) {
    (void)f;
    if (!out) return INVALID_CALL;
    *out = 0;
    return 0;
}
static Hr software(Factory *f, uintptr_t module, void **out) {
    (void)f; (void)module;
    if (!out) return INVALID_CALL;
    *out = NULL;
    return UNSUPPORTED;
}
static Hr swapchain(Factory *f, void *device, void *desc, void **out) {
    (void)device; (void)desc;
    return software(f, 0, out);
}
static int current(Factory *f) {
    (void)f;
    return 1; // No hotplug-capable adapter provider in WXE yet.
}
static const void *const methods[] = {
    query, retain, release, private_data, private_interface, read_data, parent,
    enumerate, associate, association, swapchain, software, enumerate, current
};

__declspec(dllexport) Hr CreateDXGIFactory1(const Guid *id, void **out) {
    if (!out) return INVALID_CALL;
    *out = NULL;
    if (!id) return INVALID_CALL;
    Factory *f = HeapAlloc(GetProcessHeap(), 0, sizeof(*f));
    if (!f) return NO_MEMORY;
    *f = (Factory){methods, 1};
    Hr hr = query(f, id, out);
    release(f);
    return hr;
}
