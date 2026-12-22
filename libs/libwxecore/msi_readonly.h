// SPDX-License-Identifier: MIT
// Shared worker path check for selected package files. Validate every
// directory component before using the leaf's DOS attributes.
IMPORT int SetFileAttributesW(const Unit *, unsigned);

static int msi_regular_path(Unit *path, unsigned n, unsigned *attributes) {
    if (n < 4 || n > 255 || upper(path[0]) != 'C' || path[1] != ':' || path[2] != 92 || path[n])
        return 0;
    for (unsigned first = 3, i = 3; i <= n; ++i) {
        Unit c = path[i];
        if (i < n && c != 92) {
            Unit a = upper(c);
            if (!(a >= 'A' && a <= 'Z') && !(a >= '0' && a <= '9') &&
                c != ' ' && c != '.' && c != '_' && c != '-' && c != '(' && c != ')' && c != '+')
                return 0;
            continue;
        }
        // Match the transaction's safe_leaf rules, including DOS devices.
        if (first == i || i - first > 220 || path[first] == '.' || path[first] == ' ' ||
            path[i - 1] == '.' || path[i - 1] == ' ')
            return 0;
        unsigned end = first;
        while (end < i && path[end] != '.') ++end;
        Unit saved = path[end];
        path[end] = 0;
        Unit *stem = path + first;
        int device = !compare(stem, L"CON") || !compare(stem, L"AUX") ||
                     !compare(stem, L"PRN") || !compare(stem, L"NUL");
        if (end - first == 4 && stem[3] >= '0' && stem[3] <= '9') {
            Unit digit = stem[3];
            stem[3] = 0;
            device = !compare(stem, L"COM") || !compare(stem, L"LPT");
            stem[3] = digit;
        }
        path[end] = saved;
        if (device) return 0;
        path[i] = 0;
        unsigned attr = GetFileAttributesW(path);
        path[i] = c;
        if (attr == UINT32_MAX || (attr & 0x400) || !!(attr & 16) != (i < n))
            return 0;
        if (i == n && attributes)
            *attributes = attr;
        first = i + 1;
    }
    return 1;
}

// Preserve hidden, system and archive. FILE_ATTRIBUTE_NORMAL is a
// placeholder for no DOS flags and cannot be combined with READONLY.
static unsigned msi_readonly(Unit *path, unsigned n, unsigned mode) {
    unsigned attr;
    if (mode > 2 || !msi_regular_path(path, n, &attr))
        return 1620;
    if (mode == 0)
        return (attr & 1) ? 0 : 1603;
    if (attr & ~(0x80u | 0x27u))
        return 1603;
    unsigned expected = (attr & 0x26u) | (mode == 1);
    if ((attr & 0x27u) == expected)
        return 0;
    if (!SetFileAttributesW(path, expected ? expected : 0x80u))
        return 1603;
    if (!msi_regular_path(path, n, &attr) || (attr & ~0x80u) != expected)
        return 1603;
    return 0;
}

static int readonly_request(unsigned input, unsigned output) {
    unsigned header[2];
    Unit path[256];
    if (!read_bytes(input, header, sizeof header) || !header[1] || header[1] > 255 ||
        !read_bytes(input, path, header[1] * 2))
        return 0;
    path[header[1]] = 0;
    unsigned result = msi_readonly(path, header[1], header[0]);
    return send_bytes(output, (const Byte *)&result, sizeof result);
}
