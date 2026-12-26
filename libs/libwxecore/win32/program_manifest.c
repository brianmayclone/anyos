// SPDX-License-Identifier: MIT
// Reads the manifest of the program and those of the private assemblies that
// it depends on, once per process, when COM first asks for an entry.
// Manifests inside the DLL of a private assembly are not read yet.
#include "program_manifest.h"
#include "resource.h"
#include "xml_parser.h"

uintptr_t __stdcall GetModuleHandleW(const u16 *);
u32 __stdcall GetModuleFileNameW(uintptr_t, u16 *, u32);
uintptr_t __stdcall CreateFileW(const u16 *, u32, u32, const void *, u32, u32, uintptr_t);
int __stdcall GetFileSizeEx(uintptr_t, int64_t *);
int __stdcall ReadFile(uintptr_t, void *, u32, u32 *, void *);
int __stdcall CloseHandle(uintptr_t);
u32 __stdcall CLSIDFromString(const u16 *, void *);
extern u16 wxe_uppercase(u16);
extern void *malloc(size_t);
extern void free(void *);

enum { PATH_UNITS = 520, BUCKETS = 1024, MAX_ENTRIES = 32768, MAX_DEPTH = 8, MAX_FILE = 8 * 1024 * 1024 };
typedef enum { ASSEMBLY, CLASS, PROXY, TYPELIB } Kind;
typedef struct Entry {
    struct Entry *next;
    Kind kind;
    u8 id[16], class[16], library[16]; // library: the type library of an interface
    u16 major, minor, model[16];
    const u16 *text; // the path of the file, or the name of the assembly
} Entry;
static Entry *buckets[BUCKETS];
static u32 entries, state; // 0 = not read, 1 = being read, 2 = done

static u32 length(const u16 *s) {
    u32 n = 0;
    while (s[n]) ++n;
    return n;
}
static int text_is(XmlSlice s, const u16 *text) {
    u32 i = 0;
    for (; i < s.len && text[i]; ++i)
        if (s.p[i] != text[i]) return 0;
    return i == s.len && !text[i];
}
static int element_is(const XmlNode *node, const u16 *name) {
    return node->type == XML_ELEMENT && text_is(node->name, name);
}
static XmlSlice attribute(const XmlNode *node, const u16 *name) {
    for (u32 i = 1; i <= node->attributes; ++i)
        if (text_is(node[i].name, name)) return node[i].value;
    return (XmlSlice){0};
}
static int guid_in(const XmlNode *node, const u16 *name, u8 *out) {
    XmlSlice s = attribute(node, name);
    u16 text[39];
    if (s.len != 38) return 0;
    __builtin_memcpy(text, s.p, 38 * sizeof *text);
    text[38] = 0;
    return !CLSIDFromString(text, out);
}
static const u16 *copy(const u16 *s) {
    size_t bytes = (length(s) + 1) * sizeof *s;
    u16 *p = malloc(bytes);
    if (p) __builtin_memcpy(p, s, bytes);
    return p;
}
static int join(u16 *path, const u16 *directory, XmlSlice name, const u16 *more) {
    u32 at = length(directory), tail = length(more);
    if (!name.len || at + name.len + tail >= PATH_UNITS) return 0;
    for (u32 i = 0; i < name.len; ++i) // stay below the directory
        if (name.p[i] == ':' || (name.p[i] == '.' && i + 1 < name.len && name.p[i + 1] == '.')) return 0;
    __builtin_memcpy(path, directory, at * sizeof *path);
    __builtin_memcpy(path + at, name.p, name.len * sizeof *path);
    __builtin_memcpy(path + at + name.len, more, (tail + 1) * sizeof *path);
    return 1;
}
static u32 number_in(XmlSlice s, u32 *at) {
    u32 v = 0;
    while (*at < s.len && s.p[*at] >= '0' && s.p[*at] <= '9' && v < 65536) v = v * 10 + s.p[(*at)++] - '0';
    ++*at;
    return v;
}

// ---- Entries. The first declaration of an identifier wins.
static u32 bucket(Kind kind, const u8 *id) {
    u32 h = 2166136261u ^ kind;
    for (u32 i = 0; i < 16; ++i) h = (h ^ id[i]) * 16777619u;
    return h % BUCKETS;
}
static Entry *find(Kind kind, const void *id) {
    for (Entry *e = buckets[bucket(kind, id)]; e; e = e->next)
        if (e->kind == kind && !__builtin_memcmp(e->id, id, 16)) return e;
    return NULL;
}
static void insert(const Entry *entry) {
    Entry *e = entries < MAX_ENTRIES ? malloc(sizeof *e) : NULL;
    if (!e) return;
    *e = *entry;
    e->next = NULL;
    Entry **at = &buckets[bucket(e->kind, e->id)];
    while (*at) at = &(*at)->next;
    *at = e;
    ++entries;
}
static void add_class(const u8 *id, const u16 *path, XmlSlice model) {
    Entry e = {.kind = CLASS, .text = path};
    if (find(CLASS, id) || model.len >= sizeof e.model / sizeof *e.model) return;
    __builtin_memcpy(e.id, id, 16);
    if (model.len) __builtin_memcpy(e.model, model.p, model.len * sizeof *e.model);
    insert(&e);
}
static void add_proxy(const u8 *iid, const u8 *class, const XmlNode *node) {
    Entry e = {.kind = PROXY};
    if (find(PROXY, iid)) return;
    __builtin_memcpy(e.id, iid, 16);
    __builtin_memcpy(e.class, class, 16);
    guid_in(node, L"tlbid", e.library);
    insert(&e);
}
static void add_file(const XmlTree *tree, const XmlNode *file, const u16 *directory) {
    u16 joined[PATH_UNITS];
    const u16 *path = NULL;
    for (u32 k = file->first; k; k = tree->nodes[k].next) {
        const XmlNode *node = tree->nodes + k;
        const int library = element_is(node, L"typelib"), class = element_is(node, L"comClass"),
                  proxy = element_is(node, L"comInterfaceProxyStub");
        u8 id[16], server[16];
        if (!(library || class || proxy) || !guid_in(node, library ? L"tlbid" : class ? L"clsid" : L"iid", id)) continue;
        if (!path && (!join(joined, directory, attribute(file, L"name"), L"") || !(path = copy(joined)))) return;
        if (library) {
            Entry e = {.kind = TYPELIB, .text = path};
            u32 at = 0;
            XmlSlice version = attribute(node, L"version");
            __builtin_memcpy(e.id, id, 16);
            e.major = (u16)number_in(version, &at);
            e.minor = (u16)number_in(version, &at);
            insert(&e);
        } else if (class) {
            add_class(id, path, attribute(node, L"threadingModel"));
        } else {
            // The interface identifier names the server if nothing else does.
            if (!guid_in(node, L"proxyStubClsid32", server)) __builtin_memcpy(server, id, 16);
            add_proxy(id, server, node);
            XmlSlice model = attribute(node, L"threadingModel");
            add_class(server, path, model.len ? model : (XmlSlice){L"Both", 4});
        }
    }
}

// ---- Manifests
static XmlTree *read_tree(const u16 *path) {
    uintptr_t file = CreateFileW(path, 0x80000000u, 7, NULL, 3, 0, 0);
    if (file == UINTPTR_MAX) return NULL;
    int64_t size = 0;
    u8 *data = NULL;
    XmlTree *tree = NULL;
    u32 at = 0, got;
    if (GetFileSizeEx(file, &size) && size > 0 && size <= MAX_FILE && (data = malloc((size_t)size)))
        while (at < size && ReadFile(file, data + at, (u32)size - at, &got, NULL) && got) at += got;
    CloseHandle(file);
    XmlError *error = data && at == size ? malloc(sizeof *error) : NULL;
    if (error) tree = xml_parse_file(data, at, 0, error);
    free(error);
    free(data);
    return tree;
}
static int first_visit(XmlSlice name) {
    Entry e = {.kind = ASSEMBLY};
    u32 h[4] = {2166136261u, 1, 2, 3};
    for (u32 i = 0; i < name.len; ++i)
        for (u32 k = 0; k < 4; ++k) h[k] = (h[k] ^ wxe_uppercase(name.p[i])) * (16777619u + 2 * k);
    __builtin_memcpy(e.id, h, 16);
    if (find(ASSEMBLY, e.id)) return 0;
    insert(&e);
    return 1;
}
static void read_manifest(const XmlTree *tree, const u16 *application, const u16 *directory, int depth);
static void read_assembly(XmlSlice name, const u16 *application, int depth) {
    // NAME.manifest next to the program, or in a directory of that name.
    u16 path[PATH_UNITS];
    if (depth >= MAX_DEPTH || !first_visit(name) || !join(path, application, name, L".manifest")) return;
    XmlTree *tree = read_tree(path);
    if (!tree) {
        u16 inner[PATH_UNITS];
        if (!join(inner, application, name, L"\\") || !join(path, inner, name, L".manifest")) return;
        if (!(tree = read_tree(path))) return;
    }
    u32 cut = 0;
    for (u32 i = 0; path[i]; ++i)
        if (path[i] == '\\') cut = i + 1;
    path[cut] = 0;
    read_manifest(tree, application, path, depth + 1);
    xml_release(tree);
}
static void read_dependency(const XmlTree *tree, const XmlNode *node, const u16 *application, int depth) {
    for (u32 k = node->first; k; k = tree->nodes[k].next) {
        if (!element_is(tree->nodes + k, L"dependentAssembly")) continue;
        for (u32 a = tree->nodes[k].first; a; a = tree->nodes[a].next) {
            const XmlNode *id = tree->nodes + a;
            // Only private assemblies can lie next to the program.
            if (element_is(id, L"assemblyIdentity") && !attribute(id, L"publicKeyToken").len)
                read_assembly(attribute(id, L"name"), application, depth);
        }
    }
}
static void read_manifest(const XmlTree *tree, const u16 *application, const u16 *directory, int depth) {
    if (!element_is(tree->nodes + tree->root, L"assembly")) return;
    for (u32 i = tree->nodes[tree->root].first; i; i = tree->nodes[i].next) {
        const XmlNode *node = tree->nodes + i;
        u8 iid[16], class[16];
        if (element_is(node, L"file")) add_file(tree, node, directory);
        else if (element_is(node, L"dependency")) read_dependency(tree, node, application, depth);
        else if (element_is(node, L"comInterfaceExternalProxyStub") && guid_in(node, L"iid", iid) &&
                 guid_in(node, L"proxyStubClsid32", class))
            add_proxy(iid, class, node);
    }
}
static void read_program(void) {
    u16 directory[PATH_UNITS];
    u32 n = GetModuleFileNameW(0, directory, PATH_UNITS), cut = 0;
    if (!n || n >= PATH_UNITS) return;
    for (u32 i = 0; i < n; ++i)
        if (directory[i] == '\\') cut = i + 1;
    directory[cut] = 0;
    Resource *r = FindResourceW(GetModuleHandleW(NULL), (const u16 *)1, (const u16 *)24);
    XmlError *error = r ? malloc(sizeof *error) : NULL;
    XmlTree *tree = error ? xml_parse_file((const u8 *)r->address, r->length, 0, error) : NULL;
    free(error);
    if (tree) read_manifest(tree, directory, directory, 0);
    xml_release(tree);
}
static void ready(void) {
    if (__atomic_load_n(&state, __ATOMIC_ACQUIRE) == 2) return;
    u32 none = 0;
    if (__atomic_compare_exchange_n(&state, &none, 1, 0, __ATOMIC_ACQ_REL, __ATOMIC_ACQUIRE)) {
        read_program();
        __atomic_store_n(&state, 2, __ATOMIC_RELEASE);
    }
    while (__atomic_load_n(&state, __ATOMIC_ACQUIRE) != 2) Sleep(1);
}

int wxe_manifest_class(const void *clsid, ManifestClass *out) {
    ready();
    const Entry *e = find(CLASS, clsid);
    if (e) *out = (ManifestClass){e->text, e->model};
    return e != NULL;
}
int wxe_manifest_proxy(const void *iid, void *clsid) {
    ready();
    const Entry *e = find(PROXY, iid);
    if (e) __builtin_memcpy(clsid, e->class, 16);
    return e != NULL;
}
const u16 *wxe_manifest_typelib(const void *id, u16 major, u16 minor) {
    ready();
    for (const Entry *e = buckets[bucket(TYPELIB, id)]; e; e = e->next)
        if (e->kind == TYPELIB && !__builtin_memcmp(e->id, id, 16) && e->major == major && e->minor >= minor)
            return e->text;
    return NULL;
}
const u16 *wxe_manifest_interface_library(const void *iid) {
    ready();
    const Entry *e = find(PROXY, iid), *library = e ? find(TYPELIB, e->library) : NULL;
    return library ? library->text : NULL;
}
