// SPDX-License-Identifier: MIT
// PE32+: IQueryAssociations, the object form of AssocQueryString, and the
// place of an icon written as "file,number".
#include "calls64.h"
enum { NO_INTERFACE = 0x80004002u, POINTER = 0x80004003u, FAILED = 0x80004005u, NOT_DONE = 0x80004001u,
       OOM = 0x8007000eu, INVALID = 0x80070057u, NO_ASSOCIATION = 0x80070483u, NO_CLASS = 0x80040111u };
enum { NAME = 260, ROOT = 0x80000000u, READ = 0x20019 };
u32 AssocQueryStringW(u32, u32, const u16 *, const u16 *, u16 *, u32 *);
DISPATCH_IMPORT u32 RegOpenKeyExW(uintptr_t, const u16 *, u32, u32, uintptr_t *);
DISPATCH_IMPORT u32 RegQueryValueExW(uintptr_t, const u16 *, u32 *, u32 *, void *, u32 *);
DISPATCH_IMPORT u32 RegCloseKey(uintptr_t);
typedef struct { u32 a; u16 b, c; u8 d[8]; } Guid;
typedef struct { const void *const *vt; u32 refs; u16 name[NAME]; } Assoc; // an extension or a class
static const uintptr_t CLASSES = (uintptr_t)(intptr_t)(int32_t)ROOT;

static u32 query(Assoc *a, const Guid *iid, void **out) {
    static const Guid unknown = {0, 0, 0, {0xc0, 0, 0, 0, 0, 0, 0, 0x46}},
                      own = {0xc46ca590, 0x3c3f, 0x11d2, {0xbe, 0xe6, 0, 0, 0xf8, 5, 0xca, 0x57}};
    if (!out) return POINTER;
    *out = NULL;
    if (!iid) return POINTER;
    if (__builtin_memcmp(iid, &unknown, 16) && __builtin_memcmp(iid, &own, 16)) return NO_INTERFACE;
    __atomic_add_fetch(&a->refs, 1, __ATOMIC_RELAXED);
    *out = a;
    return 0;
}
static u32 add_ref(Assoc *a) { return __atomic_add_fetch(&a->refs, 1, __ATOMIC_RELAXED); }
static u32 release(Assoc *a) {
    u32 left = __atomic_sub_fetch(&a->refs, 1, __ATOMIC_ACQ_REL);
    if (!left) free(a);
    return left;
}
static u32 init(Assoc *a, u32 flags, const u16 *name, uintptr_t key, uintptr_t window) {
    (void)flags, (void)window;
    if (key) return NOT_DONE; // only names are looked up
    if (!name || !*name) return INVALID;
    u32 n = 0;
    while (n < NAME && name[n]) ++n;
    if (n == NAME) return INVALID;
    __builtin_memcpy(a->name, name, (n + 1) * sizeof *name);
    return 0;
}
static u32 get_string(Assoc *a, u32 flags, u32 what, const u16 *extra, u16 *out, u32 *size) {
    return *a->name ? AssocQueryStringW(flags, what, a->name, extra, out, size) : FAILED;
}
// The key of the class: an extension names it in its default value.
static u32 class_key(const Assoc *a, uintptr_t *out) {
    uintptr_t key;
    if (!*a->name) return FAILED;
    if (RegOpenKeyExW(CLASSES, a->name, 0, READ, &key)) return NO_ASSOCIATION;
    u16 id[NAME];
    u32 kind = 0, bytes = sizeof id - 2;
    if (*a->name == '.' && !RegQueryValueExW(key, NULL, NULL, &kind, id, &bytes) && kind == 1 && bytes > 2) {
        id[bytes / 2] = 0;
        uintptr_t next;
        if (!RegOpenKeyExW(CLASSES, id, 0, READ, &next)) RegCloseKey(key), key = next;
    }
    *out = key;
    return 0;
}
static u32 get_key(Assoc *a, u32 flags, u32 what, const u16 *extra, uintptr_t *out) {
    (void)flags, (void)extra;
    if (!out) return POINTER;
    *out = 0;
    return what == 3 ? class_key(a, out) : what >= 1 && what <= 4 ? NOT_DONE : INVALID; // ASSOCKEY_CLASS
}
static u32 get_data(Assoc *a, u32 flags, u32 what, const u16 *extra, void *out, u32 *bytes) {
    (void)flags;
    if (what < 1 || what > 6) return INVALID;
    if (what < 5) return NOT_DONE;
    uintptr_t key;
    u32 hr = class_key(a, &key);
    if (hr) return hr;
    u32 error = RegQueryValueExW(key, what == 5 ? L"EditFlags" : extra, NULL, NULL, out, bytes); // else ASSOCDATA_VALUE
    RegCloseKey(key);
    return error ? 0x80070000u | error : 0;
}
static u32 get_enum(Assoc *a, u32 flags, u32 what, const u16 *extra, const Guid *iid, void **out) {
    (void)a, (void)flags, (void)what, (void)extra, (void)iid;
    if (out) *out = NULL;
    return NOT_DONE; // as on Windows
}
static const void *const methods[] = {query, add_ref, release, init, get_string, get_key, get_data, get_enum};
EXPORT u32 AssocCreate(Guid class_id, const Guid *iid, void **out) {
    static const Guid known = {0xa07034fd, 0x6caa, 0x4954, {0xac, 0x3f, 0x97, 0xa2, 0x72, 0x16, 0xf9, 0x8a}};
    if (!out) return POINTER;
    *out = NULL;
    if (__builtin_memcmp(&class_id, &known, 16)) return NO_CLASS;
    Assoc *a = malloc(sizeof *a);
    if (!a) return OOM;
    a->vt = methods, a->refs = 1, a->name[0] = 0;
    u32 hr = query(a, iid, out);
    release(a);
    return hr;
}

// Cuts the number off the text and returns it.
EXPORT int PathParseIconLocationW(u16 *text) {
    if (!text) return 0;
    u16 *comma = NULL, *end = text;
    for (; *end; ++end) if (*end == ',') comma = end;
    int number = 0;
    if (comma) {
        const u16 *p = comma + 1;
        while (*p == ' ') ++p;
        int minus = *p == '-';
        for (p += minus; *p >= '0' && *p <= '9' && number < 100000000; ++p) number = number * 10 + (*p - '0');
        if (minus) number = -number;
        *comma = 0, end = comma;
    }
    u16 *from = text;
    while (*from == ' ' || *from == '"') ++from;
    while (end > from && (end[-1] == ' ' || end[-1] == '"')) --end;
    __builtin_memmove(text, from, (size_t)(end - from) * sizeof *text);
    text[end - from] = 0;
    return number;
}
