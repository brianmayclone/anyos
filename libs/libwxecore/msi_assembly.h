// SPDX-License-Identifier: MIT
// Package-owned managed assemblies. Each value stores one local key path.
static unsigned registered_assembly(const Unit *name, const Unit *context, int mode,
                                    Unit *out, unsigned *size, unsigned absent) {
    Unit id[480], path[260];
    unsigned n = 0;
    for (; name[n]; ++n) {
        if (n >= 479 || name[n] == '|')
            return absent;
        id[n] = name[n];
    }
    if (context && *context) {
        if (n >= 479 || !key_path(context))
            return absent;
        id[n++] = '|';
        for (; *context; ++context) {
            if (n >= 479 || *context == '|')
                return absent;
            id[n++] = *context;
        }
    }
    id[n] = 0;
    for (unsigned i = 1; i <= 2; ++i) {
        uintptr_t h;
        if (RegOpenKeyExW(0x80000000u | i, L"Software\\anyOS\\WXE\\Installer\\Assemblies",
                          0, 0x201, &h))
            continue;
        unsigned kind = 0, bytes = sizeof path;
        long status = RegQueryValueExW(h, id, NULL, &kind, path, &bytes);
        RegCloseKey(h);
        if (status)
            continue;
        if (kind != 1 || bytes < 4 || bytes > sizeof path || (bytes & 1) ||
            path[bytes/2-1] || !key_path(path))
            return BAD_CONFIG;
        for (unsigned j = 0; j + 1 < bytes / 2; ++j)
            if (!path[j])
                return BAD_CONFIG;
        if (mode >= -1) {
            unsigned attr = GetFileAttributesW(path);
            if (attr == UINT32_MAX || (attr & 16))
                return MISSING_FILE;
        }
        return copy(path, out, size) ? 0 : MORE_DATA;
    }
    return absent;
}
