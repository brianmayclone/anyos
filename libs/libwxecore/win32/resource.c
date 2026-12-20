// SPDX-License-Identifier: MIT
#include "resource.h"
#define ID(v) ((uintptr_t)(v))
#define ADDR(v) ((void *)(uintptr_t)(v))
DISPATCH_IMPORT uintptr_t __stdcall GetModuleHandleW(const u16 *);
static uintptr_t image(void) { return GetModuleHandleW(NULL); }
#ifdef _M_IX86
static uintptr_t WxeFindResource(uintptr_t module, uintptr_t kind, uintptr_t key, u32 *len) {
    return wxe_call(0x2a2, module, kind, key, U(len));
}
#else
DISPATCH_IMPORT uintptr_t WxeFindResource(uintptr_t, uintptr_t, uintptr_t, u32 *);
#include "imagehlp.h"
#endif

typedef void *ResourceData;
static Resource resources[512];
static u32 table_lock;

static Resource *resource(uintptr_t base, Resource *r) {
    if (!base)
        base = image();
    if (ID(r) < ID(resources) || ID(r) >= ID(resources + 512) || (ID(r) - ID(resources)) % sizeof *r ||
        !__atomic_load_n(&r->address, __ATOMIC_ACQUIRE) || base != r->module) {
        SetLastError(6);
        return NULL;
    }
    return r;
}
static uintptr_t identifier(const u16 *s) {
    if (ID(s) <= 65535 || *s != '#')
        return ID(s);
    unsigned n = 0;
    for (++s; *s; s++) {
        if (*s < '0' || *s > '9')
            return UINTPTR_MAX;
        n = n * 10 + *s - '0';
        if (n > 65535)
            return UINTPTR_MAX;
    }
    return n;
}
static ResourceHandle find_resource(uintptr_t module, const u16 *name, const u16 *type, u16 language) {
    if (!module)
        module = image();
    u32 len = 0;
    uintptr_t kind = identifier(type), key = identifier(name);
    if (key == UINTPTR_MAX || kind == UINTPTR_MAX) {
        SetLastError(87);
        return NULL;
    }
    uintptr_t address;
#ifdef _M_IX86
    if (language) {
        u32 request[2] = {0, language};
        address = wxe_call(0x30e, module, kind, key, U(request));
        len = request[0];
    } else
#endif
    {
        address = WxeFindResource(module, kind, key, &len);
    }
    if (!address || !len || address > UINTPTR_MAX - len) {
        SetLastError(language ? 1815 : 1814);
        return NULL;
    }
    while (__atomic_exchange_n(&table_lock, 1, __ATOMIC_ACQUIRE))
        __asm__ volatile("pause");
    for (unsigned i = 0; i < 512; i++) {
        Resource *r = &resources[i];
        if (!r->address) {
            r->module = module;
            r->length = len;
            __atomic_store_n(&r->address, address, __ATOMIC_RELEASE);
        }
        if (r->address == address && r->module == module && r->length == len) {
            __atomic_store_n(&table_lock, 0, __ATOMIC_RELEASE);
            return r;
        }
    }
    __atomic_store_n(&table_lock, 0, __ATOMIC_RELEASE);
    SetLastError(8);
    return NULL;
}
DISPATCH_IMPORT int __stdcall MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
ResourceHandle WIN(FindResourceW, 12) FindResourceW(uintptr_t module, const u16 *name, const u16 *type) {
    return find_resource(module, name, type, 0);
}
#ifdef _M_IX86
ResourceHandle WIN(FindResourceExW, 16)
FindResourceExW(uintptr_t module, const u16 *type, const u16 *name, u16 language) {
    return find_resource(module, name, type, language);
}
#endif
ResourceHandle WIN(FindResourceA, 12) FindResourceA(uintptr_t module, const char *name, const char *type) {
    u16 label[256], kind[256];
    if (ID(name) > 65535 && !MultiByteToWideChar(0, 0, name, -1, label, 256))
        return NULL;
    if (ID(type) > 65535 && !MultiByteToWideChar(0, 0, type, -1, kind, 256))
        return NULL;
    return FindResourceW(module, ID(name) > 65535 ? label : ADDR(name), ID(type) > 65535 ? kind : ADDR(type));
}
u32 WIN(SizeofResource, 8) SizeofResource(uintptr_t module, Resource *r) {
    return resource(module, r) ? r->length : 0;
}
ResourceData WIN(LoadResource, 8) LoadResource(uintptr_t module, Resource *r) {
    return resource(module, r) ? ADDR(r->address) : NULL;
}
ResourceData WIN(LockResource, 4) LockResource(void *address) {
    for (unsigned i = 0; i < 512; i++) {
        uintptr_t ptr = __atomic_load_n(&resources[i].address, __ATOMIC_ACQUIRE);
        if (!ptr)
            break;
        if (ptr == ID(address))
            return address;
    }
    SetLastError(6);
    return NULL;
}
