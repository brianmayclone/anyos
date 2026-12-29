// SPDX-License-Identifier: MIT
#pragma once
// Several products may publish the same value, and one of them may have been
// there before. Count the further claims, so that only the last removal
// deletes the value. A later product replaces different content. The mark
// stays, so that the last owner can remove a value that it did not write.
enum { SHARED_KEEP, SHARED_DELETE, SHARED_FAILED };
#define SHARED_MIXED 0x80000000u
static int shared_value(uintptr_t root, unsigned view, const Unit *path, const Unit *name, int step,
                        int differs) {
    unsigned hash[2] = {0x811c9dc5, 0x1b873593};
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
    static const Unit list[] = L"Software\\Microsoft\\Windows\\CurrentVersion\\Installer\\WxeSharedValues";
    uintptr_t key;
    unsigned type = 0, count = 0, size = sizeof count, access = 3 | view;
    if (step > 0 ? RegCreateKeyExW(root, list, 0, NULL, 0, access, NULL, &key, NULL)
                 : RegOpenKeyExW(root, list, 0, access, &key))
        return step > 0 || differs ? SHARED_FAILED : SHARED_DELETE;
    if (RegQueryValueExW(key, id, NULL, &type, &count, &size) || type != 4 || size != sizeof count)
        count = 0;
    int result = SHARED_KEEP;
    if (step > 0) {
        count = (count + 1) | (differs ? SHARED_MIXED : 0);
    } else if (count & ~SHARED_MIXED) {
        --count;
    } else {
        result = differs && !count ? SHARED_FAILED : SHARED_DELETE;
        if (!count) {
            RegCloseKey(key);
            return result;
        }
        count = 0;
    }
    if (count ? RegSetValueExW(key, id, 0, 4, &count, sizeof count) : RegDeleteValueW(key, id))
        result = SHARED_FAILED;
    RegCloseKey(key);
    return result;
}
