// SPDX-License-Identifier: MIT
// Package-owned managed assemblies. Each value stores one local key path.
static unsigned registered_assembly(const Unit *name, const Unit *context, int mode,
                                    Unit *out, unsigned *size, unsigned absent) {
    Unit id[480], data[480 + 260], bucket[22] = L"LONG_";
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
    // Keep in sync with assembly.rs::index_name. Never use a bucket match
    // alone to select an assembly. Check the original identity as well.
    unsigned encoded = 0;
    uint64_t hash = 0xcbf29ce484222325ULL;
    for (unsigned j = 0; j < n; ++j) {
        Unit c = id[j];
        if (c >= 'a' && c <= 'z')
            c -= 32;
        encoded += ((c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9') ||
                    c == '_' || c == '-') ? 1 : 5;
        hash = (hash ^ c) * 0x100000001b3ULL;
    }
    for (unsigned j = 0; j < 16; ++j)
        bucket[5+j] = "0123456789ABCDEF"[(hash >> (60-4*j)) & 15];
    int compact = encoded > 248;
    for (unsigned i = 1; i <= 2; ++i) {
        uintptr_t h;
        if (RegOpenKeyExW(0x80000000u | i, L"Software\\anyOS\\WXE\\Installer\\Assemblies",
                          0, 0x201, &h))
            continue;
        unsigned kind = 0, bytes = sizeof data;
        long status = RegQueryValueExW(h, compact ? bucket : id, NULL, &kind, data, &bytes);
        RegCloseKey(h);
        if (status)
            continue;
        Unit *path = data;
        if (compact) {
            if (kind != 3 || bytes <= 2*(n+1) || data[n])
                return BAD_CONFIG;
            for (unsigned j = 0; j < n; ++j) {
                Unit a = data[j], b = id[j];
                if ((a >= 'a' && a <= 'z' ? a-32 : a) !=
                    (b >= 'a' && b <= 'z' ? b-32 : b))
                    return BAD_CONFIG;
            }
            path += n+1;
            bytes -= 2*(n+1);
        } else if (kind != 1)
            return BAD_CONFIG;
        if (bytes < 4 || bytes > 260*sizeof(Unit) || (bytes & 1) ||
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
