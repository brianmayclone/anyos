// SPDX-License-Identifier: MIT
// Read-only catalog metadata. Opening a CTL does not grant trust or
// authenticate a member. Signature and chain policy belong to WinVerifyTrust.
#pragma once

typedef struct {
    u32 size;
    u16 *tag;
    u32 flags, length;
    u8 *value;
    u32 reserved;
} CatalogAttribute, *CatalogAttributePtr;
_Static_assert(sizeof(CatalogAttribute) == (sizeof(void *) == 8 ? 40 : 24), "CRYPTCATATTRIBUTE");

enum { MAX_CATALOG_ATTRS = 128 };
typedef struct {
    uintptr_t handle;
    u32 count;
    CatalogAttribute attrs[MAX_CATALOG_ATTRS];
    u8 data[];
} Catalog;

static Catalog *catalogs[32];

// Each CAT_NAMEVALUE extension holds a BMPString tag, DWORD flags and
// an opaque byte string. Copy both into the lifetime of the catalog, with
// a terminator on the tag only. Never reinterpret or trim binary values.
static int catalog_attrs(Bytes list, Catalog *cat) {
    static const u8 name_value[] = {43, 6, 1, 4, 1, 130, 55, 12, 2, 1};
    u32 used = 0, capacity = list.n;
    cat->count = 0;
    while (list.n) {
        Bytes extension, id, body, fields, name, flags, value;
        if (!der(&list, 0x30, &extension, NULL) || !oid(&extension, &id) ||
            !der(&extension, 4, &body, NULL) || extension.n)
            return 0;
        if (!equals_oid(id, name_value, sizeof name_value))
            continue; // Only name/value attributes have a CRYPTCATATTRIBUTE view.
        if (cat->count == MAX_CATALOG_ATTRS || !der(&body, 0x30, &fields, NULL) || body.n ||
            !der(&fields, 0x1e, &name, NULL) || !name.n || (name.n & 1) ||
            !serial_number(&fields, &flags) || flags.n > 5 || (flags.p[0] & 128) ||
            (flags.n == 5 && flags.p[0]) || !der(&fields, 4, &value, NULL) || fields.n)
            return 0;
        u32 bits = 0;
        for (u32 i = 0; i < flags.n; i++)
            bits = bits << 8 | flags.p[i];

        // The discarded DER headers leave room for alignment and NUL.
        used = (used + 1) & ~1u;
        if (used + name.n + 2 + value.n > capacity)
            return 0;
        u16 *tag = (u16 *)(cat->data + used);
        for (u32 i = 0; i < name.n; i += 2) {
            u16 code = (name.p[i] << 8) | name.p[i + 1];
            if (!code || (code >= 0xd800 && code <= 0xdfff))
                return 0;
            tag[i / 2] = code;
        }
        tag[name.n / 2] = 0;
        used += name.n + 2;
        memcpy(cat->data + used, value.p, value.n);
        cat->attrs[cat->count++] =
            (CatalogAttribute){sizeof(CatalogAttribute), tag, bits, value.n, cat->data + used, 0};
        used += value.n;
    }
    return 1;
}

static u32 catalog_data(Blob file, Catalog **out, Bytes *members) {
    static const u8 ctl[] = {43, 6, 1, 4, 1, 130, 55, 10, 1};
    SignedData msg;
    Bytes wrapper, fields, list;
    if (file.count > ENCODED_LIMIT)
        return 223; // ERROR_FILE_TOO_LARGE
    if (!signed_data((Bytes){file.data, file.count}, 0, &msg) ||
        !equals_oid(msg.content_id, ctl, sizeof ctl) || !der(&msg.content, 0xa0, &wrapper, NULL) ||
        msg.content.n || !der(&wrapper, 0x30, &fields, NULL) || wrapper.n || !wxe_catalog_v2(fields, &list, members))
        return BAD_MSG;
    Catalog *cat = malloc(sizeof(*cat) + list.n);
    if (!cat)
        return NO_MEMORY;
    if (!catalog_attrs(list, cat)) {
        free(cat);
        return BAD_MSG;
    }
    *out = cat;
    return 0;
}

uintptr_t WIN(CryptCATOpen, 20)
    CryptCATOpen(const u16 *path, u32 flags, uintptr_t provider, u32 version, u32 encoding) {
    u32 code = BAD_ARGUMENT;
    Catalog *cat = NULL;
    if (path && *path && (!version || version == 0x100 || version == 0x200) &&
        (!encoding || encoding == ENCODING)) {
        // Never silently downgrade creation, signature checks or custom CSPs.
        if (provider || (flags && flags != 4))
            code = 50; // ERROR_NOT_SUPPORTED
        else {
            Blob file = {0};
            code = load_file(path, &file, ENCODED_LIMIT);
            if (!code)
                code = catalog_data(file, &cat, NULL);
            free(file.data);
        }
    }
    if (!code) {
        lock();
        for (u32 slot = 0; slot < 32; slot++) {
            if (catalogs[slot])
                continue;
            uintptr_t handle = 0x50000000u | ((++generation & 0x7ffffu) << 5) | slot;
            cat->handle = handle;
            catalogs[slot] = cat;
            unlock();
            return handle;
        }
        unlock();
        free(cat);
        code = NO_MEMORY;
    }
    SetLastError(code);
    return UINTPTR_MAX;
}

int WIN(CryptCATClose, 4) CryptCATClose(uintptr_t handle) {
    lock();
    Catalog *cat = catalogs[handle & 31];
    if (!cat || cat->handle != handle) {
        unlock();
        return error(BAD_ARGUMENT);
    }
    catalogs[handle & 31] = NULL;
    unlock();
    free(cat);
    return 1;
}

CatalogAttributePtr WIN(CryptCATEnumerateCatAttr, 8)
    CryptCATEnumerateCatAttr(uintptr_t handle, const CatalogAttribute *previous) {
    CatalogAttribute *next = NULL;
    u32 code = BAD_ARGUMENT;
    lock();
    Catalog *cat = catalogs[handle & 31];
    if (cat && cat->handle == handle) {
        u32 i = 0;
        if (previous) {
            // Compare addresses only, including for foreign/stale cursors.
            while (i < cat->count && previous != &cat->attrs[i])
                i++;
            i++;
        }
        if (i < cat->count)
            next = &cat->attrs[i];
        else
            code = i == cat->count ? 259 : BAD_ARGUMENT; // ERROR_NO_MORE_ITEMS
    }
    unlock();
    if (!next)
        SetLastError(code);
    return next;
}
