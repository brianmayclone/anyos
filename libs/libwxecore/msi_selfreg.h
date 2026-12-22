// SPDX-License-Identifier: MIT
// The worker resolves SelfReg.File_ against selected, verified files. Recheck
// its canonical drive path here before entering any in-process DLL code.
IMPORT uintptr_t LoadLibraryW(const Unit *);
IMPORT void *GetProcAddress(uintptr_t, const char *);
IMPORT unsigned GetModuleFileNameW(uintptr_t, Unit *, unsigned);

static int selfreg_path(Unit *path, unsigned n) {
    if (n < 8 || n > 255 || upper(path[0]) != 'C' || path[1] != ':' || path[2] != 92 ||
        compare(path + n - 4, L".dll"))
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
        first = i + 1;
    }
    return 1;
}

static int selfreg_image(uintptr_t file) {
    Byte dos[64], pe[26];
    uint64_t size;
    unsigned got;
    if (!GetFileSizeEx(file, &size) || size < sizeof dos ||
        !ReadFile(file, dos, sizeof dos, &got, NULL) || got != sizeof dos || u16(dos) != 0x5a4d)
        return 0;
    unsigned off = u32(dos + 60);
    if (off < sizeof dos || size - sizeof pe < off || !SetFilePointerEx(file, off, NULL, 0) ||
        !ReadFile(file, pe, sizeof pe, &got, NULL) || got != sizeof pe ||
        u32(pe) != 0x4550 || !(u16(pe + 22) & 0x2000) || u16(pe + 20) < 2)
        return 0;
#ifdef _M_IX86
    return u16(pe + 4) == 0x014c && u16(pe + 24) == 0x10b;
#else
    return u16(pe + 4) == 0x8664 && u16(pe + 24) == 0x20b;
#endif
}

static unsigned selfreg_call(Unit *path, unsigned n, unsigned remove) {
    if (remove > 1 || !selfreg_path(path, n))
        return 1620;
    uintptr_t file = CreateFileW(path, 0x80000000u, 1, NULL, 3, 0, 0);
    if (file == UINTPTR_MAX)
        return 1603;
    int compatible = selfreg_image(file);
    uintptr_t module = compatible ? LoadLibraryW(path) : 0;
    CloseHandle(file);
    if (!module)
        return compatible ? 1603 : 1633;
    unsigned status = 1603;
    Unit actual[256];
    // Reject a previously loaded namesake from a different directory.
    if (GetModuleFileNameW(module, actual, 256) == n && !compare(actual, path)) {
        typedef int32_t (API *Register)(void);
        Register entry = (Register)GetProcAddress(module, remove ? "DllUnregisterServer" : "DllRegisterServer");
        if (entry && entry() == 0)
            status = 0;
    }
    FreeLibrary(module);
    return status;
}

static int selfreg_request(unsigned input, unsigned output) {
    unsigned header[2];
    Unit path[256];
    if (!read_bytes(input, header, sizeof header) || !header[1] || header[1] > 255 ||
        !read_bytes(input, path, header[1] * 2))
        return 0;
    path[header[1]] = 0;
    unsigned status = selfreg_call(path, header[1], header[0]);
    return send_bytes(output, (const Byte *)&status, sizeof status);
}
