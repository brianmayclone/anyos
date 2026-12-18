// SPDX-License-Identifier: MIT
// Read-only shell folder discovery, instantiated through com.c. Objects
// keep immutable metadata. Existence and permissions are checked on each
// GetPath in the current WXE context, just as for SHGetKnownFolderPath.
#pragma once
#include "known_folder_data.h"

extern void *malloc(size_t);
extern void free(void *);
void *API CoTaskMemAlloc(size_t);
void API CoTaskMemFree(void *);
uint32_t API SHGetKnownFolderPath(const uint8_t *, uint32_t, uintptr_t, uint16_t **);

static const Guid kf_class = {{0x30,0xc7,0xf0,0x4d,0x9d,0xdf,0xe3,0x4a,0x91,0x53,0xaa,0x6b,0x82,0xe9,0x79,0x5a}};
static const Guid kf_manager = {{0x72,0xd8,0xe2,0x8b,0xaa,0x86,0x47,0x4d,0xb7,0x76,0x32,0xcc,0xa4,0x0c,0x70,0x18}};
static const Guid kf_folder = {{0x7e,0xaf,0xa7,0x3a,0x36,0x9b,0x0c,0x42,0xa8,0xe3,0xf7,0x7d,0x46,0x74,0xa4,0x88}};
static const void *const kf_factory_vt[5], *const kf_manager_vt[13], *const kf_folder_vt[12];

typedef struct {
    const void *const *vt;
    uint32_t refs;
    const KnownFolderInfo *info;
} FolderObject;

static uint32_t API kf_add_ref(FolderObject *o) {
    return __atomic_add_fetch(&o->refs, 1, __ATOMIC_RELAXED);
}
static uint32_t API kf_release(FolderObject *o) {
    uint32_t refs = __atomic_sub_fetch(&o->refs, 1, __ATOMIC_ACQ_REL);
    if (!refs)
        free(o);
    return refs;
}
static uint32_t API kf_query(FolderObject *o, const Guid *iid, void **out) {
    static const Guid unknown = {{[8] = 0xc0, [15] = 0x46}};
    static const Guid factory = {{1, [8] = 0xc0, [15] = 0x46}};
    if (!out)
        return BAD_PTR;
    *out = NULL;
    if (!iid)
        return INVALID_ARG;
    const Guid *type = o->vt == kf_factory_vt ? &factory : o->info ? &kf_folder : &kf_manager;
    if (!equal_id(iid, type) && !equal_id(iid, &unknown))
        return 0x80004002u;
    kf_add_ref(o);
    *out = o;
    return 0;
}
static uint32_t kf_make(const void *const *vt, const KnownFolderInfo *info, const Guid *iid, void **out) {
    *out = NULL;
    FolderObject *o = malloc(sizeof *o);
    if (!o)
        return 0x8007000eu;
    *o = (FolderObject){vt, 1, info};
    uint32_t hr = kf_query(o, iid, out);
    kf_release(o);
    return hr;
}
static uint32_t API kf_create(FolderObject *o, void *outer, const Guid *iid, void **out) {
    (void)o;
    if (!out)
        return BAD_PTR;
    *out = NULL;
    if (outer)
        return 0x80040110u;
    return kf_make(kf_manager_vt, NULL, iid, out);
}
static uint32_t API kf_lock(FolderObject *o, int lock) {
    (void)o; (void)lock;
    // This built-in class remains available for the process lifetime.
    return 0;
}

static Guid kf_guid(const KnownFolderInfo *info) {
    Guid g;
    for (unsigned j = 0; j < 16; ++j)
        g.bytes[j] = info->guid[j];
    return g;
}
static int kf_csidl(const KnownFolderInfo *info) {
    if (info->kind == 101)
        return 37; // CSIDL_SYSTEM
    return info->kind < 100 ? info->kind : -1;
}
static uint32_t API kf_from_csidl(FolderObject *o, int id, Guid *out) {
    (void)o;
    if (!out)
        return BAD_PTR;
    *out = (Guid){0};
    if (id == 16)
        id = 0; // CSIDL_DESKTOPDIRECTORY
    for (unsigned i = 0; id >= 0 && i < KF_COUNT; ++i)
        if (kf_csidl(&known_folders[i]) == id) {
            *out = kf_guid(&known_folders[i]);
            return 0;
        }
    return INVALID_ARG;
}
static uint32_t API kf_to_csidl(FolderObject *o, const Guid *id, int *out) {
    (void)o;
    if (!out)
        return BAD_PTR;
    const KnownFolderInfo *info = id ? known_folder_info(id->bytes) : NULL;
    *out = info ? kf_csidl(info) : -1;
    return *out < 0 ? INVALID_ARG : 0;
}
static uint32_t API kf_ids(FolderObject *o, Guid **out, uint32_t *count) {
    (void)o;
    if (!out || !count)
        return BAD_PTR;
    *count = 0;
    *out = CoTaskMemAlloc(KF_COUNT * sizeof(Guid));
    if (!*out)
        return 0x8007000eu;
    for (unsigned j = 0; j < KF_COUNT; ++j)
        (*out)[j] = kf_guid(&known_folders[j]);
    *count = KF_COUNT;
    return 0;
}
static uint32_t API kf_get(FolderObject *o, const Guid *id, void **out) {
    (void)o;
    if (!out)
        return BAD_PTR;
    *out = NULL;
    const KnownFolderInfo *info = id ? known_folder_info(id->bytes) : NULL;
    return info ? kf_make(kf_folder_vt, info, &kf_folder, out) : INVALID_ARG;
}
static unsigned kf_fold(unsigned c) {
    return c >= 'A' && c <= 'Z' ? c + 32 : c;
}
static uint32_t API kf_by_name(FolderObject *o, const uint16_t *name, void **out) {
    (void)o;
    if (!out)
        return BAD_PTR;
    *out = NULL;
    if (!name || !*name)
        return INVALID_ARG;
    for (unsigned i = 0; i < KF_COUNT; ++i) {
        const KnownFolderInfo *info = &known_folders[i];
        unsigned j = 0;
        while (name[j] && kf_fold(name[j]) == kf_fold(info->name[j]))
            ++j;
        if (!name[j] && !info->name[j])
            return kf_make(kf_folder_vt, info, &kf_folder, out);
    }
    return INVALID_ARG;
}

static uint32_t API kf_id(FolderObject *o, Guid *out) {
    if (!out)
        return BAD_PTR;
    *out = kf_guid(o->info);
    return 0;
}
static uint32_t API kf_category(FolderObject *o, uint32_t *out) {
    if (!out)
        return BAD_PTR;
    *out = o->info->category;
    return 0;
}
static uint32_t API kf_path(FolderObject *o, uint32_t flags, uint16_t **out) {
    if (!out)
        return BAD_PTR;
    return SHGetKnownFolderPath(o->info->guid, flags, 0, out);
}
static uint32_t API kf_redirect_caps(FolderObject *o, uint32_t *out) {
    (void)o;
    if (!out)
        return BAD_PTR;
    *out = 0;
    return 0;
}

typedef struct {
    uint32_t category;
    uint16_t *name, *description;
    Guid parent;
    uint16_t *relative, *parsing, *tooltip, *localized, *icon, *security;
    uint32_t attributes, flags;
    Guid type;
} FolderDefinition;
_Static_assert(sizeof(FolderDefinition) == (sizeof(void *) == 4 ? 76 : 112),
               "KNOWNFOLDER_DEFINITION ABI");

static uint32_t API kf_type(FolderObject *o, Guid *out) {
    if (!out)
        return BAD_PTR;
    // WXE has no registered Shell view templates.
    (void)o;
    *out = (Guid){0};
    return 0;
}

static uint16_t *kf_string(const char *s) {
    size_t n = 0;
    while (s[n])
        ++n;
    uint16_t *out = CoTaskMemAlloc((n + 1) * sizeof(*out));
    if (out)
        for (size_t j = 0; j <= n; ++j)
            out[j] = s[j];
    return out;
}

static uint32_t API kf_definition(FolderObject *o, FolderDefinition *out) {
    if (!out)
        return BAD_PTR;
    *out = (FolderDefinition){0};
    FolderDefinition d = {.category = o->info->category};
    d.name = kf_string(o->info->name);
    if (!d.name)
        return 0x8007000eu;
    kf_type(o, &d.type);

    // Fixed destinations use GetPath. Only publish relative paths when
    // their parent is another registered folder in this profile.
    static const struct {
        uint8_t kind, parent;
        const char *relative;
    } children[] = {
        {0, 40, "Desktop"},
        {2, 11, "Programs"},
        {5, 40, "Documents"},
        {11, 26, "Microsoft\\Windows\\Start Menu"},
        {22, 35, "Microsoft\\Windows\\Start Menu"},
        {23, 22, "Programs"},
        {26, 40, "AppData\\Roaming"},
        {28, 40, "AppData\\Local"},
        {100, 40, "AppData\\LocalLow"},
    };
    for (unsigned j = 0; j < sizeof children / sizeof *children; ++j) {
        if (children[j].kind != o->info->kind)
            continue;
        uint32_t hr = kf_from_csidl(o, children[j].parent, &d.parent);
        if (hr || !(d.relative = kf_string(children[j].relative))) {
            CoTaskMemFree(d.name);
            return hr ? hr : 0x8007000eu;
        }
        break;
    }
    *out = d;
    return 0;
}

// Keep unsupported slots ABI-correct on both x86 stdcall and Win64.
static uint32_t API kf_unsupported1(FolderObject *o, uintptr_t a) {
    (void)o; (void)a;
    return NOT_IMPL;
}
static uint32_t API kf_unsupported2(FolderObject *o, uintptr_t a, uintptr_t b) {
    (void)o; (void)a; (void)b;
    return NOT_IMPL;
}
static uint32_t API kf_unsupported3(FolderObject *o, uintptr_t a, uintptr_t b, void **out) {
    (void)o; (void)a; (void)b;
    if (out)
        *out = NULL;
    return NOT_IMPL;
}
static uint32_t API kf_redirect(FolderObject *o, const Guid *id, uintptr_t hwnd, uint32_t flags,
                                const uint16_t *path, uint32_t count, const Guid *skip, uint16_t **error) {
    (void)o; (void)id; (void)hwnd; (void)flags; (void)path; (void)count; (void)skip;
    if (error)
        *error = NULL;
    return NOT_IMPL;
}

static const void *const kf_factory_vt[5] = {
    kf_query, kf_add_ref, kf_release, kf_create, kf_lock
};
static const void *const kf_manager_vt[13] = {
    kf_query, kf_add_ref, kf_release, kf_from_csidl, kf_to_csidl, kf_ids, kf_get, kf_by_name,
    kf_unsupported2, kf_unsupported1, kf_unsupported3, kf_unsupported2, kf_redirect
};
static const void *const kf_folder_vt[12] = {
    kf_query, kf_add_ref, kf_release, kf_id, kf_category, kf_unsupported3, kf_path, kf_unsupported2,
    kf_unsupported2, kf_type, kf_redirect_caps, kf_definition
};
