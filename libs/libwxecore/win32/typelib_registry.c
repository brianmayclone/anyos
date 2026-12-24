// SPDX-License-Identifier: MIT
// Type libraries registered below HKEY_CLASSES_ROOT\TypeLib:
// {LIBID}\major.minor\locale\win32 names the file, with versions and locales
// in hexadecimal.
#include "runtime.h"
#include "typelib_registry.h"

long __stdcall RegOpenKeyExW(u32, const u16 *, u32, u32, u32 *);
long __stdcall RegEnumKeyExW(u32, u32, u16 *, u32 *, u32 *, u16 *, u32 *, void *);
long __stdcall RegQueryValueExW(u32, const u16 *, u32 *, u32 *, void *, u32 *);
long __stdcall RegDeleteTreeW(u32, const u16 *);
long __stdcall RegCloseKey(u32);
long __stdcall RegCreateKeyExW(u32, const u16 *, u32, u16 *, u32, u32, void *, u32 *, u32 *);
long __stdcall RegSetValueExW(u32, const u16 *, u32, u32, const void *, u32);
int __stdcall StringFromGUID2(const void *, u16 *, int);
u32 __stdcall CLSIDFromString(const u16 *, void *);
u16 *__stdcall SysAllocString(const u16 *);
u32 __stdcall LoadTypeLib(const u16 *, void **);

enum {
    CLASSES_ROOT = 0x80000000u, KEY_READ = 0x20019, KEY_REMOVE = KEY_READ | 0x10000, KEY_WRITE = 0x20006, REG_SZ = 1, MAX_PATH = 260, NAME = 64,
    BAD_ARG = 0x80070057u, NOT_REGISTERED = 0x8002801du, REGISTRY_ACCESS = 0x8002801cu
};

// Read a hexadecimal number that ends at `end`, or return NULL.
static const u16 *read_hex(const u16 *s, u16 end, u32 *value) {
    u32 n = 0;
    *value = 0;
    for (; *s && *s != end; ++s, ++n) {
        u32 c = *s | 32, digit = c >= '0' && c <= '9' ? c - '0' : c >= 'a' && c <= 'f' ? c - 'a' + 10 : 16;
        if (digit > 15 || n == 8) return NULL;
        *value = *value << 4 | digit;
    }
    return n && *s == end ? s : NULL;
}

static int subkey(u32 key, u32 index, u16 *name) {
    u32 units = NAME;
    return !RegEnumKeyExW(key, index, name, &units, NULL, NULL, NULL, NULL);
}

static u32 open_library(const void *id, u32 access) {
    u16 path[48] = L"TypeLib\\";
    u32 key;
    if (StringFromGUID2(id, path + 8, 39) != 39) return 0;
    return RegOpenKeyExW(CLASSES_ROOT, path, 0, access, &key) ? 0 : key;
}

// A newer minor version replaces an older one. The major version must match.
// Removal names one exact version.
static u32 open_version(u32 library, u16 major, u16 minor, u32 access, u16 *name) {
    u16 candidate[NAME];
    u32 best = 0, found = 0, key;
    for (u32 i = 0; subkey(library, i, candidate); ++i) {
        u32 a, b;
        const u16 *dot = read_hex(candidate, '.', &a);
        if (!dot || !read_hex(dot + 1, 0, &b) || a != major || b < minor || (access == KEY_REMOVE && b != minor)) continue;
        if (found && b <= best) continue;
        found = 1;
        best = b;
        __builtin_memcpy(name, candidate, sizeof candidate);
    }
    return found && !RegOpenKeyExW(library, name, 0, access, &key) ? key : 0;
}

// Closeness of a registered locale: the same one, its language, neutral, any.
static u32 locale_rank(u32 wanted, u32 have) {
    return have == wanted ? 4 : have == (wanted & 0x3ff) ? 3 : !have ? 2 : 1;
}

static u32 registered_path(const void *id, u16 major, u16 minor, u32 locale, u16 *path) {
    u32 library = open_library(id, KEY_READ);
    if (!library) return NOT_REGISTERED;
    u16 name[NAME], best[NAME];
    u32 version = open_version(library, major, minor, KEY_READ, name), rank = 0;
    RegCloseKey(library);
    if (!version) return NOT_REGISTERED;
    for (u32 i = 0; subkey(version, i, name); ++i) {
        u32 have;
        if (!read_hex(name, 0, &have) || locale_rank(locale, have) <= rank) continue;
        rank = locale_rank(locale, have);
        __builtin_memcpy(best, name, sizeof best);
    }
    u32 file = 0, type, bytes = (MAX_PATH - 1) * sizeof *path, found = 0;
    if (rank) {
        u32 n = 0;
        while (best[n]) ++n;
        if (n + 7 <= NAME) {
            __builtin_memcpy(best + n, L"\\win32", 7 * sizeof *best);
            if (!RegOpenKeyExW(version, best, 0, KEY_READ, &file)) {
                found = !RegQueryValueExW(file, NULL, NULL, &type, path, &bytes) && type == REG_SZ && bytes > 2;
                RegCloseKey(file);
            }
        }
    }
    RegCloseKey(version);
    if (!found) return NOT_REGISTERED;
    path[bytes / sizeof *path] = 0;
    return 0;
}

u32 wxe_load_registered_library(const void *id, u16 major, u16 minor, u32 locale, void **out) {
    u16 path[MAX_PATH];
    u32 hr = registered_path(id, major, minor, locale, path);
    return hr ? hr : LoadTypeLib(path, out);
}

static int read_text(u32 key, const u16 *name, u16 *text) {
    u32 type, bytes = (NAME - 1) * sizeof *text;
    if (RegQueryValueExW(key, name, NULL, &type, text, &bytes) || type != REG_SZ) return 0;
    text[bytes / sizeof *text] = 0;
    return 1;
}

u32 wxe_load_interface_library(const void *iid, void **out) {
    u16 path[64] = L"Interface\\", library[NAME], version[NAME];
    u32 key, id[4], major = 1, minor = 0;
    *out = NULL;
    if (StringFromGUID2(iid, path + 10, 39) != 39) return BAD_ARG;
    __builtin_memcpy(path + 48, L"\\TypeLib", 9 * sizeof *path);
    if (RegOpenKeyExW(CLASSES_ROOT, path, 0, KEY_READ, &key)) return NOT_REGISTERED;
    int named = read_text(key, NULL, library);
    if (named && read_text(key, L"Version", version)) {
        const u16 *dot = read_hex(version, '.', &major);
        named = dot && read_hex(dot + 1, 0, &minor);
    }
    RegCloseKey(key);
    if (!named || CLSIDFromString(library, id)) return NOT_REGISTERED;
    return wxe_load_registered_library(id, (u16)major, (u16)minor, 0, out);
}

u32 WIN(QueryPathOfRegTypeLib, 20)
QueryPathOfRegTypeLib(const void *id, u16 major, u16 minor, u32 locale, u16 **out) {
    u16 path[MAX_PATH];
    if (!out) return BAD_ARG;
    *out = NULL;
    if (!id) return BAD_ARG;
    u32 hr = registered_path(id, major, minor, locale, path);
    if (hr) return hr;
    return (*out = SysAllocString(path)) ? 0 : 0x8007000eu;
}

typedef struct { const uint8_t *data; u32 count, index, types, ids, names; } LibraryTypes;
static u32 read_long(const uint8_t *p) {
    u32 value;
    __builtin_memcpy(&value, p, sizeof value);
    return value;
}
// LoadTypeLib has checked all offsets used here.
static LibraryTypes library_types(const void *library) {
    u32 length;
    LibraryTypes t = {.data = wxe_library_bytes(library, &length)};
    t.count = read_long(t.data + 32);
    t.index = 84 + (read_long(t.data + 20) & 0x100 ? 4 : 0);
    const uint8_t *segments = t.data + t.index + 4 * t.count;
    t.types = read_long(segments);
    t.ids = read_long(segments + 5 * 16);
    t.names = read_long(segments + 7 * 16);
    return t;
}

// The IID of a type that Automation can marshal, or NULL. `dispatch` is set
// for an interface that has only IDispatch methods.
static const uint8_t *marshalled(const LibraryTypes *t, u32 i, int *dispatch, const uint8_t **name) {
    const uint8_t *type = t->data + t->types + read_long(t->data + t->index + 4 * i);
    u32 kind = type[0] & 15, flags = type[48] | type[49] << 8, id = read_long(type + 44);
    *dispatch = kind == 4 && !(flags & 0x40);
    *name = t->data + t->names + read_long(type + 52) + 8;
    return id != UINT32_MAX && (kind == 4 || (kind == 3 && flags & 0x140)) ? t->data + t->ids + id : NULL;
}

static int write_text(u32 parent, const u16 *path, const u16 *name, const u16 *text) {
    u32 key, n = 0;
    while (text[n]) ++n;
    if (RegCreateKeyExW(parent, path, 0, NULL, 0, KEY_WRITE, NULL, &key, NULL)) return 0;
    long error = RegSetValueExW(key, name, 0, REG_SZ, text, (n + 1) * sizeof *text);
    RegCloseKey(key);
    return !error;
}

int wxe_register_interfaces(const void *library, const void *id, const u16 *version) {
    const LibraryTypes t = library_types(library);
    u16 owner[40];
    if (StringFromGUID2(id, owner, 39) != 39) return 0;
    for (u32 i = 0; i < t.count; ++i) {
        int dispatch;
        const uint8_t *name, *iid = marshalled(&t, i, &dispatch, &name);
        if (!iid) continue;
        u16 path[64] = L"Interface\\", label[256];
        u32 key;
        StringFromGUID2(iid, path + 10, 39);
        for (u32 j = 0; j < name[0]; ++j) label[j] = name[4 + j];
        label[name[0]] = 0;
        if (!write_text(CLASSES_ROOT, path, NULL, label) ||
            RegOpenKeyExW(CLASSES_ROOT, path, 0, KEY_READ | KEY_WRITE, &key)) return 0;
        const u16 *proxy = dispatch ? L"{00020420-0000-0000-C000-000000000046}" : L"{00020424-0000-0000-C000-000000000046}";
        int ok = write_text(key, L"ProxyStubClsid32", NULL, proxy) && write_text(key, L"TypeLib", NULL, owner) &&
                 write_text(key, L"TypeLib", L"Version", version);
        RegCloseKey(key);
        if (!ok) return 0;
    }
    return 1;
}

// Another library may have taken over an interface.
static void remove_interfaces(const void *library, const void *id) {
    const LibraryTypes t = library_types(library);
    for (u32 i = 0; i < t.count; ++i) {
        int dispatch;
        const uint8_t *name, *iid = marshalled(&t, i, &dispatch, &name);
        if (!iid) continue;
        u16 path[64] = L"Interface\\", owner[NAME];
        u32 key, found[4];
        StringFromGUID2(iid, path + 10, 39);
        __builtin_memcpy(path + 48, L"\\TypeLib", 9 * sizeof *path);
        if (RegOpenKeyExW(CLASSES_ROOT, path, 0, KEY_READ, &key)) continue;
        int ours = read_text(key, NULL, owner) && !CLSIDFromString(owner, found) && !__builtin_memcmp(found, id, 16);
        RegCloseKey(key);
        path[48] = 0;
        if (ours) RegDeleteTreeW(CLASSES_ROOT, path);
    }
}

// Is a locale left below the version, or a version below the library?
static int has_number(u32 key, u16 end) {
    u16 name[NAME];
    u32 value;
    for (u32 i = 0; subkey(key, i, name); ++i)
        if (read_hex(name, end, &value)) return 1;
    return 0;
}

u32 WIN(UnRegisterTypeLib, 20)
UnRegisterTypeLib(const void *id, u16 major, u16 minor, u32 locale, u32 system) {
    if (!id || system > 3) return BAD_ARG;
    void *loaded;
    if (!wxe_load_registered_library(id, major, minor, locale, &loaded)) {
        remove_interfaces(loaded, id);
        (*(u32(__stdcall ***)(void *))loaded)[2](loaded);
    }
    u32 library = open_library(id, KEY_REMOVE);
    if (!library) return REGISTRY_ACCESS;
    u16 name[NAME], number[NAME], left[NAME];
    u32 version = open_version(library, major, minor, KEY_REMOVE, name), hr = REGISTRY_ACCESS;
    if (version) {
        for (u32 i = 0; hr && subkey(version, i, number); ++i) {
            u32 have;
            if (read_hex(number, 0, &have) && have == locale) {
                u32 entry;
                if (RegOpenKeyExW(version, number, 0, KEY_REMOVE, &entry)) break;
                hr = RegDeleteTreeW(entry, system == 3 ? L"win64" : system ? L"win32" : L"win16") ? REGISTRY_ACCESS : 0;
                int empty = !hr && !subkey(entry, 0, left);
                RegCloseKey(entry);
                if (empty) RegDeleteTreeW(version, number);
                break;
            }
        }
        int empty = !hr && !has_number(version, 0);
        RegCloseKey(version);
        if (empty) RegDeleteTreeW(library, name);
    }
    int empty = !hr && !has_number(library, '.');
    RegCloseKey(library);
    if (empty) {
        u16 path[48] = L"TypeLib\\";
        StringFromGUID2(id, path + 8, 39);
        RegDeleteTreeW(CLASSES_ROOT, path);
    }
    return hr;
}
