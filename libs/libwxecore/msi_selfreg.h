// SPDX-License-Identifier: MIT
// The worker resolves SelfReg.File_ against selected, verified files. Recheck
// its canonical drive path here before entering any in-process DLL code.
IMPORT uintptr_t LoadLibraryW(const Unit *);
IMPORT void *GetProcAddress(uintptr_t, const char *);
IMPORT unsigned GetModuleFileNameW(uintptr_t, Unit *, unsigned);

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
    if (remove > 1 || n < 8 || n > 255 || compare(path + n - 4, L".dll") ||
        !msi_regular_path(path, n, NULL))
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
