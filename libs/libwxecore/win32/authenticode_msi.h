// SPDX-License-Identifier: MIT
// The Authenticode digest of an installer database, a compound file. It covers
// the contents of all streams in the order of their names, not the sectors.
// \5MsiDigitalSignatureEx adds a digest of names, sizes, classes and times.
// The file is untrusted: every sector, link and entry is checked before use.
#pragma once

enum { MSI_DEPTH = 32 };
static const uint32_t LAST_SECTOR = 0xfffffff9u, CHAIN_END = 0xfffffffeu;
typedef struct {
    const uint8_t *p;
    uint32_t size, budget, sector, cutoff, sectors, fats, entries, mini_sectors, mini_fats;
    uint32_t *fat, *directory, *mini, *mini_fat; // sector numbers in order
    uint8_t *seen;
    br_sha256_context *hash;
    br_sha1_context *legacy; // of files signed before 2016
    int metadata, bad;
} Storage;

static const uint8_t *storage_sector(const Storage *s, uint32_t n) {
    return n < s->sectors ? s->p + ((size_t)n + 1) * s->sector : NULL;
}
static uint32_t storage_next(const Storage *s, uint32_t n) {
    uint32_t each = s->sector / 4;
    const uint8_t *fat = n / each < s->fats ? storage_sector(s, s->fat[n / each]) : NULL;
    return fat ? le32(fat + n % each * 4) : 0;
}
// A chain has at most as many sectors as the file, or it is a loop.
static uint32_t *storage_chain(Storage *s, uint32_t at, uint32_t *count) {
    uint32_t n = 0, i = at;
    for (; i <= LAST_SECTOR && n <= s->sectors; n++)
        i = storage_next(s, i);
    uint32_t *list = i == CHAIN_END && n <= s->sectors ? malloc((size_t)(n + 1) * 4) : NULL;
    if (!list) {
        s->bad = 1;
        return NULL;
    }
    for (i = 0; i < n; i++, at = storage_next(s, at)) {
        list[i] = at;
        if (at >= s->sectors)
            s->bad = 1;
    }
    *count = n;
    return list;
}

static const uint8_t *storage_entry(const Storage *s, uint32_t n) {
    uint32_t each = s->sector / 128;
    return n < s->entries ? storage_sector(s, s->directory[n / each]) + n % each * 128 : NULL;
}
static Bytes storage_name(const uint8_t *entry) {
    return (Bytes){entry, (uint32_t)le16(entry + 64) - 2};
}

static void storage_hash(Storage *s, const uint8_t *data, uint32_t n) {
    br_sha256_update(s->hash, data, n);
    br_sha1_update(s->legacy, data, n);
}

// Pass the contents to the digest, or to a buffer of that size.
static void storage_data(Storage *s, const uint8_t *entry, uint8_t *out) {
    uint32_t left = le32(entry + 120), at = le32(entry + 116);
    int small = left < s->cutoff;
    uint32_t unit = small ? 64 : s->sector;
    if (s->sector != 512 && le32(entry + 124))
        s->bad = 1;
    // Streams never share sectors, so together they are smaller than the file.
    if (left > s->budget)
        s->bad = 1;
    else
        s->budget -= left;
    while (left && !s->bad) {
        const uint8_t *data = NULL;
        uint32_t n = left < unit ? left : unit, next = 0, each = s->sector / 64;
        if (!small) {
            data = storage_sector(s, at);
            next = storage_next(s, at);
        } else if (at / each < s->mini_sectors && at / (s->sector / 4) < s->mini_fats) {
            data = storage_sector(s, s->mini[at / each]) + at % each * 64;
            next = le32(storage_sector(s, s->mini_fat[at / (s->sector / 4)]) + at % (s->sector / 4) * 4);
        }
        if (!data) {
            s->bad = 1;
            return;
        }
        if (out)
            for (uint32_t i = 0; i < n; i++)
                *out++ = data[i];
        else
            storage_hash(s, data, n);
        left -= n;
        at = next;
    }
}

static int name_order(Bytes a, Bytes b) {
    uint32_t n = a.n < b.n ? a.n : b.n;
    int order = memcmp(a.p, b.p, n);
    return order ? order : a.n < b.n ? -1 : a.n > b.n;
}

// The members of a storage in the order of their names. The tree of siblings
// is walked with the list itself as the stack.
static uint32_t *storage_members(Storage *s, const uint8_t *entry, uint32_t *count) {
    uint32_t *list = malloc((size_t)(s->entries + 1) * 4), n = 0;
    if (!list) {
        s->bad = 1;
        return NULL;
    }
    uint32_t next[2] = {le32(entry + 76), UINT32_MAX};
    for (uint32_t i = 0;; i++) {
        for (int side = 0; side < 2; side++) {
            uint32_t id = next[side];
            if (id == UINT32_MAX)
                continue;
            const uint8_t *member = storage_entry(s, id);
            unsigned bytes = member ? le16(member + 64) : 0;
            if (!member || s->seen[id] || (member[66] != 1 && member[66] != 2) || bytes < 4 || bytes > 64 || bytes & 1) {
                s->bad = 1;
                free(list);
                return NULL;
            }
            s->seen[id] = 1;
            list[n++] = id;
        }
        if (i == n)
            break;
        const uint8_t *member = storage_entry(s, list[i]);
        next[0] = le32(member + 68);
        next[1] = le32(member + 72);
    }
    for (uint32_t gap = n / 2; gap; gap /= 2)
        for (uint32_t i = gap; i < n; i++) {
            uint32_t id = list[i], j = i;
            Bytes name = storage_name(storage_entry(s, id));
            for (; j >= gap && name_order(name, storage_name(storage_entry(s, list[j - gap]))) < 0; j -= gap)
                list[j] = list[j - gap];
            list[j] = id;
        }
    for (uint32_t i = 1; i < n; i++)
        if (!name_order(storage_name(storage_entry(s, list[i - 1])), storage_name(storage_entry(s, list[i]))))
            s->bad = 1;
    *count = n;
    return list;
}

static const uint16_t signature_name[] = u"\5DigitalSignature";
static const uint16_t extended_name[] = u"\5MsiDigitalSignatureEx";
static int is_name(Bytes name, const uint16_t *text, uint32_t bytes) {
    return name.n == bytes - 2 && !memcmp(name.p, text, bytes - 2);
}

static void storage_digest(Storage *s, uint32_t id, int depth) {
    const uint8_t *entry = storage_entry(s, id);
    if (!entry || depth == MSI_DEPTH) {
        s->bad = 1;
        return;
    }
    if (s->metadata) {
        if (depth)
            storage_hash(s, entry, storage_name(entry).n);
        storage_hash(s, entry[66] == 2 ? entry + 120 : entry + 80, entry[66] == 2 ? 4 : 16);
        storage_hash(s, entry + 96, depth ? 20 : 4); // state and times
    }
    if (entry[66] == 2) {
        if (!s->metadata)
            storage_data(s, entry, NULL);
        return;
    }
    uint32_t n = 0, *list = storage_members(s, entry, &n);
    for (uint32_t i = 0; list && i < n && !s->bad; i++) {
        Bytes name = storage_name(storage_entry(s, list[i]));
        if (depth || (!is_name(name, signature_name, sizeof signature_name) &&
                      !is_name(name, extended_name, sizeof extended_name)))
            storage_digest(s, list[i], depth + 1);
    }
    free(list);
    if (!s->metadata)
        storage_hash(s, entry + 80, 16);
}

static int storage_open(Storage *s) {
    const uint8_t *h = s->p;
    unsigned version = le16(h + 26), shift = le16(h + 30);
    uint32_t mini_start = le32(h + 60), more = le32(h + 68), n;
    if (le16(h + 28) != 0xfffe || !((version == 3 && shift == 9) || (version == 4 && shift == 12)) ||
        le16(h + 32) != 6 || le32(h + 56) != 4096)
        return 0;
    s->sector = 1u << shift;
    s->cutoff = 4096;
    if (s->size < 2 * s->sector)
        return 0;
    s->sectors = s->size / s->sector - 1;
    s->fats = le32(h + 44);
    if (!s->fats || s->fats > s->sectors || !(s->fat = malloc((size_t)s->fats * 4)))
        return 0;
    for (n = 0; n < s->fats && n < 109; n++)
        s->fat[n] = le32(h + 76 + n * 4);
    while (n < s->fats) {
        const uint8_t *list = storage_sector(s, more);
        if (!list)
            return 0;
        for (uint32_t i = 0; i < s->sector / 4 - 1 && n < s->fats; i++)
            s->fat[n++] = le32(list + i * 4);
        more = le32(list + s->sector - 4);
    }
    if (!(s->directory = storage_chain(s, le32(h + 48), &n)) || !n || s->bad)
        return 0;
    s->entries = n * (s->sector / 128);
    const uint8_t *root = storage_entry(s, 0);
    if (root[66] != 5 || !(s->seen = malloc(s->entries)) ||
        !(s->mini = storage_chain(s, le32(root + 120) ? le32(root + 116) : CHAIN_END, &s->mini_sectors)) ||
        !(s->mini_fat = storage_chain(s, le32(h + 64) ? mini_start : CHAIN_END, &s->mini_fats)))
        return 0;
    return !s->bad;
}

static uint32_t storage_check(Storage *s, const AuthStore *store) {
    if (!storage_open(s))
        return AUTH_BAD_MESSAGE;
    const uint8_t *signature = NULL, *extended = NULL;
    for (uint32_t i = 0; i < s->entries; i++)
        s->seen[i] = 0;
    uint32_t n = 0, *list = storage_members(s, storage_entry(s, 0), &n);
    for (uint32_t i = 0; list && i < n; i++) {
        const uint8_t *entry = storage_entry(s, list[i]);
        if (entry[66] != 2)
            continue;
        if (is_name(storage_name(entry), signature_name, sizeof signature_name))
            signature = entry;
        if (is_name(storage_name(entry), extended_name, sizeof extended_name))
            extended = entry;
    }
    free(list);
    if (s->bad)
        return AUTH_BAD_MESSAGE;
    if (!signature)
        return AUTH_NO_SIGNATURE;
    uint8_t digest[32], old[20], expected[32];
    br_sha256_context ctx;
    br_sha1_context legacy;
    s->hash = &ctx;
    s->legacy = &legacy;
    // SHA-256, or SHA-1 in an old file.
    const uint32_t bytes = extended ? le32(extended + 120) : 0;
    if (extended && bytes != sizeof digest && bytes != sizeof old)
        return AUTH_BAD_MESSAGE;
    // The metadata counts only through its digest, which the signature covers.
    for (s->metadata = extended != NULL; s->metadata >= 0; s->metadata--) {
        br_sha256_init(&ctx);
        br_sha1_init(&legacy);
        s->budget = s->size;
        if (!s->metadata && extended)
            storage_hash(s, expected, bytes);
        for (uint32_t i = 0; i < s->entries; i++)
            s->seen[i] = 0;
        storage_digest(s, 0, 0);
        br_sha256_out(&ctx, digest);
        br_sha1_out(&legacy, old);
        if (s->metadata) {
            storage_data(s, extended, expected);
            if (!s->bad && memcmp(bytes == sizeof old ? old : digest, expected, bytes))
                return AUTH_BAD_DIGEST;
        }
        if (s->bad)
            return AUTH_BAD_MESSAGE;
    }
    uint32_t size = le32(signature + 120);
    if (size < 8 || size > 1024 * 1024)
        return AUTH_BAD_MESSAGE;
    uint8_t *message = malloc(size);
    if (!message)
        return AUTH_NO_MEMORY;
    storage_data(s, signature, message);
    uint32_t status = s->bad ? AUTH_BAD_MESSAGE : verify_either((Bytes){message, size}, digest, old, store, MSI_FILE);
    free(message);
    return status;
}

static uint32_t verify_storage(const uint8_t *data, uint32_t size, const AuthStore *store) {
    Storage s = {.p = data, .size = size};
    uint32_t status = storage_check(&s, store);
    free(s.fat);
    free(s.directory);
    free(s.mini);
    free(s.mini_fat);
    free(s.seen);
    return status;
}
