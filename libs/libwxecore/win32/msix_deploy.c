// SPDX-License-Identifier: MIT
#include "msix_deploy.h"
#include "authenticode.h"
#include "msix_archive.h"
#include "package_identity.h"
#include "package_menu.h"
#include "xml_query.h"
#include <bearssl_hash.h>
#ifdef _M_IX86
#define SYSTEM
#else
#define SYSTEM __declspec(dllimport)
#endif
SYSTEM uintptr_t __stdcall CreateFileW(const u16 *, u32, u32, void *, u32, u32, uintptr_t);
SYSTEM int __stdcall WriteFile(uintptr_t, const void *, u32, u32 *, void *);
SYSTEM int __stdcall CloseHandle(uintptr_t);
SYSTEM int __stdcall CreateDirectoryW(const u16 *, void *);
SYSTEM int __stdcall RemoveDirectoryW(const u16 *);
SYSTEM int __stdcall DeleteFileW(const u16 *);
SYSTEM u32 __stdcall GetLastError(void);
uintptr_t __stdcall FindFirstFileW(const u16 *, void *);
int __stdcall FindNextFileW(uintptr_t, void *);
int __stdcall FindClose(uintptr_t);
u32 wxe_trust_package(Bytes signature, AuthPackage *digests, u16 *publisher, u32 units);
enum {
    PATH = 1024,
    BAD_MANIFEST = 0x80080204u, BAD_BLOCK_MAP = 0x80080205u, BAD_BLOCK = 0x80080207u,
    BAD_DIGEST = 0x80096010u, WRONG_PUBLISHER = 0x8007000bu,
    IN_USE = 0x80073d02u, DOWNGRADE = 0x80073d06u, WRONG_ARCHITECTURE = 0x80073d10u, NOT_INSTALLED = 0x80073cf1u,
    BUFFER = 1 << 20,
};
static const u16 packages[] = L"C:\\Program Files\\WindowsApps";

static u32 last_error(void) {
    u32 error = GetLastError();
    return 0x80070000u | (error ? error : 5);
}
static void digest_of(const u8 *data, u32 bytes, u8 out[32]) {
    br_sha256_context hash;
    br_sha256_init(&hash);
    br_sha256_update(&hash, data, bytes);
    br_sha256_out(&hash, out);
}
static int join(u16 *out, const u16 *folder, const u16 *name) {
    u32 a = package_length(folder), b = package_length(name);
    if (a + b + 2 > PATH)
        return 0;
    __builtin_memmove(out, folder, a * 2);
    out[a] = '\\';
    __builtin_memcpy(out + a + 1, name, (b + 1) * 2);
    return 1;
}

// ---- What is signed
typedef struct {
    MsixArchive *archive;
    u8 *blocks;
    u32 block_bytes;
    PackageIdentity *identity;
} Verified;
static u32 load_checked(MsixArchive *a, const u16 *name, u32 limit, const u8 *expected, u8 **data, u32 *bytes) {
    u8 digest[32];
    u32 status = msix_load(a, msix_find(a, name), limit, data, bytes);
    if (status)
        return status;
    digest_of(*data, *bytes, digest);
    if (!__builtin_memcmp(digest, expected, sizeof digest))
        return 0;
    free(*data);
    *data = NULL;
    return BAD_DIGEST;
}
static u32 verify_signature(MsixArchive *a, u16 *publisher, u32 units, u8 **blocks, u32 *block_bytes) {
    u8 *signature, *data, contents[32], directory[32];
    u32 bytes, status;
    AuthPackage expected;
    if (!a->signature)
        return AUTH_NO_SIGNATURE;
    if ((status = msix_load(a, a->signature, 1 << 20, &signature, &bytes)))
        return status;
    status = bytes < 5 || __builtin_memcmp(signature, "PKCX", 4) ? AUTH_BAD_MESSAGE :
             wxe_trust_package((Bytes){signature + 4, bytes - 4}, &expected, publisher, units);
    free(signature);
    if (status || (status = msix_digests(a, contents, directory)))
        return status;
    if (__builtin_memcmp(contents, expected.contents, 32) || __builtin_memcmp(directory, expected.directory, 32))
        return BAD_DIGEST;
    if ((status = load_checked(a, L"[Content_Types].xml", 16 << 20, expected.types, &data, &bytes)))
        return status;
    free(data);
    static const u16 integrity[] = L"AppxMetadata\\CodeIntegrity.cat";
    if (expected.has_integrity) {
        if ((status = load_checked(a, integrity, 64 << 20, expected.integrity, &data, &bytes)))
            return status;
        free(data);
    } else if (msix_find(a, integrity)) {
        return BAD_DIGEST;
    }
    return load_checked(a, L"AppxBlockMap.xml", XML_BYTE_LIMIT, expected.blocks, blocks, block_bytes);
}

// ---- Files
static int digit(u16 c) {
    return c >= 'A' && c <= 'Z' ? c - 'A' : c >= 'a' && c <= 'z' ? c - 'a' + 26 : c >= '0' && c <= '9' ? c - '0' + 52 :
           c == '+' ? 62 : c == '/' ? 63 : -1;
}
// 32 bytes are 43 characters and one "=".
static int block_digest(XmlSlice text, u8 out[32]) {
    u32 bits = 0, have = 0, used = 0;
    if (text.len != 44 || text.p[43] != '=')
        return 0;
    for (u32 i = 0; i < 43; ++i) {
        int v = digit(text.p[i]);
        if (v < 0)
            return 0;
        bits = bits << 6 | (u32)v;
        have += 6;
        if (have >= 8)
            out[used++] = (u8)(bits >> (have -= 8));
    }
    return !(bits & 3);
}
typedef struct {
    const XmlTree *map;
    u32 block; // the next Block element
    uintptr_t file;
    u8 *buffer;
    u32 used;
    MsixProgress progress;
    void *context;
    uint64_t done, total;
    u32 percent;
} Writer;
static u32 next_block(const XmlTree *map, u32 node) {
    while (node && (map->nodes[node].type != XML_ELEMENT || !xml_is(map->nodes[node].name, L"Block")))
        node = map->nodes[node].next;
    return node;
}
static u32 flush(Writer *w) {
    u32 n = w->used, written;
    w->used = 0;
    if (!n || w->file == UINTPTR_MAX)
        return 0;
    return WriteFile(w->file, w->buffer, n, &written, NULL) && written == n ? 0 : last_error();
}
static u32 write_block(void *context, const u8 *data, u32 bytes) {
    Writer *w = context;
    u8 expected[32], found[32];
    if (!w->block || !block_digest(xml_attribute(w->map, w->block, L"Hash"), expected))
        return BAD_BLOCK_MAP;
    digest_of(data, bytes, found);
    if (__builtin_memcmp(expected, found, 32))
        return BAD_BLOCK;
    w->block = next_block(w->map, w->map->nodes[w->block].next);
    __builtin_memcpy(w->buffer + w->used, data, bytes);
    w->used += bytes;
    w->done += bytes;
    // In KiB, the 32-bit build has no division of larger numbers.
    u32 kib = (u32)(w->total >> 10), percent = kib ? (u32)(w->done >> 10) * 100 / kib : 100;
    if (percent != w->percent && w->progress)
        w->progress(w->context, percent);
    w->percent = percent;
    return w->used > BUFFER - MSIX_BLOCK ? flush(w) : 0;
}
// Creates the folders of PATH below its first ROOT units.
static u32 make_folders(u16 *path, u32 root) {
    for (u32 i = root + 1; path[i]; ++i)
        if (path[i] == '\\') {
            path[i] = 0;
            int ok = CreateDirectoryW(path, NULL) || GetLastError() == 183;
            path[i] = '\\';
            if (!ok)
                return last_error();
        }
    return 0;
}
static int number(XmlSlice text, uint64_t *out) {
    *out = 0;
    if (!text.len || text.len > 15)
        return 0;
    for (u32 i = 0; i < text.len; ++i) {
        if (text.p[i] < '0' || text.p[i] > '9')
            return 0;
        *out = *out * 10 + text.p[i] - '0';
    }
    return 1;
}
static MsixEntry *entry_of(MsixArchive *a, XmlSlice name, u32 *hint) {
    // The block map normally lists the files in the order of the archive.
    for (u32 i = 0; i < a->count; ++i) {
        MsixEntry *e = &a->entries[(*hint + i) % a->count];
        if (!e->used && xml_is(name, e->name)) {
            *hint = (u32)(e - a->entries) + 1;
            return e;
        }
    }
    return NULL;
}
static int signed_elsewhere(const u16 *name) {
    static const u16 *const names[] = {L"AppxBlockMap.xml", L"AppxSignature.p7x", L"[Content_Types].xml",
                                       L"AppxMetadata\\CodeIntegrity.cat"};
    for (u32 i = 0; i < 4; ++i)
        if (package_length(name) == package_length(names[i]) && package_same(name, names[i], package_length(name)))
            return 1;
    return 0;
}
// Only files of the block map reach the disk. ROOT is NULL for a first pass
// that finds the manifest and checks the list itself.
static u32 walk(MsixArchive *a, const XmlTree *map, const u16 *root, Writer *w, u8 **manifest, u32 *manifest_bytes) {
    u32 node = xml_child(map, 0, L"BlockMap"), hint = 0, length = root ? package_length(root) : 0;
    if (!node || !xml_is(xml_attribute(map, node, L"HashMethod"), L"http://www.w3.org/2001/04/xmlenc#sha256"))
        return BAD_BLOCK_MAP;
    for (u32 i = 0; i < a->count; ++i) a->entries[i].used = 0;
    for (u32 i = map->nodes[node].first; i; i = map->nodes[i].next) {
        if (map->nodes[i].type != XML_ELEMENT || !xml_is(map->nodes[i].name, L"File"))
            continue;
        uint64_t size;
        MsixEntry *e = entry_of(a, xml_attribute(map, i, L"Name"), &hint);
        if (!e || signed_elsewhere(e->name) || !number(xml_attribute(map, i, L"Size"), &size) || size != e->size)
            return BAD_BLOCK_MAP;
        e->used = 1;
        w->block = next_block(map, map->nodes[i].first);
        if (!root) {
            w->total += size;
            if (!xml_is((XmlSlice){e->name, package_length(e->name)}, L"AppxManifest.xml"))
                continue;
            if (*manifest || !size || size > BUFFER / 2)
                return BAD_MANIFEST;
            w->file = UINTPTR_MAX;
            u32 status = msix_extract(a, e, write_block, w);
            if (status || !(*manifest = malloc((u32)size)))
                return status ? status : MSIX_NO_MEMORY;
            __builtin_memcpy(*manifest, w->buffer, *manifest_bytes = (u32)size);
            w->used = 0;
            continue;
        }
        u16 path[PATH];
        if (!join(path, root, e->name))
            return 0x800700ce; // ERROR_FILENAME_EXCED_RANGE
        w->file = CreateFileW(path, 0x40000000u, 0, NULL, 1, 0x80, 0);
        if (w->file == UINTPTR_MAX) {
            u32 status = make_folders(path, length);
            if (status)
                return status;
            w->file = CreateFileW(path, 0x40000000u, 0, NULL, 1, 0x80, 0);
            if (w->file == UINTPTR_MAX)
                return last_error();
        }
        u32 status = msix_extract(a, e, write_block, w);
        u32 late = flush(w);
        CloseHandle(w->file);
        if (status || late)
            return status ? status : late;
        if (w->block)
            return BAD_BLOCK_MAP;
    }
    for (u32 i = 0; i < a->count; ++i)
        if (!a->entries[i].used && !signed_elsewhere(a->entries[i].name))
            return BAD_BLOCK_MAP;
    return root || *manifest ? 0 : (u32)MSIX_MISSING;
}

// Deletes the tree at PATH. PATH has PATH units and is restored.
static u32 delete_tree(u16 *path, u32 depth) {
    struct { u32 attributes; u8 times[24]; u32 size[2], reserved[2]; u16 name[260], alternate[14]; } found;
    u32 n = package_length(path), status = 0;
    if (depth > 32 || n + 3 > PATH)
        return MSIX_CORRUPT;
    path[n] = '\\', path[n + 1] = '*', path[n + 2] = 0;
    uintptr_t h = FindFirstFileW(path, &found);
    path[n] = 0;
    if (h != UINTPTR_MAX) {
        do {
            if (found.name[0] == '.' && (!found.name[1] || (found.name[1] == '.' && !found.name[2])))
                continue;
            if (!join(path, path, found.name)) {
                status = MSIX_CORRUPT;
            } else if ((found.attributes & 0x410) == 0x410) {
                // Only the link, never what it refers to.
                if (!RemoveDirectoryW(path)) status = IN_USE;
            } else if (found.attributes & 0x10) {
                u32 one = delete_tree(path, depth + 1);
                if (one) status = one;
            } else if (!DeleteFileW(path)) {
                status = IN_USE;
            }
            path[n] = 0;
        } while (FindNextFileW(h, &found));
        FindClose(h);
    }
    if (!RemoveDirectoryW(path) && GetLastError() != 2 && GetLastError() != 3 && !status)
        status = IN_USE;
    return status;
}

// Is this version, or a newer one, already there?
static u32 older(const PackageIdentity *p, PackageEntry **old, int *same) {
    PackageSearch s = {.family = p->family, .split = package_length(p->name)};
    int err = package_find(&s);
    *old = s.head;
    *same = 0;
    if (err)
        return 0x80070000u | (u32)err;
    for (PackageEntry *e = s.head; e; e = e->next) {
        u16 root[260];
        PackageIdentity *there;
        if (package_length(p->full) + 1 == e->length && package_same(p->full, e->name, e->length)) {
            // Repair it if the files are gone.
            *same = !package_value(e->name, L"PackageRootFolder", root, 260) && !package_read(root, NULL, &there);
            if (*same)
                free(there);
        } else if (!package_value(e->name, L"PackageRootFolder", root, 260) && !package_read(root, NULL, &there)) {
            int newer = there->version > p->version;
            free(there);
            if (newer)
                return DOWNGRADE;
        }
    }
    return 0;
}
static u32 install(MsixArchive *a, const XmlTree *map, const PackageIdentity *p, Writer *w) {
    u16 root[PATH];
    PackageEntry *old = NULL;
    int same;
    u32 status = older(p, &old, &same);
    if (!status && !same) {
        CreateDirectoryW(packages, NULL);
        join(root, packages, p->full);
        // Files without a registration are left over from an interrupted run.
        status = delete_tree(root, 0);
        if (!status && !CreateDirectoryW(root, NULL))
            status = last_error();
        if (!status)
            status = walk(a, map, root, w, NULL, NULL);
        if (!status) {
            int err = package_register(p->full, root);
            status = err ? 0x80070000u | (u32)err : 0;
        }
        if (status)
            delete_tree(root, 0);
        // An older version that still runs keeps its files, not its entry.
        for (PackageEntry *e = status ? NULL : old; e; e = e->next)
            if (package_length(p->full) + 1 != e->length || !package_same(p->full, e->name, e->length))
                msix_remove(e->name);
    }
    package_free(old);
    return status;
}
// A package whose signature, publisher and block map were verified.
enum { PUBLISHER_UNITS = 1024 };
typedef struct {
    MsixArchive *archive;
    u16 *publisher; // and an XmlError behind it
    u8 *blocks, *manifest;
    u32 block_bytes, manifest_bytes;
    XmlTree *map;
    PackageIdentity *identity;
    Writer writer;
} Checked;
static void close_checked(Checked *c) {
    if (c->identity) free(c->identity);
    if (c->map) xml_release(c->map);
    if (c->manifest) free(c->manifest);
    if (c->blocks) free(c->blocks);
    if (c->publisher) free(c->publisher);
    if (c->writer.buffer) free(c->writer.buffer);
    if (c->archive) msix_close(c->archive);
}
// Close the result in any case.
static u32 open_checked(const u16 *path, Checked *c) {
    *c = (Checked){.writer = {.file = UINTPTR_MAX}};
    u32 status = msix_open(path, &c->archive);
    if (status) {
        c->archive = NULL;
        return status;
    }
    c->publisher = malloc(PUBLISHER_UNITS * 2 + sizeof(XmlError));
    c->writer.buffer = malloc(BUFFER);
    if (!c->publisher || !c->writer.buffer)
        return MSIX_NO_MEMORY;
    status = verify_signature(c->archive, c->publisher, PUBLISHER_UNITS, &c->blocks, &c->block_bytes);
    if (status)
        return status;
    c->map = xml_parse_file(c->blocks, c->block_bytes, 0, (XmlError *)(c->publisher + PUBLISHER_UNITS));
    if (!c->map)
        return BAD_BLOCK_MAP;
    c->writer.map = c->map;
    status = walk(c->archive, c->map, NULL, &c->writer, &c->manifest, &c->manifest_bytes);
    if (status)
        return status;
    if (package_parse(c->manifest, c->manifest_bytes, NULL, &c->identity))
        return BAD_MANIFEST;
    const PackageIdentity *p = c->identity;
    u32 n = package_length(c->publisher);
    if (n != package_length(p->publisher) || __builtin_memcmp(c->publisher, p->publisher, n * 2))
        return WRONG_PUBLISHER;
    return p->architecture != 9 && p->architecture != 11 && p->architecture ? WRONG_ARCHITECTURE : 0;
}

// Texts that are only in the resources of the package are not read.
static void describe(const XmlTree *tree, u32 parent, const u16 *name, const u16 *otherwise, u16 *out, u32 units) {
    static const u16 resource[] = L"ms-resource:";
    u32 i = parent ? xml_child(tree, parent, name) : 0;
    XmlSlice text = {NULL, 0};
    for (u32 k = i ? tree->nodes[i].first : 0; k && !text.len; k = tree->nodes[k].next)
        if (tree->nodes[k].type == XML_TEXT || tree->nodes[k].type == XML_CDATA)
            text = tree->nodes[k].value;
    if (!text.len || (text.len >= 12 && package_same(text.p, resource, 12)))
        text = (XmlSlice){otherwise, package_length(otherwise)};
    if (text.len >= units)
        text.len = units - 1;
    xml_copy(out, units, text);
}
u32 msix_describe(const u16 *path, MsixSummary *out) {
    Checked c;
    u32 status = open_checked(path, &c);
    *out = (MsixSummary){0};
    XmlTree *tree = NULL;
    if (!status && !(tree = xml_parse_file(c.manifest, c.manifest_bytes, 0, (XmlError *)(c.publisher + PUBLISHER_UNITS))))
        status = BAD_MANIFEST;
    if (!status) {
        const PackageIdentity *p = c.identity;
        u32 properties = xml_child(tree, tree->root, L"Properties");
        describe(tree, properties, L"DisplayName", p->name, out->name, MSIX_TEXT);
        describe(tree, properties, L"PublisherDisplayName", p->publisher, out->publisher, MSIX_TEXT);
        out->version = p->version;
        u16 folder[4];
        out->installed = package_value(p->full, L"PackageRootFolder", folder, 4) != 2;
        xml_release(tree);
    }
    close_checked(&c);
    return status;
}

u32 msix_add(const u16 *path, MsixProgress progress, void *context, u16 full[PACKAGE_NAME]) {
    Checked c;
    full[0] = 0;
    u32 status = open_checked(path, &c);
    if (!status) {
        c.writer.done = 0;
        c.writer.progress = progress;
        c.writer.context = context;
        status = install(c.archive, c.map, c.identity, &c.writer);
    }
    if (!status) {
        __builtin_memcpy(full, c.identity->full, sizeof c.identity->full);
        // The package works without its entry in the menu.
        PackageIdentity *installed = NULL;
        u16 *root = c.publisher; // no longer needed
        if (join(root, packages, full) && !package_read(root, NULL, &installed)) {
            package_menu_add(installed, c.manifest, c.manifest_bytes);
            free(installed);
        }
    }
    close_checked(&c);
    return status;
}
u32 msix_remove(const u16 *full) {
    u16 path[PATH], expected[sizeof packages / 2 + PACKAGE_NAME];
    if (package_value(full, L"PackageRootFolder", path, 260))
        return NOT_INSTALLED;
    PackageIdentity *p = NULL;
    package_read(path, NULL, &p); // the menu needs the family
    int err = package_unregister(full);
    if (p) {
        if (!err) package_menu_remove(p);
        free(p);
    }
    if (err)
        return 0x80070000u | (u32)err;
    // A package registered from another folder keeps its files.
    join(expected, packages, full);
    u32 n = package_length(expected);
    return package_length(path) == n && package_same(path, expected, n) ? delete_tree(path, 0) : 0;
}

// For the installer program, which is a process of its own.
u32 WIN(WxeDescribePackage, 8) WxeDescribePackage(const u16 *path, MsixSummary *out) { return msix_describe(path, out); }
u32 WIN(WxeAddPackage, 16) WxeAddPackage(const u16 *path, MsixProgress progress, void *context, u16 *full) {
    return msix_add(path, progress, context, full);
}
u32 WIN(WxeRemovePackage, 4) WxeRemovePackage(const u16 *full) { return msix_remove(full); }
