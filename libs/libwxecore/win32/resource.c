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

#ifdef _M_IX86
u32 __stdcall GetLastError(void);
u32 __stdcall CreateFileW(const u16 *, u32, u32, const u32 *, u32, u32, u32);
u32 __stdcall CreateFileA(const char *, u32, u32, const u32 *, u32, u32, u32);
u32 __stdcall CreateFileMappingW(u32, const u32 *, u32, u32, u32, const u16 *);
void *__stdcall MapViewOfFile(u32, u32, u32, u32, u32);
int __stdcall UnmapViewOfFile(const void *);

// The loader serializes open/close. Only these mappings may be released
// through FreeLibrary, never a caller's arbitrary tagged view.
static u32 datafiles[128];
static unsigned datafile_slot(u32 handle) {
    for (unsigned i = 0; i < 128; ++i)
        if (__atomic_load_n(&datafiles[i], __ATOMIC_ACQUIRE) == handle) return i;
    return 128;
}
u32 wxe_open_datafile(const void *path, int wide) {
    unsigned slot = datafile_slot(0);
    if (slot == 128) {
        SetLastError(8);
        return 0;
    }
    u32 file = wide ? CreateFileW(path, 0x80000000, 7, NULL, 3, 0, 0)
                    : CreateFileA(path, 0x80000000, 7, NULL, 3, 0, 0);
    if (file == UINT32_MAX) return 0;
    // SEC_IMAGE_NO_EXECUTE | PAGE_READONLY keeps the existing RVA-based
    // kernel resource reader usable for dialogs, strings and FindResource.
    u32 section = CreateFileMappingW(file, NULL, 0x11000002, 0, 0, NULL);
    u32 view = section ? U(MapViewOfFile(section, 4, 0, 0, 0)) : 0;
    u32 error = GetLastError();
    if (section) CloseHandle(section);
    CloseHandle(file);
    if (!view) {
        SetLastError(error ? error : 193);
        return 0;
    }
    __atomic_store_n(&datafiles[slot], view | 1, __ATOMIC_RELEASE);
    return view | 1;
}

int wxe_close_datafile(u32 handle) {
    unsigned slot = datafile_slot(handle);
    if (slot == 128) {
        SetLastError(6);
        return 0;
    }
    if (!UnmapViewOfFile(PTR(handle & ~1u))) return 0;
    while (__atomic_exchange_n(&table_lock, 1, __ATOMIC_ACQUIRE))
        __asm__ volatile("pause");
    __atomic_store_n(&datafiles[slot], 0, __ATOMIC_RELEASE);
    for (unsigned i = 0; i < 512; ++i)
        if (resources[i].module == handle)
            __atomic_store_n(&resources[i].address, 0, __ATOMIC_RELEASE);
    __atomic_store_n(&table_lock, 0, __ATOMIC_RELEASE);
    return 1;
}
#endif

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
#ifdef _M_IX86
    if ((module & 3) == 1 && datafile_slot(module) == 128) {
        __atomic_store_n(&table_lock, 0, __ATOMIC_RELEASE);
        SetLastError(6);
        return NULL;
    }
#endif
    Resource *empty = NULL;
    for (unsigned i = 0; i < 512; i++) {
        Resource *r = &resources[i];
        if (!r->address && !empty) empty = r;
        if (r->address == address && r->module == module && r->length == len) {
            __atomic_store_n(&table_lock, 0, __ATOMIC_RELEASE);
            return r;
        }
    }
    if (empty) {
        empty->module = module;
        empty->length = len;
        __atomic_store_n(&empty->address, address, __ATOMIC_RELEASE);
    }
    __atomic_store_n(&table_lock, 0, __ATOMIC_RELEASE);
    if (empty) return empty;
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
#ifdef _M_IX86
// ---- Languages of a resource, read from the directory in the mapped image
typedef struct {
    const uint8_t *data;
    u32 size;
} Directory;
static u32 get32(const uint8_t *p) { return p[0] | p[1] << 8 | p[2] << 16 | (u32)p[3] << 24; }

// Offset of the entry `key` below the directory at `at`, or 0.
static u32 resource_child(Directory d, u32 at, uintptr_t key) {
    if (at > d.size || d.size - at < 16) return 0;
    u32 counts = get32(d.data + at + 12), all = (counts & 0xffff) + (counts >> 16);
    if (all > (d.size - at - 16) / 8) return 0;
    for (u32 i = 0; i < all; ++i) {
        const uint8_t *entry = d.data + at + 16 + i * 8;
        u32 name = get32(entry), next = get32(entry + 4);
        if (!(next >> 31)) continue;
        next &= 0x7fffffff;
        if (!(name >> 31)) {
            if (key <= 65535 && name == key) return next;
            continue;
        }
        name &= 0x7fffffff;
        if (key <= 65535 || name > d.size - 2) continue;
        u32 units = d.data[name] | d.data[name + 1] << 8, n = 0;
        if (units > (d.size - name - 2) / 2) continue;
        const u16 *want = ADDR(key);
        for (; n < units && want[n]; ++n) {
            u16 c = (u16)(d.data[name + 2 + n * 2] | d.data[name + 3 + n * 2] << 8), w = want[n];
            if (c >= 'a' && c <= 'z') c -= 32;
            if (w >= 'a' && w <= 'z') w -= 32;
            if (c != w) break;
        }
        if (n == units && !want[n]) return next;
    }
    return 0;
}
typedef int(__stdcall *EnumLanguages)(uintptr_t, const void *, const void *, u16, intptr_t);
static int enum_languages(uintptr_t module, const u16 *type, const u16 *name, const void *kind, const void *label,
                          EnumLanguages call, intptr_t data) {
    uintptr_t base = (module ? module : image()) & ~(uintptr_t)3, t = identifier(type), n = identifier(name);
    if (!call || t == UINTPTR_MAX || n == UINTPTR_MAX) {
        SetLastError(87);
        return 0;
    }
    // The kernel checks the handle and that the resource exists.
    if (!find_resource(module, name, type, 0)) return 0;
    const uint8_t *header = (const uint8_t *)ADDR(base) + get32((const uint8_t *)ADDR(base) + 60) + 24;
    const uint8_t *entry = header + (header[1] == 2 ? 128 : 112);
    Directory d = {(const uint8_t *)ADDR(base) + get32(entry), get32(entry + 4)};
    u32 at = resource_child(d, 0, t);
    at = at ? resource_child(d, at, n) : 0;
    if (!at || at > d.size || d.size - at < 16) {
        SetLastError(1814);
        return 0;
    }
    u32 counts = get32(d.data + at + 12), all = (counts & 0xffff) + (counts >> 16);
    if (all > (d.size - at - 16) / 8) return 0;
    for (u32 i = 0; i < all; ++i)
        if (!call(module, kind, label, (u16)get32(d.data + at + 16 + i * 8), data)) return 0;
    return 1;
}
int WIN(EnumResourceLanguagesW, 20)
EnumResourceLanguagesW(uintptr_t module, const u16 *type, const u16 *name, EnumLanguages call, intptr_t data) {
    return enum_languages(module, type, name, type, name, call, data);
}
int WIN(EnumResourceLanguagesA, 20)
EnumResourceLanguagesA(uintptr_t module, const char *type, const char *name, EnumLanguages call, intptr_t data) {
    u16 kind[256], label[256];
    if ((ID(type) > 65535 && !MultiByteToWideChar(0, 0, type, -1, kind, 256)) ||
        (ID(name) > 65535 && !MultiByteToWideChar(0, 0, name, -1, label, 256)))
        return 0;
    return enum_languages(module, ID(type) > 65535 ? kind : ADDR(type), ID(name) > 65535 ? label : ADDR(name), type,
                          name, call, data);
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
#ifdef _M_IX86
ResourceHandle WIN(FindResourceExA, 16)
FindResourceExA(uintptr_t module, const char *type, const char *name, u16 language) {
    u16 label[256], kind[256];
    if ((ID(name) > 65535 && !MultiByteToWideChar(0, 0, name, -1, label, 256)) ||
        (ID(type) > 65535 && !MultiByteToWideChar(0, 0, type, -1, kind, 256)))
        return NULL;
    return find_resource(module, ID(name) > 65535 ? label : ADDR(name),
                         ID(type) > 65535 ? kind : ADDR(type), language);
}
#endif
u32 WIN(SizeofResource, 8) SizeofResource(uintptr_t module, Resource *r) {
    return resource(module, r) ? r->length : 0;
}
ResourceData WIN(LoadResource, 8) LoadResource(uintptr_t module, Resource *r) {
    return resource(module, r) ? ADDR(r->address) : NULL;
}
ResourceData WIN(LockResource, 4) LockResource(void *address) {
    for (unsigned i = 0; i < 512; i++) {
        uintptr_t ptr = __atomic_load_n(&resources[i].address, __ATOMIC_ACQUIRE);
        if (ptr && ptr == ID(address))
            return address;
    }
    SetLastError(6);
    return NULL;
}
