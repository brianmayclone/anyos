// SPDX-License-Identifier: MIT
// Finding type libraries: by file, by registration under HKCR\TypeLib and
// through the manifests of the program (registration-free COM).
#include "typelib_file.h"
#include "resource.h"
#include "program_manifest.h"
#define OLE __declspec(dllexport)

enum { READ = 0x80000000u, CLASSES = 0x80000000u, CURRENT_USER = 0x80000001u, PATH_UNITS = 520, KEPT = 64, NO_REGISTRY = 0x8002801cu };
uintptr_t LoadLibraryExW(const u16 *, uintptr_t, u32);
int FreeLibrary(uintptr_t);
uintptr_t GetModuleHandleW(const u16 *);
u32 GetModuleFileNameW(uintptr_t, u16 *, u32);
uintptr_t CreateFileW(const u16 *, u32, u32, const void *, u32, u32, uintptr_t);
int GetFileSizeEx(uintptr_t, int64_t *);
int GetFileTime(uintptr_t, uint64_t *, uint64_t *, uint64_t *);
int ReadFile(uintptr_t, void *, u32, u32 *, void *);
int CloseHandle(uintptr_t);
u32 SearchPathW(const u16 *, const u16 *, const u16 *, u32, u16 *, u16 **);
int StringFromGUID2(const void *, u16 *, int);
u32 CLSIDFromString(const u16 *, void *);
long RegOpenKeyExW(uintptr_t, const u16 *, u32, u32, uintptr_t *);
long RegCreateKeyExW(uintptr_t, const u16 *, u32, u16 *, u32, u32, const void *, uintptr_t *, u32 *);
long RegSetValueExW(uintptr_t, const u16 *, u32, u32, const void *, u32);
long RegQueryValueExW(uintptr_t, const u16 *, u32 *, u32 *, void *, u32 *);
long RegEnumKeyExW(uintptr_t, u32, u16 *, u32 *, u32 *, u16 *, u32 *, uint64_t *);
long RegDeleteTreeW(uintptr_t, const u16 *);
long RegDeleteKeyW(uintptr_t, const u16 *);
long RegCloseKey(uintptr_t);
extern u16 wxe_uppercase(u16);

static u32 guard;
static void lock(void) { while (__atomic_exchange_n(&guard, 1, __ATOMIC_ACQUIRE)) Sleep(0); }
static void unlock(void) { __atomic_store_n(&guard, 0, __ATOMIC_RELEASE); }
static u32 length(const u16 *s) {
    u32 n = 0;
    while (s[n]) ++n;
    return n;
}
static int append(u16 *to, const u16 *s) {
    u32 at = length(to), n = length(s);
    if (at + n >= PATH_UNITS) return 0;
    __builtin_memcpy(to + at, s, (n + 1) * sizeof *s);
    return 1;
}
static void append_hex(u16 *to, u32 x) {
    u16 text[9];
    u32 n = 8;
    text[8] = 0;
    do text[--n] = "0123456789abcdef"[x & 15]; while (x >>= 4);
    append(to, text + n);
}

// ---- Files
static uint8_t *whole_file(const u16 *path, u32 *bytes, uint64_t *time) {
    uintptr_t file = CreateFileW(path, READ, 7, NULL, 3, 0, 0);
    if (file == UINTPTR_MAX) return NULL;
    int64_t size = 0;
    uint8_t *data = NULL;
    if (time && !GetFileTime(file, NULL, NULL, time)) *time = 0;
    if (GetFileSizeEx(file, &size) && size > 4 && size <= TLB_MAX_BYTES && (data = malloc((size_t)size))) {
        u32 at = 0, got;
        while (at < size && ReadFile(file, data + at, (u32)size - at, &got, NULL) && got) at += got;
        if (at != size) {
            free(data);
            data = NULL;
        }
    }
    CloseHandle(file);
    *bytes = (u32)size;
    return data;
}
static uint8_t *resource_library(const u16 *path, u32 number, u32 *bytes) {
    uintptr_t module = LoadLibraryExW(path, 0, 2);
    if (!module) return NULL;
    Resource *r = FindResourceW(module, (const u16 *)(uintptr_t)number, L"TYPELIB");
    uint8_t *data = r && r->length && r->length <= TLB_MAX_BYTES ? malloc(r->length) : NULL;
    if (data) __builtin_memcpy(data, (const void *)r->address, *bytes = r->length);
    FreeLibrary(module);
    return data;
}
// Libraries are read once per process while their file stays the same.
static struct { TypeLibrary *library; uint64_t time; } kept[KEPT];
static int same_path(const u16 *a, const u16 *b) {
    while (*a && wxe_uppercase(*a) == wxe_uppercase(*b)) ++a, ++b;
    return !*a && !*b;
}
u32 type_library_open(const u16 *path, TypeLibrary **out) {
    *out = NULL;
    u16 file[PATH_UNITS] = {0};
    u32 number = 1, bytes;
    if (!append(file, path)) return TL_UNREADABLE;
    uint64_t time = 0;
    uintptr_t probe = CreateFileW(file, READ, 7, NULL, 3, 0, 0);
    if (probe == UINTPTR_MAX) {
        // A number behind the path selects one of several resources.
        u32 at = length(file), scale = 1, value = 0;
        while (at && file[at - 1] >= '0' && file[at - 1] <= '9' && scale < 100000) {
            value += (u32)(file[--at] - '0') * scale;
            scale *= 10;
        }
        if (scale == 1 || !at || file[at - 1] != '\\' || !value) return TL_UNREADABLE;
        file[at - 1] = 0;
        number = value;
        probe = CreateFileW(file, READ, 7, NULL, 3, 0, 0);
        if (probe == UINTPTR_MAX) return TL_UNREADABLE;
    }
    if (!GetFileTime(probe, NULL, NULL, &time)) time = 0;
    uint8_t magic[2] = {0};
    u32 got;
    ReadFile(probe, magic, 2, &got, NULL);
    CloseHandle(probe);
    lock();
    for (u32 i = 0; i < KEPT; ++i)
        if (kept[i].library && kept[i].time == time && same_path(kept[i].library->path, path)) {
            type_library_add(*out = kept[i].library);
            unlock();
            return 0;
        }
    unlock();
    uint8_t *data = magic[0] == 'M' && magic[1] == 'Z' ? resource_library(file, number, &bytes)
                                                       : whole_file(file, &bytes, NULL);
    if (!data) return TL_UNREADABLE;
    u32 hr = type_library_make(data, bytes, path, out);
    if (hr) {
        free(data);
        return hr;
    }
    TypeLibrary *old = NULL;
    lock();
    for (u32 i = 0; i < KEPT; ++i) {
        if (kept[i].library && !same_path(kept[i].library->path, path)) continue;
        old = kept[i].library;
        type_library_add(kept[i].library = *out);
        kept[i].time = time;
        break;
    }
    unlock();
    if (old) type_library_release(old);
    return 0;
}

static int declared_path(const TypeGuid *id, u16 major, u16 minor, u16 *path) {
    const u16 *found = wxe_manifest_typelib(id, major, minor);
    path[0] = 0;
    return found && append(path, found);
}

// ---- Registry
static int read_value(const u16 *key, const u16 *name, u16 *out) {
    uintptr_t h;
    u32 bytes = (PATH_UNITS - 1) * sizeof *out, type = 0;
    if (RegOpenKeyExW(CLASSES, key, 0, 0x20019, &h)) return 0;
    long error = RegQueryValueExW(h, name, NULL, &type, out, &bytes);
    RegCloseKey(h);
    if (error || (type != 1 && type != 2) || bytes < 4) return 0;
    out[bytes / 2 < PATH_UNITS ? bytes / 2 : PATH_UNITS - 1] = 0;
    return out[0] != 0;
}
static int hex_part(const u16 *s, u32 *at, u32 *out) {
    u32 start = *at;
    for (*out = 0; s[*at] && s[*at] != '.'; ++*at) {
        u32 c = s[*at] | 32, digit = c >= 'a' && c <= 'f' ? c - 'a' + 10 : c - '0';
        if (digit > 15 || *at - start > 3) return 0;
        *out = *out << 4 | digit;
    }
    return *at > start;
}
// The highest minor version from the wanted one on, as programs ask for 4.0
// and mean the 4.2 that is there.
static int registered_path(const TypeGuid *id, u16 major, u16 minor, u32 locale, u16 *path) {
    u16 key[PATH_UNITS] = L"TypeLib\\", name[64];
    uintptr_t h;
    if (StringFromGUID2(id, key + 8, 39) != 39 || RegOpenKeyExW(CLASSES, key, 0, 0x20019, &h)) return 0;
    int found = 0;
    u32 best = 0;
    for (u32 i = 0;; ++i) {
        u32 n = 64, a, b, at = 0;
        long error = RegEnumKeyExW(h, i, name, &n, NULL, NULL, NULL, NULL);
        if (error) break;
        if (!hex_part(name, &at, &a) || name[at++] != '.' || !hex_part(name, &at, &b) || name[at]) continue;
        if (a != major || b < minor || (found && b <= best)) continue;
        found = 1;
        best = b;
    }
    RegCloseKey(h);
    if (!found) return 0;
    append(key, L"\\");
    append_hex(key, major);
    append(key, L".");
    append_hex(key, best);
    append(key, L"\\");
    u32 end = length(key), tries[3] = {locale, locale & 0x3ff, 0};
    for (u32 i = 0; i < 3; ++i)
        for (u32 bits = 0; bits < 2; ++bits) {
            key[end] = 0;
            append_hex(key, tries[i]);
            append(key, bits ? L"\\win32" : L"\\win64");
            if (read_value(key, NULL, path)) return 1;
        }
    return 0;
}
static int find_path(const TypeGuid *id, u16 major, u16 minor, u32 locale, u16 *path) {
    return declared_path(id, major, minor, path) || registered_path(id, major, minor, locale, path);
}
u32 type_library_registered(const TypeGuid *id, u16 major, u16 minor, u32 locale, TypeLibrary **out) {
    u16 path[PATH_UNITS];
    *out = NULL;
    if (!find_path(id, major, minor, locale, path)) return TL_UNREGISTERED;
    u32 hr = type_library_open(path, out);
    if (hr) return hr;
    const uint8_t *own = tlb_guid(&(*out)->f, (*out)->f.guid);
    if (own && !__builtin_memcmp(own, id, 16)) return 0;
    type_library_release(*out);
    *out = NULL;
    return TL_UNREGISTERED;
}
// The description of an interface, from the manifests or the registry.
u32 type_info_of_interface(const TypeGuid *iid, TypeInfoFile **out) {
    TypeLibrary *l = NULL;
    const u16 *path = wxe_manifest_interface_library(iid);
    u32 hr = TL_UNREGISTERED;
    *out = NULL;
    if (path) hr = type_library_open(path, &l);
    else {
        u16 key[PATH_UNITS] = L"Interface\\", text[PATH_UNITS];
        TypeGuid id;
        u32 major = 1, minor = 0, at = 0;
        if (StringFromGUID2(iid, key + 10, 39) != 39) return TL_BAD_ARG;
        append(key, L"\\TypeLib");
        if (!read_value(key, NULL, text) || CLSIDFromString(text, &id)) return TL_UNREGISTERED;
        if (read_value(key, L"Version", text) && (!hex_part(text, &at, &major) || text[at++] != '.' || !hex_part(text, &at, &minor)))
            return TL_UNREGISTERED;
        hr = type_library_registered(&id, (u16)major, (u16)minor, 0, &l);
    }
    if (hr) return hr;
    hr = ((u32 (*)(void *, const TypeGuid *, TypeInfoFile **))l->vt[6])(l, iid, out); // GetTypeInfoOfGuid
    type_library_release(l);
    return hr;
}

// ---- Exports
OLE u32 LoadRegTypeLib(const TypeGuid *id, u16 major, u16 minor, u32 locale, void **out) {
    if (!out || !id) return TL_BAD_ARG;
    return type_library_registered(id, major, minor, locale, (TypeLibrary **)out);
}
OLE u32 QueryPathOfRegTypeLib(const TypeGuid *id, u16 major, u16 minor, u32 locale, u16 **path) {
    u16 text[PATH_UNITS];
    if (!id || !path) return TL_BAD_ARG;
    *path = NULL;
    if (!find_path(id, major, minor, locale, text)) return TL_UNREGISTERED;
    return (*path = SysAllocString(text)) ? 0 : TL_NO_MEMORY;
}
// Programs register the same library at every start, also those of accounts
// that may not write here. A registry that already says so stays as it is. Paths
// may differ in case and in the backslash at the end of a folder.
static int same_text(const u16 *a, const u16 *b, int path) {
    for (; *a && *b; ++a, ++b)
        if (*a != *b && !(path && wxe_uppercase(*a) == wxe_uppercase(*b))) return 0;
    if (path && *a == '\\') ++a;
    if (path && *b == '\\') ++b;
    return !*a && !*b;
}
static int has_value(uintptr_t root, const u16 *key, const u16 *name, const u16 *text, int path) {
    uintptr_t h;
    u16 found[PATH_UNITS];
    u32 got = sizeof found - sizeof *found, type = 0;
    if (RegOpenKeyExW(root, key, 0, 0x20019, &h)) return 0;
    long error = RegQueryValueExW(h, name, NULL, &type, found, &got);
    RegCloseKey(h);
    if (error || type != 1) return 0;
    found[got / sizeof *found] = 0;
    return same_text(found, text, path);
}
static int write_text(uintptr_t root, const u16 *key, const u16 *name, const u16 *text, int path) {
    uintptr_t h;
    if (!text) text = L"";
    if (has_value(root, key, name, text, path)) return 1;
    if (RegCreateKeyExW(root, key, 0, NULL, 0, 0x20006, NULL, &h, NULL)) return 0;
    long error = RegSetValueExW(h, name, 0, 1, text, (length(text) + 1) * sizeof *text);
    RegCloseKey(h);
    return !error;
}
static int write_value(uintptr_t root, const u16 *key, const u16 *name, const u16 *text) {
    return write_text(root, key, name, text, 0);
}
static int write_path(uintptr_t root, const u16 *key, const u16 *path) {
    return write_text(root, key, NULL, path, 1);
}
// The interfaces that the marshaler of type libraries serves.
static int marshaled(const TlbType *t) {
    return (t->kind == KIND_INTERFACE && t->flags & (FLAG_DUAL | 0x100)) || t->kind == KIND_DISPATCH;
}
static u32 register_library(uintptr_t root, void *library, const u16 *path, const u16 *help) {
    if (!library || !path) return TL_BAD_ARG;
    void *const *vt = *(void *const **)library;
    LibAttr *a;
    u16 *name = NULL, *text = NULL, key[PATH_UNITS] = L"TypeLib\\", id[39], version[16] = {0}, value[PATH_UNITS] = {0};
    u32 hr = ((u32 (*)(void *, LibAttr **))vt[7])(library, &a);
    if (hr) return hr;
    StringFromGUID2(&a->guid, id, 39);
    append_hex(version, a->major);
    append(version, L".");
    append_hex(version, a->minor);
    append(key, id);
    append(key, L"\\");
    append(key, version);
    ((u32 (*)(void *, int, u16 **, u16 **, u32 *, u16 **))vt[9])(library, -1, &name, &text, NULL, NULL);
    int ok = write_value(root, key, NULL, text && *text ? text : name);
    SysFreeString(name);
    SysFreeString(text);
    u32 end = length(key);
    append(key, L"\\FLAGS");
    append_hex(value, a->flags);
    ok = ok && write_value(root, key, NULL, value);
    key[end] = 0;
    append(key, L"\\HELPDIR");
    value[0] = 0;
    append(value, help ? help : path);
    u32 cut = 0;
    for (u32 i = 0; !help && value[i]; ++i)
        if (value[i] == '\\') cut = i;
    if (!help) value[cut] = 0;
    ok = ok && write_path(root, key, value);
    key[end] = 0;
    append(key, L"\\");
    append_hex(key, a->locale);
    append(key, L"\\win64");
    ok = ok && write_path(root, key, path);
    // The library counts, its interfaces are entered as far as possible. Installers
    // leave some out, and accounts that may not add them still use the library.
    u32 count = ((u32 (*)(void *))vt[3])(library);
    for (u32 i = 0; ok && i < count; ++i) {
        void *info;
        TypeAttr *t;
        if (((u32 (*)(void *, u32, void **))vt[4])(library, i, &info)) continue;
        void *const *it = *(void *const **)info;
        if (!((u32 (*)(void *, TypeAttr **))it[3])(info, &t)) {
            TlbType shape = {.kind = t->kind, .flags = t->flags};
            if (marshaled(&shape)) {
                u16 *label = NULL;
                key[0] = 0;
                append(key, L"Interface\\");
                StringFromGUID2(&t->guid, key + 10, 39);
                u32 stop = length(key);
                ((u32 (*)(void *, int32_t, u16 **, u16 **, u32 *, u16 **))it[12])(info, -1, &label, NULL, NULL, NULL);
                int entered = write_value(root, key, NULL, label);
                SysFreeString(label);
                append(key, L"\\ProxyStubClsid32");
                entered = entered && write_value(root, key, NULL, t->kind == KIND_DISPATCH && !(t->flags & FLAG_DUAL)
                                                     ? L"{00020420-0000-0000-C000-000000000046}"
                                                     : L"{00020424-0000-0000-C000-000000000046}");
                key[stop] = 0;
                append(key, L"\\TypeLib");
                if (entered && write_value(root, key, NULL, id)) write_value(root, key, L"Version", version);
            }
            ((void (*)(void *, void *))it[19])(info, t);
        }
        ((u32 (*)(void *))it[2])(info);
    }
    ((void (*)(void *, void *))vt[12])(library, a);
    return ok ? 0 : NO_REGISTRY;
}
static u32 unregister_library(uintptr_t root, const TypeGuid *id, u16 major, u16 minor, u32 locale, u32 system) {
    u16 key[PATH_UNITS] = L"TypeLib\\";
    if (!id || (system != 1 && system != 3)) return TL_BAD_ARG;
    StringFromGUID2(id, key + 8, 39);
    append(key, L"\\");
    append_hex(key, major);
    append(key, L".");
    append_hex(key, minor);
    u32 version = length(key);
    append(key, L"\\");
    append_hex(key, locale);
    u32 language = length(key);
    append(key, system == 3 ? L"\\win64" : L"\\win32");
    if (RegDeleteKeyW(root, key)) return TL_UNREGISTERED;
    key[language] = 0;
    // The rest goes with its last platform.
    if (RegDeleteKeyW(root, key)) return 0;
    key[version] = 0;
    RegDeleteTreeW(root, key);
    RegDeleteKeyW(root, key);
    key[46] = 0;
    RegDeleteKeyW(root, key);
    return 0;
}
OLE u32 RegisterTypeLib(void *library, const u16 *path, const u16 *help) {
    return register_library(CLASSES, library, path, help);
}
OLE u32 UnRegisterTypeLib(const TypeGuid *id, u16 major, u16 minor, u32 locale, u32 system) {
    return unregister_library(CLASSES, id, major, minor, locale, system);
}
// For one account only. HKEY_CLASSES_ROOT shows these entries to it, too.
// Programs turn to them when they may not write those of the machine.
static int own_classes(uintptr_t *root) {
    return !RegCreateKeyExW(CURRENT_USER, L"Software\\Classes", 0, NULL, 0, 0x2001f, NULL, root, NULL);
}
OLE u32 RegisterTypeLibForUser(void *library, const u16 *path, const u16 *help) {
    uintptr_t root;
    if (!library || !path) return TL_BAD_ARG;
    if (!own_classes(&root)) return NO_REGISTRY;
    u32 hr = register_library(root, library, path, help);
    RegCloseKey(root);
    return hr;
}
OLE u32 UnRegisterTypeLibForUser(const TypeGuid *id, u16 major, u16 minor, u32 locale, u32 system) {
    uintptr_t root;
    if (!own_classes(&root)) return NO_REGISTRY;
    u32 hr = unregister_library(root, id, major, minor, locale, system);
    RegCloseKey(root);
    return hr;
}
OLE u32 LoadTypeLibEx(const u16 *path, u32 kind, void **out) {
    u16 full[PATH_UNITS];
    if (!path || !out || (kind & 0x1f) > 2) return TL_BAD_ARG;
    *out = NULL;
    u32 n = SearchPathW(NULL, path, NULL, PATH_UNITS, full, NULL);
    const u16 *file = n && n < PATH_UNITS ? full : path;
    u32 hr = type_library_open(file, (TypeLibrary **)out);
    int rooted = path[0] && (path[1] == ':' || (path[0] == '\\' && path[1] == '\\'));
    // Without a full path LoadTypeLib registers the library.
    if (!hr && ((kind & 0x1f) == 1 || (!(kind & 0x1f) && !rooted))) {
        hr = RegisterTypeLib(*out, file, NULL);
        if (hr) {
            type_library_release(*out);
            *out = NULL;
        }
    }
    return hr;
}
OLE u32 LoadTypeLib(const u16 *path, void **out) { return LoadTypeLibEx(path, 0, out); }
