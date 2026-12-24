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
DISPATCH_IMPORT uintptr_t WxeFindResourceLanguage(uintptr_t, uintptr_t, uintptr_t, u32 *);
#include "imagehlp.h"
#endif

typedef void *ResourceData;
static Resource resources[512];
static u32 table_lock;

DISPATCH_IMPORT u32 __stdcall GetLastError(void);
DISPATCH_IMPORT uintptr_t __stdcall CreateFileW(const u16 *, u32, u32, const void *, u32, u32, uintptr_t);
DISPATCH_IMPORT uintptr_t __stdcall CreateFileMappingW(uintptr_t, const void *, u32, u32, u32, const u16 *);
DISPATCH_IMPORT void *__stdcall MapViewOfFile(uintptr_t, u32, u32, u32, size_t);
DISPATCH_IMPORT int __stdcall UnmapViewOfFile(const void *);
DISPATCH_IMPORT int __stdcall CloseHandle(uintptr_t);
DISPATCH_IMPORT int __stdcall MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
static u32 get32(const uint8_t *p) { return p[0] | p[1] << 8 | p[2] << 16 | (u32)p[3] << 24; }

// The loader serializes open/close. Only these mappings may be released
// through FreeLibrary, never a caller's arbitrary tagged view.
static uintptr_t datafiles[128];
static unsigned datafile_slot(uintptr_t handle) {
    for (unsigned i = 0; i < 128; ++i)
        if (__atomic_load_n(&datafiles[i], __ATOMIC_ACQUIRE) == handle) return i;
    return 128;
}
// Maps a program or library without its code ever running. As on Windows, bit
// 0 of the handle marks a file as it is on disk, bit 1 the layout of an image.
enum { AS_DATAFILE = 2, AS_IMAGE_RESOURCE = 0x20, AS_DATAFILE_EXCLUSIVE = 0x40 };
uintptr_t wxe_open_datafile(const void *path, int wide, u32 flags) {
    u16 name[1024];
    unsigned slot = datafile_slot(0);
    if (slot == 128) {
        SetLastError(8);
        return 0;
    }
    if (!wide && !MultiByteToWideChar(0, 0, path, -1, name, 1024)) return 0;
    const int as_image = (flags & AS_IMAGE_RESOURCE) != 0;
    uintptr_t file = CreateFileW(wide ? path : name, 0x80000000, flags & AS_DATAFILE_EXCLUSIVE ? 1 : 7, NULL, 3, 0, 0);
    if (file == UINTPTR_MAX) return 0;
    // SEC_IMAGE_NO_EXECUTE | PAGE_READONLY, or PAGE_READONLY alone
    uintptr_t section = CreateFileMappingW(file, NULL, as_image ? 0x11000002 : 2, 0, 0, NULL);
    const uint8_t *view = section ? MapViewOfFile(section, 4, 0, 0, 0) : NULL;
    u32 error = GetLastError();
    if (section) CloseHandle(section);
    CloseHandle(file);
    if (!view) {
        SetLastError(error ? error : 193);
        return 0;
    }
    const u32 at = view[0] == 'M' && view[1] == 'Z' ? get32(view + 60) : 0;
    if (!at || at > 0xe00 || get32(view + at) != 0x4550) { // The first page always exists.
        UnmapViewOfFile(view);
        SetLastError(193); // ERROR_BAD_EXE_FORMAT
        return 0;
    }
    const uintptr_t handle = ID(view) | (as_image ? 2 : 1);
    __atomic_store_n(&datafiles[slot], handle, __ATOMIC_RELEASE);
    return handle;
}

int wxe_close_datafile(uintptr_t handle) {
    unsigned slot = datafile_slot(handle);
    if (slot == 128) {
        SetLastError(6);
        return 0;
    }
    if (!UnmapViewOfFile(ADDR(handle & ~(uintptr_t)3))) return 0;
    while (__atomic_exchange_n(&table_lock, 1, __ATOMIC_ACQUIRE))
        __asm__ volatile("pause");
    __atomic_store_n(&datafiles[slot], 0, __ATOMIC_RELEASE);
    for (unsigned i = 0; i < 512; ++i)
        if (resources[i].module == handle)
            __atomic_store_n(&resources[i].address, 0, __ATOMIC_RELEASE);
    __atomic_store_n(&table_lock, 0, __ATOMIC_RELEASE);
    return 1;
}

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
    if (language) {
        u32 request[2] = {0, language};
#ifdef _M_IX86
        address = wxe_call(0x30e, module, kind, key, U(request));
#else
        address = WxeFindResourceLanguage(module, kind, key, request);
#endif
        len = request[0];
    } else {
        address = WxeFindResource(module, kind, key, &len);
    }
    if (!address || !len || address > UINTPTR_MAX - len) {
        SetLastError(language ? 1815 : 1814);
        return NULL;
    }
    while (__atomic_exchange_n(&table_lock, 1, __ATOMIC_ACQUIRE))
        __asm__ volatile("pause");
    if ((module & 3) && datafile_slot(module) == 128) {
        __atomic_store_n(&table_lock, 0, __ATOMIC_RELEASE);
        SetLastError(6);
        return NULL;
    }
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
ResourceHandle WIN(FindResourceW, 12) FindResourceW(uintptr_t module, const u16 *name, const u16 *type) {
    return find_resource(module, name, type, 0);
}
ResourceHandle WIN(FindResourceExW, 16)
FindResourceExW(uintptr_t module, const u16 *type, const u16 *name, u16 language) {
    return find_resource(module, name, type, language);
}
// ---- Types, names and languages of resources, read from the directory in the mapped image
typedef struct {
    const uint8_t *data;
    u32 size;
} Directory;
static int directory_of(uintptr_t, Directory *);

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
    uintptr_t t = identifier(type), n = identifier(name);
    if (!call || t == UINTPTR_MAX || n == UINTPTR_MAX) {
        SetLastError(87);
        return 0;
    }
    // The kernel checks the handle and that the resource exists.
    if (!find_resource(module, name, type, 0)) return 0;
    Directory d;
    if (!directory_of(module, &d)) return 0;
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

// The resource directory of a module, checked against its headers
static int directory_of(uintptr_t module, Directory *d) {
    const uintptr_t base = (module ? module : image()) & ~(uintptr_t)3;
    if ((module & 3) && datafile_slot(module) == 128) {
        SetLastError(6);
        return 0;
    }
    const uint8_t *file = ADDR(base);
    const u32 at = file[0] == 'M' && file[1] == 'Z' ? get32(file + 60) : 0;
    if (!at || at > 0x10000 || get32(file + at) != 0x4550) {
        SetLastError(193); // ERROR_BAD_EXE_FORMAT
        return 0;
    }
    const uint8_t *header = file + at + 24, *entry = header + (header[1] == 2 ? 128 : 112);
    const u32 image_size = get32(header + 56);
    *d = (Directory){file + get32(entry), get32(entry + 4)};
    if (get32(entry - 20) < 3 || !get32(entry) || d->size < 16 || get32(entry) > image_size ||
        d->size > image_size - get32(entry)) {
        SetLastError(1812); // ERROR_RESOURCE_DATA_NOT_FOUND
        return 0;
    }
    if ((module & 3) != 1) return 1;
    // A file as it is on disk: the section headers tell where the bytes are.
    const uint8_t *part = header + (file[at + 20] | file[at + 21] << 8);
    const u32 parts = file[at + 6] | file[at + 7] << 8, rva = get32(entry);
    for (u32 i = 0; i < parts; ++i, part += 40) {
        const u32 start = get32(part + 12), bytes = get32(part + 16);
        if (rva < start || rva - start > bytes || d->size > bytes - (rva - start)) continue;
        d->data = file + get32(part + 20) + (rva - start);
        return 1;
    }
    SetLastError(1812);
    return 0;
}
typedef int(__stdcall *EnumTypes)(uintptr_t, const void *, intptr_t);
typedef int(__stdcall *EnumNames)(uintptr_t, const void *, const void *, intptr_t);
DISPATCH_IMPORT int __stdcall WideCharToMultiByte(u32, u32, const u16 *, int, char *, int, const char *, int *);

// Calls back for each entry below `at`, with a number or a name as its key.
static int enum_entries(uintptr_t module, Directory d, u32 at, const void *type, void *call, intptr_t data, int names,
                        int wide) {
    if (at > d.size || d.size - at < 16) {
        SetLastError(1812);
        return 0;
    }
    const u32 counts = get32(d.data + at + 12), all = (counts & 0xffff) + (counts >> 16);
    if (all > (d.size - at - 16) / 8) {
        SetLastError(1812);
        return 0;
    }
    for (u32 i = 0; i < all; ++i) {
        const u32 name = get32(d.data + at + 16 + i * 8), from = name & 0x7fffffff;
        u16 text[256];
        char narrow[768];
        const void *key = ADDR(name);
        if (name >> 31) {
            if (from > d.size - 2) continue;
            const u32 units = d.data[from] | d.data[from + 1] << 8;
            if (units > 255 || units > (d.size - from - 2) / 2) continue;
            for (u32 k = 0; k < units; ++k) text[k] = (u16)(d.data[from + 2 + k * 2] | d.data[from + 3 + k * 2] << 8);
            text[units] = 0;
            key = text;
            if (!wide) {
                if (!WideCharToMultiByte(0, 0, text, -1, narrow, sizeof narrow, NULL, NULL)) return 0;
                key = narrow;
            }
        }
        if (names ? !((EnumNames)call)(module, type, key, data) : !((EnumTypes)call)(module, key, data)) {
            SetLastError(15106); // ERROR_RESOURCE_ENUM_USER_STOP
            return 0;
        }
    }
    return 1;
}
// Resources of other languages are never in files of their own here, so the
// flags that pick such files and the language to look for change nothing.
static int enum_flags(const void *call, u32 flags) {
    if (call && !(flags & ~0x1fu)) return 1;
    SetLastError(87);
    return 0;
}
static int enum_names(uintptr_t module, const u16 *type, const void *shown, void *call, intptr_t data, u32 flags, int wide) {
    const uintptr_t kind = identifier(type);
    Directory d;
    if (!enum_flags(call, flags)) return 0;
    if (!type || kind == UINTPTR_MAX) {
        SetLastError(87);
        return 0;
    }
    if (!directory_of(module, &d)) return 0;
    const u32 at = resource_child(d, 0, kind);
    if (!at) {
        SetLastError(1813); // ERROR_RESOURCE_TYPE_NOT_FOUND
        return 0;
    }
    return enum_entries(module, d, at, shown, call, data, 1, wide);
}
static int enum_types(uintptr_t module, void *call, intptr_t data, u32 flags, int wide) {
    Directory d;
    return enum_flags(call, flags) && directory_of(module, &d) && enum_entries(module, d, 0, NULL, call, data, 0, wide);
}
int WIN(EnumResourceTypesExW, 20)
EnumResourceTypesExW(uintptr_t module, EnumTypes call, intptr_t data, u32 flags, u16 language) {
    (void)language;
    return enum_types(module, (void *)call, data, flags, 1);
}
int WIN(EnumResourceTypesExA, 20)
EnumResourceTypesExA(uintptr_t module, EnumTypes call, intptr_t data, u32 flags, u16 language) {
    (void)language;
    return enum_types(module, (void *)call, data, flags, 0);
}
int WIN(EnumResourceTypesW, 12) EnumResourceTypesW(uintptr_t module, EnumTypes call, intptr_t data) {
    return enum_types(module, (void *)call, data, 0, 1);
}
int WIN(EnumResourceTypesA, 12) EnumResourceTypesA(uintptr_t module, EnumTypes call, intptr_t data) {
    return enum_types(module, (void *)call, data, 0, 0);
}
int WIN(EnumResourceNamesExW, 24)
EnumResourceNamesExW(uintptr_t module, const u16 *type, EnumNames call, intptr_t data, u32 flags, u16 language) {
    (void)language;
    return enum_names(module, type, type, (void *)call, data, flags, 1);
}
int WIN(EnumResourceNamesExA, 24)
EnumResourceNamesExA(uintptr_t module, const char *type, EnumNames call, intptr_t data, u32 flags, u16 language) {
    u16 kind[256];
    (void)language;
    if (ID(type) > 65535 && !MultiByteToWideChar(0, 0, type, -1, kind, 256)) return 0;
    return enum_names(module, ID(type) > 65535 ? kind : ADDR(type), type, (void *)call, data, flags, 0);
}
int WIN(EnumResourceNamesW, 16) EnumResourceNamesW(uintptr_t module, const u16 *type, EnumNames call, intptr_t data) {
    return enum_names(module, type, type, (void *)call, data, 0, 1);
}
int WIN(EnumResourceNamesA, 16) EnumResourceNamesA(uintptr_t module, const char *type, EnumNames call, intptr_t data) {
    return EnumResourceNamesExA(module, type, call, data, 0, 0);
}
ResourceHandle WIN(FindResourceExA, 16)
FindResourceExA(uintptr_t module, const char *type, const char *name, u16 language) {
    u16 label[256], kind[256];
    if (ID(name) > 65535 && !MultiByteToWideChar(0, 0, name, -1, label, 256))
        return NULL;
    if (ID(type) > 65535 && !MultiByteToWideChar(0, 0, type, -1, kind, 256))
        return NULL;
    return find_resource(module, ID(name) > 65535 ? label : ADDR(name), ID(type) > 65535 ? kind : ADDR(type), language);
}
ResourceHandle WIN(FindResourceA, 12) FindResourceA(uintptr_t module, const char *name, const char *type) {
    return FindResourceExA(module, type, name, 0);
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
        if (ptr && ptr == ID(address))
            return address;
    }
    SetLastError(6);
    return NULL;
}
