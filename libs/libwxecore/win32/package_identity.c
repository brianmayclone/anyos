// SPDX-License-Identifier: MIT
#include "package_identity.h"
#include "xml_query.h"
#include <bearssl_hash.h>
#ifdef _M_IX86
#define SYSTEM
#else
#define SYSTEM __declspec(dllimport)
#endif
SYSTEM u32 __stdcall GetModuleFileNameW(uintptr_t, u16 *, u32);
SYSTEM uintptr_t __stdcall CreateFileW(const u16 *, u32, u32, void *, u32, u32, uintptr_t);
SYSTEM int __stdcall GetFileSizeEx(uintptr_t, int64_t *);
SYSTEM int __stdcall ReadFile(uintptr_t, void *, u32, u32 *, void *);
SYSTEM int __stdcall CloseHandle(uintptr_t);
enum { BAD_MANIFEST = 15602, MANIFEST_LIMIT = 4 << 20 }; // ERROR_INSTALL_INVALID_PACKAGE

static int identifier(const u16 *s) {
    if (!*s)
        return 0;
    while (*s && package_name_char(*s)) ++s;
    return !*s;
}
// Four numbers without leading signs, each below 65536.
static int version(XmlSlice s, uint64_t *out) {
    u32 at = 0;
    *out = 0;
    for (u32 part = 0; part < 4; ++part) {
        u32 value = 0, start = at;
        while (at < s.len && s.p[at] >= '0' && s.p[at] <= '9' && at - start < 5)
            value = value * 10 + s.p[at++] - '0';
        if (at == start || value > 65535 || (part < 3 ? at >= s.len || s.p[at++] != '.' : at != s.len))
            return 0;
        *out = *out << 16 | value;
    }
    return 1;
}
static const struct { const u16 *name; u32 value; } architectures[] = {
    {L"x86", 0}, {L"arm", 5}, {L"x64", 9}, {L"neutral", 11}, {L"arm64", 12},
};
static u32 append(u16 *out, u32 at, const u16 *text) {
    u32 n = package_length(text);
    __builtin_memcpy(out + at, text, (n + 1) * 2);
    return at + n;
}
static u32 append_number(u16 *out, u32 at, u32 value) {
    u16 digits[6];
    u32 n = 0;
    do digits[n++] = '0' + value % 10; while (value /= 10);
    while (n) out[at++] = digits[--n];
    return at;
}
// The first 64 bits of the SHA-256 of the name and a zero, five per character.
static void publisher_id(const u16 *publisher, u16 out[PACKAGE_PUBLISHER_ID]) {
    static const char letters[] = "0123456789abcdefghjkmnpqrstvwxyz";
    u8 digest[32];
    br_sha256_context hash;
    br_sha256_init(&hash);
    br_sha256_update(&hash, publisher, package_length(publisher) * 2);
    br_sha256_out(&hash, digest);
    digest[8] = 0;
    for (u32 i = 0; i < 13; ++i) {
        u32 bit = i * 5, pair = digest[bit / 8] << 8 | digest[bit / 8 + 1];
        out[i] = letters[pair >> (11 - bit % 8) & 31];
    }
    out[13] = 0;
}
static int same_program(XmlSlice a, const u16 *b) {
    if (a.len != package_length(b))
        return 0;
    for (u32 i = 0; i < a.len; ++i) {
        u16 x = a.p[i] == '/' ? '\\' : a.p[i], y = b[i] == '/' ? '\\' : b[i];
        if (!package_same(&x, &y, 1))
            return 0;
    }
    return 1;
}
// A helper program without an entry of its own belongs to the only application.
static int application(const XmlTree *tree, u32 package, const u16 *program, u16 id[65]) {
    u32 list = xml_child(tree, package, L"Applications"), found = 0, count = 0, only = 0;
    for (u32 i = list ? tree->nodes[list].first : 0; i; i = tree->nodes[i].next) {
        if (tree->nodes[i].type != XML_ELEMENT || !xml_is(tree->nodes[i].name, L"Application"))
            continue;
        ++count;
        only = i;
        if (!found && program && same_program(xml_attribute(tree, i, L"Executable"), program))
            found = i;
    }
    if (!found && count == 1)
        found = only;
    id[0] = 0;
    return !found || (xml_copy(id, 65, xml_attribute(tree, found, L"Id")) && identifier(id));
}
static int build(const XmlTree *tree, const u16 *program, PackageIdentity **out) {
    u32 package = xml_child(tree, 0, L"Package"), node = package ? xml_child(tree, package, L"Identity") : 0;
    if (!node)
        return BAD_MANIFEST;
    XmlSlice publisher = xml_attribute(tree, node, L"Publisher"), arch = xml_attribute(tree, node, L"ProcessorArchitecture");
    if (!publisher.len || publisher.len > 8192)
        return BAD_MANIFEST;
    PackageIdentity *p = malloc(sizeof *p + (publisher.len + 1) * 2);
    if (!p)
        return 8;
    p->publisher = (u16 *)(p + 1);
    p->root[0] = 0;
    const u16 *arch_name = L"neutral";
    p->architecture = 11;
    u16 id[65];
    int ok = xml_copy(p->publisher, publisher.len + 1, publisher) &&
             xml_copy(p->name, 51, xml_attribute(tree, node, L"Name")) && identifier(p->name) && package_length(p->name) > 2 &&
             xml_copy(p->resource, 31, xml_attribute(tree, node, L"ResourceId")) && (!p->resource[0] || identifier(p->resource)) &&
             version(xml_attribute(tree, node, L"Version"), &p->version) && application(tree, package, program, id);
    if (ok && arch.len) {
        ok = 0;
        for (u32 i = 0; i < sizeof architectures / sizeof *architectures; ++i)
            if (xml_is(arch, architectures[i].name)) {
                p->architecture = architectures[i].value;
                arch_name = architectures[i].name;
                ok = 1;
            }
    }
    if (!ok) {
        free(p);
        return BAD_MANIFEST;
    }
    publisher_id(p->publisher, p->publisher_id);
    u32 n = append(p->family, 0, p->name);
    p->family[n++] = '_';
    append(p->family, n, p->publisher_id);
    n = append(p->full, 0, p->name);
    for (u32 i = 0; i < 4; ++i) {
        p->full[n++] = i ? '.' : '_';
        n = append_number(p->full, n, (u32)(p->version >> (48 - i * 16)) & 65535);
    }
    p->full[n++] = '_';
    n = append(p->full, n, arch_name);
    p->full[n++] = '_';
    n = append(p->full, n, p->resource);
    p->full[n++] = '_';
    append(p->full, n, p->publisher_id);
    p->application[0] = 0;
    if (id[0]) {
        n = append(p->application, 0, p->family);
        p->application[n++] = '!';
        append(p->application, n, id);
    }
    *out = p;
    return 0;
}
int package_parse(const u8 *manifest, u32 bytes, const u16 *program, PackageIdentity **out) {
    *out = NULL;
    XmlError error;
    XmlTree *tree = xml_parse_file(manifest, bytes, 0, &error);
    if (!tree)
        return BAD_MANIFEST;
    int err = build(tree, program, out);
    xml_release(tree);
    return err;
}
int package_read(const u16 *root, const u16 *program, PackageIdentity **out) {
    static const u16 leaf[] = L"\\AppxManifest.xml";
    u16 path[260 + sizeof leaf / 2];
    u32 n = package_length(root);
    *out = NULL;
    if (n >= 260)
        return 206;
    append(path, append(path, 0, root), leaf);
    uintptr_t file = CreateFileW(path, 0x80000000u, 1, NULL, 3, 0, 0);
    if (file == UINTPTR_MAX)
        return 2;
    int64_t size = 0;
    u32 got = 0;
    u8 *text = GetFileSizeEx(file, &size) && size > 0 && size <= MANIFEST_LIMIT ? malloc((u32)size) : NULL;
    int err = text && ReadFile(file, text, (u32)size, &got, NULL) && got == (u32)size ? 0 : BAD_MANIFEST;
    CloseHandle(file);
    if (!err)
        err = package_parse(text, got, program, out);
    if (text)
        free(text);
    if (!err)
        append((*out)->root, 0, root);
    return err;
}
PackageIdentity *package_of(const u16 *path, u32 n) {
    u16 root[260];
    PackageIdentity *found = NULL;
    PackageSearch all = {0};
    if (n && !package_find(&all))
        for (PackageEntry *e = all.head; e && !found; e = e->next) {
            if (package_value(e->name, L"PackageRootFolder", root, 260))
                continue;
            u32 length = package_length(root);
            if (!length || length >= n || path[length] != '\\' || !package_same(path, root, length) ||
                package_read(root, path + length + 1, &found))
                continue;
            // The registration names one version. Another manifest is not it.
            if (package_length(found->full) + 1 != e->length || !package_same(found->full, e->name, e->length)) {
                free(found);
                found = NULL;
            }
        }
    package_free(all.head);
    return found;
}
static PackageIdentity *look_up(void) {
    u16 path[1024];
    u32 n = GetModuleFileNameW(0, path, 1024);
    return n < 1024 ? package_of(path, n) : NULL;
}
const PackageIdentity *package_current(void) {
    static const PackageIdentity none, *known;
    const PackageIdentity *p = __atomic_load_n(&known, __ATOMIC_ACQUIRE);
    if (!p) {
        PackageIdentity *made = look_up();
        const PackageIdentity *mine = made ? made : &none;
        // Concurrent first queries may look at the same time. One result stays.
        if (__atomic_compare_exchange_n(&known, &p, mine, 0, __ATOMIC_RELEASE, __ATOMIC_ACQUIRE))
            p = mine;
        else if (made)
            free(made);
    }
    return p == &none ? NULL : p;
}
