// SPDX-License-Identifier: MIT
// Several products may publish the same value, and one of them may have been
// there before. Count the further claims, so that only the last removal
// deletes the value. A later product replaces different content. The mark
// stays, so that the last owner can remove a value that it did not write.
#pragma once
enum { SHARED_KEEP, SHARED_DELETE, SHARED_FAILED };
#define SHARED_MIXED 0x80000000u
#define SHARED_LIST L"Software\\Microsoft\\Windows\\CurrentVersion\\Installer\\WxeSharedValues"

// Whether programs of both widths have the same key here, see shared_place in
// registry.c. Then their claims count together.
static int shared_by_widths(uintptr_t root, const Unit *path) {
    static const Unit *const places[] = {L"SYSTEM", L"SOFTWARE\\MICROSOFT\\WINDOWS NT\\CURRENTVERSION\\TIME ZONES"};
    if (root != 0x80000002u) return 0;
    for (unsigned i = 0; i < 2; ++i) {
        const Unit *s = path, *place = places[i];
        while (*place && upper(*s) == *place) ++s, ++place;
        if (!*place && (!*s || *s == '\\')) return 1;
    }
    return 0;
}

static unsigned claims(uintptr_t root, unsigned view, const Unit *id) {
    uintptr_t key;
    unsigned type = 0, count = 0, size = sizeof count;
    if (RegOpenKeyExW(root, SHARED_LIST, 0, 1 | view, &key)) return 0;
    if (RegQueryValueExW(key, id, NULL, &type, &count, &size) || type != 4 || size != sizeof count) count = 0;
    RegCloseKey(key);
    return count;
}

// 0 removes the record.
static int set_claims(uintptr_t root, unsigned view, const Unit *id, unsigned count) {
    uintptr_t key;
    unsigned access = 2 | view;
    if (count ? RegCreateKeyExW(root, SHARED_LIST, 0, NULL, 0, access, NULL, &key, NULL)
              : RegOpenKeyExW(root, SHARED_LIST, 0, access, &key))
        return 0;
    long error = count ? RegSetValueExW(key, id, 0, 4, &count, sizeof count) : RegDeleteValueW(key, id);
    RegCloseKey(key);
    return !error;
}

#include "user_class_branch.h"

// The count list itself is shared across HKCU views. Only redirected
// 32-bit values need a new identity. Retain the original native counters.
static int user_class_claim(const Unit *path) {
    for (const Unit *p = L"SOFTWARE\\CLASSES\\"; *p; ++p)
        if (class_upper(*path++) != *p) return 0;
    return user_class_branch(path);
}

static int shared_value(uintptr_t root, unsigned view, const Unit *path, const Unit *name, int step,
                        int differs) {
    unsigned hash[2] = {0x811c9dc5, 0x1b873593};
    if (root == 0x80000001u && view == 0x200 && user_class_claim(path))
        hash[0] ^= 0x200;
    const Unit *parts[2] = {path, name};
    for (unsigned p = 0; p < 2; ++p)
        for (const Unit *s = parts[p];; ++s) {
            unsigned c = upper(*s);
            hash[0] = (hash[0] ^ c) * 0x01000193;
            hash[1] = (hash[1] + c) * 0x85ebca6b ^ hash[0] >> 7;
            if (!*s)
                break;
        }
    Unit id[17];
    for (unsigned i = 0; i < 16; ++i)
        id[i] = L"0123456789ABCDEF"[hash[i / 8] >> (28 - 4 * (i & 7)) & 15];
    id[16] = 0;
    // For a key of both widths, new claims go to the 64-bit list. Up to 0.6
    // each width had its own, so the other one can still have some.
    int both = shared_by_widths(root, path);
    const unsigned views[2] = {both ? 0x100 : view, 0x200};
    unsigned count[2] = {claims(root, views[0], id), both ? claims(root, views[1], id) : 0};
    if (step > 0)
        return set_claims(root, views[0], id, (count[0] + 1) | (differs ? SHARED_MIXED : 0)) ? SHARED_KEEP : SHARED_FAILED;
    for (unsigned i = 0; i < 2; ++i)
        if (count[i] & ~SHARED_MIXED)
            return set_claims(root, views[i], id, count[i] - 1) ? SHARED_KEEP : SHARED_FAILED;
    // The last owner. Without a mark, somebody else changed the value.
    if (differs && !(count[0] | count[1])) return SHARED_FAILED;
    for (unsigned i = 0; i < 2; ++i)
        if (count[i] && !set_claims(root, views[i], id, 0)) return SHARED_FAILED;
    return SHARED_DELETE;
}
