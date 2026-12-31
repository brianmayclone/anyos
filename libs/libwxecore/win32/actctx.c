// SPDX-License-Identifier: MIT
// Activation contexts for manifests embedded in mapped PE images. The loader
// retains these images until process exit. Never search the host for assemblies.
#include "resource.h"
#include "xml_parser.h"

typedef uintptr_t Handle;
DISPATCH_IMPORT int __stdcall GetModuleHandleExA(u32, const char *, Handle *);
DISPATCH_IMPORT Handle __stdcall GetModuleHandleW(const u16 *);
DISPATCH_IMPORT u32 __stdcall GetLastError(void);
DISPATCH_IMPORT int __stdcall MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
DISPATCH_IMPORT u32 __stdcall FlsAlloc(void (__stdcall *)(void *));
DISPATCH_IMPORT int __stdcall FlsFree(u32);
DISPATCH_IMPORT void *__stdcall FlsGetValue(u32);
DISPATCH_IMPORT int __stdcall FlsSetValue(u32, void *);
extern u16 wxe_uppercase(u16);
extern void *malloc(size_t);
extern void free(void *);

enum {
    INVALID_HANDLE = 6, NO_MEMORY = 8, NOT_SUPPORTED = 50, INVALID_PARAMETER = 87,
    SMALL_BUFFER = 122, MODULE_MISSING = 126, RESOURCE_MISSING = 1814,
    BAD_MANIFEST = 14005, KEY_NOT_FOUND = 14007,
    ACTIVE = 4, MODULE = 8, ADDRESS = 16, NO_ADDREF = 0x80000000u,
    MANIFEST = 24, PROCESS_MANIFEST = 1, ISOLATION_AWARE = 2,
    RESOURCE_NAME_VALID = 8, HMODULE_VALID = 128, CAPACITY = 128
};

static int fail(u32 error) {
    SetLastError(error);
    return 0;
}

static int equal(XmlSlice slice, const u16 *s, int fold) {
    for (u32 i = 0; i < slice.len; ++i) {
        u16 c = slice.p[i];
        if (!s[i] || (fold ? wxe_uppercase(c) != wxe_uppercase(s[i]) : c != s[i]))
            return 0;
    }
    return !s[slice.len];
}

static XmlSlice attribute(const XmlNode *node, const u16 *name) {
    for (u32 i = 1; i <= node->attributes; ++i)
        if (equal(node[i].name, name, 0))
            return node[i].value;
    return (XmlSlice){0};
}

static int valid_manifest(const XmlTree *tree) {
    const XmlNode *root = tree->nodes + tree->root;
    return equal(root->name, L"assembly", 0) &&
           equal(attribute(root, L"xmlns"), L"urn:schemas-microsoft-com:asm.v1", 0) &&
           equal(attribute(root, L"manifestVersion"), L"1.0", 0);
}

// Cached process (#1) and isolation-aware module (#2) contexts have one
// permanent reference. Explicit CreateActCtx contexts are caller-owned.
typedef struct {
    Handle id, module;
    u32 resource, refs;
    XmlTree *tree;
} Context;
static Context contexts[CAPACITY];
static u32 context_lock, serial;
static void lock(void) {
    while (__atomic_exchange_n(&context_lock, 1, __ATOMIC_ACQUIRE))
        __asm__ volatile("pause");
}
static void unlock(void) {
    __atomic_store_n(&context_lock, 0, __ATOMIC_RELEASE);
}

static Context *retain(Handle id) {
    Context *ctx = contexts + (id % CAPACITY);
    lock();
    if (ctx->id != id || !id || ctx->refs == UINT32_MAX)
        ctx = NULL;
    else
        ++ctx->refs;
    unlock();
    if (!ctx)
        fail(INVALID_HANDLE);
    return ctx;
}

void WIN(AddRefActCtx, 4) AddRefActCtx(Handle id) {
    if (id)
        retain(id);
}

void WIN(ReleaseActCtx, 4) ReleaseActCtx(Handle id) {
    if (!id)
        return;
    XmlTree *free_tree = NULL;
    Context *ctx = contexts + (id % CAPACITY);
    lock();
    if (ctx->id == id && ctx->refs > (ctx->resource != 0) && !--ctx->refs) {
        free_tree = ctx->tree;
        *ctx = (Context){0};
    }
    unlock();
    xml_release(free_tree);
}

static Handle cached(Handle module, u32 resource) {
    for (u32 i = 0; i < CAPACITY; ++i)
        if (contexts[i].module == module && contexts[i].resource == resource)
            return contexts[i].id;
    return 0;
}

// A query for an image with no associated manifest succeeds with a null
// handle. An explicit CreateActCtx request for a missing resource fails.
static Handle from_image(Handle module, const u16 *name, u32 cache) {
    Handle id = 0;
    if (cache) {
        lock();
        id = cached(module, cache);
        unlock();
        if (id)
            return id;
    }
    Resource *r = FindResourceW(module, name, (const u16 *)MANIFEST);
    if (!r)
        return cache && GetLastError() == RESOURCE_MISSING ? 0 : UINTPTR_MAX;
    XmlError error = {0};
    XmlTree *tree = xml_parse_file((const u8 *)r->address, r->length, 0, &error);
    if (!tree || !valid_manifest(tree)) {
        xml_release(tree);
        fail(error.code == 0x8007000e ? NO_MEMORY : BAD_MANIFEST);
        return UINTPTR_MAX;
    }
    // XML parsing and allocations stay outside the lock. A concurrent
    // query may already have published this module's immutable context.
    lock();
    if (cache)
        id = cached(module, cache);
    for (u32 i = 0; !id && i < CAPACITY; ++i) {
        if (!contexts[i].id) {
            id = 0x4c000000u | ((++serial & 0x1ffffu) * CAPACITY) | i;
            contexts[i] = (Context){id, module, cache, 1, tree};
            tree = NULL;
        }
    }
    unlock();
    xml_release(tree);
    if (!id) {
        fail(NO_MEMORY);
        return UINTPTR_MAX;
    }
    return id;
}

static Handle image_at(Handle address) {
    Handle base = 0;
    return address && GetModuleHandleExA(6, (const char *)address, &base) ? base : 0;
}

typedef struct {
    u32 size, flags;
    const u16 *source;
    u16 architecture, language;
    const u16 *directory, *resource, *application;
    Handle module;
} Activation;
// What both forms check before they look at the text of the resource name.
static int acceptable(const Activation *a) {
    if (!a || a->size != sizeof *a || (a->flags & ~255u))
        return fail(INVALID_PARAMETER);
    if (a->flags != (HMODULE_VALID | RESOURCE_NAME_VALID))
        return fail(NOT_SUPPORTED);
    if (!a->resource || !a->module || image_at(a->module) != a->module)
        return fail(INVALID_PARAMETER);
    return 1;
}
Handle WIN(CreateActCtxW, 4) CreateActCtxW(const Activation *a) {
    return acceptable(a) ? from_image(a->module, a->resource, 0) : UINTPTR_MAX;
}
// The same layout with narrow text. The resource name is the only text that
// the accepted flags let the wide form read.
Handle WIN(CreateActCtxA, 4) CreateActCtxA(const Activation *a) {
    u16 name[256];
    if (!acceptable(a))
        return UINTPTR_MAX;
    if ((uintptr_t)a->resource <= 65535)
        return from_image(a->module, a->resource, 0);
    if (!MultiByteToWideChar(0, 0, (const char *)a->resource, -1, name, 256))
        return UINTPTR_MAX;
    return from_image(a->module, name, 0);
}

// FLS owns one stack per thread and drops all outstanding activation
// references when a thread exits without explicit deactivation.
typedef struct Frame {
    Handle id, cookie;
    struct Frame *next;
} Frame;
static u32 slot = UINT32_MAX, next_cookie;

static void __stdcall unwind(void *value) {
    Frame *f = value;
    while (f) {
        Frame *next = f->next;
        ReleaseActCtx(f->id);
        free(f);
        f = next;
    }
}

static Frame *top(void) {
    u32 index = __atomic_load_n(&slot, __ATOMIC_ACQUIRE);
    return index == UINT32_MAX ? NULL : FlsGetValue(index);
}

int WIN(ActivateActCtx, 8) ActivateActCtx(Handle id, Handle *cookie) {
    if (!cookie)
        return fail(INVALID_PARAMETER);
    u32 index = __atomic_load_n(&slot, __ATOMIC_ACQUIRE);
    if (index == UINT32_MAX) {
        u32 candidate = FlsAlloc(unwind);
        if (candidate == UINT32_MAX)
            return fail(NO_MEMORY);
        if (__atomic_compare_exchange_n(&slot, &index, candidate, 0, __ATOMIC_ACQ_REL, __ATOMIC_ACQUIRE))
            index = candidate;
        else
            FlsFree(candidate);
    }
    if (id && !retain(id))
        return 0;
    Frame *f = malloc(sizeof *f);
    if (f)
        *f = (Frame){id, 0, top()};
    if (!f || !FlsSetValue(index, f)) {
        free(f);
        ReleaseActCtx(id);
        return fail(NO_MEMORY);
    }
    do {
        f->cookie = __atomic_add_fetch(&next_cookie, 1, __ATOMIC_RELAXED);
    } while (!f->cookie);
    *cookie = f->cookie;
    return 1;
}

int WIN(DeactivateActCtx, 8) DeactivateActCtx(u32 flags, Handle cookie) {
    Frame *first = top(), *last = first;
    if (flags == 1) // DEACTIVATE_ACTCTX_FLAG_FORCE_EARLY_DEACTIVATION
        while (last && last->cookie != cookie)
            last = last->next;
    if (flags > 1 || !last || last->cookie != cookie)
        return fail(INVALID_PARAMETER);
    if (!FlsSetValue(__atomic_load_n(&slot, __ATOMIC_ACQUIRE), last->next))
        return 0;
    last->next = NULL;
    unwind(first);
    return 1;
}

int WIN(GetCurrentActCtx, 4) GetCurrentActCtx(Handle *result) {
    if (!result)
        return fail(INVALID_PARAMETER);
    Frame *f = top();
    *result = f ? f->id : 0;
    return !*result || retain(*result);
}

typedef struct {
    Handle id;
    u32 flags;
} BasicInfo;
int WIN(QueryActCtxW, 28)
    QueryActCtxW(u32 flags, Handle input, const void *sub, u32 kind,
                 BasicInfo *out, size_t capacity, size_t *written) {
    u32 mode = flags & ~NO_ADDREF;
    if (sub || (mode != 0 && mode != ACTIVE && mode != MODULE && mode != ADDRESS) ||
        (mode == ACTIVE && input))
        return fail(INVALID_PARAMETER);
    if (kind != 1) // ActivationContextBasicInformation
        return fail(NOT_SUPPORTED);
    if (written)
        *written = sizeof *out;
    if (capacity < sizeof *out)
        return fail(SMALL_BUFFER);
    if (!out)
        return fail(INVALID_PARAMETER);
    Handle id = input;
    if (mode == ACTIVE) {
        Frame *f = top();
        id = f ? f->id : 0;
    } else if (mode == ADDRESS || mode == MODULE) {
        Handle module = image_at(input);
        if (!module || (mode == MODULE && module != input))
            return fail(MODULE_MISSING);
        id = from_image(module, (const u16 *)ISOLATION_AWARE, ISOLATION_AWARE);
        if (id == UINTPTR_MAX)
            return 0;
    }
    if (id && !retain(id))
        return 0;
    if (flags & NO_ADDREF)
        ReleaseActCtx(id);
    *out = (BasicInfo){id, 0};
    return 1;
}

typedef struct {
    u32 size, version;
    const void *data;
    u32 length;
    const void *global;
    u32 global_length;
    const void *section;
    u32 section_length;
    Handle context;
    u32 roster, flags;
    struct {
        const void *info, *section;
        u32 length;
        const void *global;
        u32 global_length;
    } assembly;
} KeyedData;
_Static_assert(sizeof(KeyedData) == (sizeof(Handle) == 8 ? 112 : 64), "ACTCTX_SECTION_KEYED_DATA");

// Files of dependent assemblies are resolved by the loader, which knows the
// store, publisher policy and private assemblies of this process.
#ifdef _M_IX86
extern u32 wxe_call(u32, u32, u32, u32, u32);
static u32 WxeBoundFile(const u16 *name, u16 *out, u32 capacity) {
    return wxe_call(0x31e, (u32)name, (u32)out, capacity, 0);
}
#else
DISPATCH_IMPORT u32 WxeBoundFile(const u16 *, u16 *, u32);
#endif

// For a root-assembly file the key is already the base file name. Its
// redirection record has no additional path segments, and the assembly
// directory is supplied by the roster. No dependency is inferred from
// the existence of a DLL in System32.
typedef struct {
    u32 size, flags, total_path_bytes, segments, offset;
} Redirection;
static const Redirection local_file = {sizeof(Redirection), 2, 0, 0, 0};

static int declares_file(const XmlTree *tree, const u16 *key) {
    for (u32 i = tree->nodes[tree->root].first; i; i = tree->nodes[i].next) {
        const XmlNode *file = tree->nodes + i;
        if (file->type == XML_ELEMENT && equal(file->name, L"file", 0) &&
            equal(attribute(file, L"name"), key, 1))
            return 1;
    }
    return 0;
}

int WIN(FindActCtxSectionStringW, 20)
    FindActCtxSectionStringW(u32 flags, const void *extension, u32 section, const u16 *key, KeyedData *out) {
    if (extension || !key || !*key || !out || out->size < offsetof(KeyedData, flags))
        return fail(INVALID_PARAMETER);
    if (section != 2 || flags & ~1u)
        return fail(NOT_SUPPORTED);
    for (const u16 *p = key; *p; ++p)
        if (*p == '\\' || *p == '/' || *p == ':')
            return fail(NOT_SUPPORTED);
    Frame *f = top();
    Handle id = f ? f->id : 0;
    if (!id)
        id = from_image(GetModuleHandleW(NULL), (const u16 *)PROCESS_MANIFEST, PROCESS_MANIFEST);
    if (id == UINTPTR_MAX)
        return 0;
    Context *ctx = id ? retain(id) : NULL;
    if (id && !ctx)
        return 0;
    int root = ctx && declares_file(ctx->tree, key);
    if (!root && !WxeBoundFile(key, NULL, 0)) {
        ReleaseActCtx(id);
        return fail(KEY_NOT_FOUND);
    }
    // Older callers supply the prefix ending at ulAssemblyRosterIndex.
    KeyedData result = {.size = out->size, .version = 1, .data = &local_file,
                        .length = sizeof local_file, .section = &local_file,
                        .section_length = sizeof local_file, .context = flags ? id : 0, .roster = root ? 1 : 2};
    __builtin_memcpy(out, &result, out->size < sizeof result ? offsetof(KeyedData, flags) : sizeof result);
    if (!flags)
        ReleaseActCtx(id);
    return 1;
}
