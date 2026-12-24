// SPDX-License-Identifier: MIT
#include "package_menu.h"
#include "link_properties.h"
#include "shell_link.h"
#include "xml_query.h"
#ifdef _M_IX86
#define SYSTEM
#else
#define SYSTEM __declspec(dllimport)
#endif
SYSTEM int __stdcall DeleteFileW(const u16 *);
uintptr_t __stdcall FindFirstFileW(const u16 *, void *);
int __stdcall FindNextFileW(uintptr_t, void *);
int __stdcall FindClose(uintptr_t);
u32 __stdcall PropVariantClear(void *);

enum { PATH = 512, TITLE = 100, TOO_LONG = 0x800700ceu, BAD_MANIFEST = 0x80080204u, NO_MEMORY = 0x8007000eu };
static const u16 menu[] = L"C:\\ProgramData\\Microsoft\\Windows\\Start Menu\\Programs\\";
static const LinkGuid link_wide = {{0xf9, 0x14, 2, [8] = 0xc0, [15] = 0x46}};
static const LinkGuid link_file = {{0x0b, 1, [8] = 0xc0, [15] = 0x46}};
static const LinkGuid link_store = {{0xeb, 0x8e, 0x6d, 0x88, 0xf2, 0x8c, 0x46, 0x44, 0x8d, 2, 0xcd, 0xba, 0x1d, 0xbd, 0xcf, 0x99}};
static const LinkGuid factory = {{1, [8] = 0xc0, [15] = 0x46}};
static const LinkKey application_id = {
    {{0x55, 0x28, 0x4c, 0x9f, 0x79, 0x9f, 0x39, 0x4b, 0xa8, 0xd0, 0xe1, 0xd4, 0x2d, 0xe1, 0xd5, 0xf3}}, 5};

typedef struct { const void *const *v; } Object;
#define METHOD(o, slot, ...) ((u32(__stdcall *)(void *, __VA_ARGS__))(o)->v[slot])
static void drop(Object *o) {
    if (o) ((u32(__stdcall *)(void *))o->v[2])(o);
}
static u32 ask(Object *o, const LinkGuid *iid, Object **out) { return METHOD(o, 0, const void *, void *)(o, iid, out); }

typedef struct { Object *link, *file, *store; } Shortcut;
static void close(Shortcut *s) {
    drop(s->store);
    drop(s->file);
    drop(s->link);
}
static u32 open(Shortcut *s) {
    Object *maker = NULL;
    *s = (Shortcut){0};
    u32 hr = wxe_link_factory(&factory, (void **)&maker);
    if (!hr) hr = METHOD(maker, 3, void *, const void *, void *)(maker, NULL, &link_wide, &s->link);
    drop(maker);
    if (!hr) hr = ask(s->link, &link_file, &s->file);
    if (!hr) hr = ask(s->link, &link_store, &s->store);
    return hr;
}

static u32 append(u16 *out, u32 at, u32 units, const u16 *text) {
    u32 n = package_length(text);
    if (at >= units || n >= units - at) return units;
    __builtin_memcpy(out + at, text, (n + 1) * 2);
    return at + n;
}
static u32 write(const u16 *path, const u16 *target, const u16 *folder, const u16 *id) {
    Shortcut s;
    u32 hr = open(&s);
    if (!hr) hr = METHOD(s.link, 20, const u16 *)(s.link, target);
    if (!hr) hr = METHOD(s.link, 9, const u16 *)(s.link, folder);
    if (!hr) {
        LinkVariant value = {.type = 31, .pointer = (void *)id};
        hr = METHOD(s.store, 6, const void *, const void *)(s.store, &application_id, &value);
    }
    if (!hr) hr = METHOD(s.file, 6, const u16 *, int)(s.file, path, 1);
    close(&s);
    return hr;
}

// The name of the entry. Texts from the resources of the package are not read.
static int title(const XmlTree *tree, u32 visual, const PackageIdentity *p, u16 out[TITLE]) {
    static const u16 resource[] = L"ms-resource:";
    XmlSlice name = xml_attribute(tree, visual, L"DisplayName");
    if (!name.len || (name.len >= 12 && package_same(name.p, resource, 12)))
        name = (XmlSlice){p->name, package_length(p->name)};
    if (!xml_copy(out, TITLE, name)) return 0;
    for (u16 *c = out; *c; ++c)
        if (*c < 32 || *c == '\\' || *c == '/' || *c == ':' || *c == '*' || *c == '?' || *c == '"' || *c == '<' ||
            *c == '>' || *c == '|')
            *c = '-';
    return out[0] != '.';
}

// The prefix of this element differs between manifests.
static u32 visual_elements(const XmlTree *tree, u32 application) {
    for (u32 i = tree->nodes[application].first; i; i = tree->nodes[i].next) {
        XmlSlice name = tree->nodes[i].name;
        for (u32 k = 0; k < name.len; ++k)
            if (name.p[k] == ':') {
                name = (XmlSlice){name.p + k + 1, name.len - k - 1};
                break;
            }
        if (tree->nodes[i].type == XML_ELEMENT && xml_is(name, L"VisualElements")) return i;
    }
    return 0;
}

__attribute__((noinline)) static u32 add(const XmlTree *tree, u32 application, const PackageIdentity *p) {
    u16 name[TITLE], program[260], path[PATH], target[PATH], id[PACKAGE_FAMILY + 66];
    u32 visual = visual_elements(tree, application);
    XmlSlice identifier = xml_attribute(tree, application, L"Id");
    if (!visual || xml_is(xml_attribute(tree, visual, L"AppListEntry"), L"none")) return 0;
    if (!xml_copy(program, 260, xml_attribute(tree, application, L"Executable")) || !program[0]) return 0;
    u32 n = append(id, 0, sizeof id / 2, p->family);
    if (!title(tree, visual, p, name) || !identifier.len || n + 2 + identifier.len > sizeof id / 2) return BAD_MANIFEST;
    id[n++] = '!';
    xml_copy(id + n, sizeof id / 2 - n, identifier);
    n = append(path, 0, PATH, menu);
    n = append(path, n, PATH, name);
    n = append(path, n, PATH, L".lnk");
    u32 m = append(target, 0, PATH, p->root);
    m = append(target, m, PATH, L"\\");
    m = append(target, m, PATH, program);
    return n < PATH && m < PATH ? write(path, target, p->root, id) : TOO_LONG;
}

u32 package_menu_add(const PackageIdentity *p, const u8 *manifest, u32 bytes) {
    package_menu_remove(p);
    XmlError error;
    XmlTree *tree = xml_parse_file(manifest, bytes, 0, &error);
    if (!tree) return BAD_MANIFEST;
    u32 status = 0, list = xml_child(tree, tree->root, L"Applications");
    for (u32 node = list ? tree->nodes[list].first : 0; node && !status; node = tree->nodes[node].next)
        if (tree->nodes[node].type == XML_ELEMENT && xml_is(tree->nodes[node].name, L"Application")) status = add(tree, node, p);
    xml_release(tree);
    return status;
}

static int belongs(const u16 *path, const u16 *family) {
    Shortcut s;
    LinkVariant value = {0};
    u32 hr = open(&s);
    if (!hr) hr = METHOD(s.file, 5, const u16 *, u32)(s.file, path, 0);
    if (!hr) hr = METHOD(s.store, 5, const void *, void *)(s.store, &application_id, &value);
    int found = 0;
    if (!hr && value.type == 31) {
        const u16 *id = value.pointer;
        u32 n = package_length(family);
        found = package_length(id) > n && package_same(id, family, n) && id[n] == '!';
    }
    PropVariantClear(&value);
    close(&s);
    return found;
}
void package_menu_remove(const PackageIdentity *p) {
    union { uint64_t align; u8 bytes[592]; } data; // WIN32_FIND_DATAW
    u16 path[PATH];
    u32 n = append(path, 0, PATH, menu);
    append(path, n, PATH, L"*.lnk");
    uintptr_t find = FindFirstFileW(path, &data);
    if (find == UINTPTR_MAX) return;
    do {
        if (append(path, n, PATH, (const u16 *)(data.bytes + 44)) < PATH && belongs(path, p->family)) DeleteFileW(path);
    } while (FindNextFileW(find, &data));
    FindClose(find);
}
