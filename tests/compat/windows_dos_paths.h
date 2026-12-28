// SPDX-License-Identifier: MIT
// PE32 uses imports from SHLWAPI. Win64 resolves the exports at run time,
// as a client with delay-loaded shell helpers would.
static int test_dos_paths(void) {
#ifdef _WIN64
    uintptr_t module = LoadLibraryA("shlwapi.dll");
    if (!module)
        return 0;
#define PATH_FUNCTION(type, name, args) \
    type (*name) args = GetProcAddress(module, #name); \
    if (!name) return 0
    PATH_FUNCTION(int, PathIsRelativeW, (const uint16_t *));
    PATH_FUNCTION(int, PathIsUNCW, (const uint16_t *));
    PATH_FUNCTION(int, PathIsNetworkPathW, (const uint16_t *));
    PATH_FUNCTION(int, PathGetDriveNumberW, (const uint16_t *));
    PATH_FUNCTION(uint16_t *, PathBuildRootW, (uint16_t *, int));
    PATH_FUNCTION(const uint16_t *, PathGetArgsW, (const uint16_t *));
    PATH_FUNCTION(unsigned, PathGetCharTypeW, (uint16_t));
    PATH_FUNCTION(int, PathMatchSpecW, (const uint16_t *, const uint16_t *));
    if (!PathMatchSpecW(L"C:\\Brief\\flug.PnG", L"*.bmp;  *.png") ||
        !PathMatchSpecW(L"readme", L"*.*") || !PathMatchSpecW(L"ababc", L"*ab?") ||
        !PathMatchSpecW(L"Äpfel", L"ä?fel") || PathMatchSpecW(L"flight", L"flight?") ||
        PathMatchSpecW(L"game.exe.bak", L"*.exe;*.dll") || PathMatchSpecW(L"ab", L"**a*b*c"))
        return 0;
#undef PATH_FUNCTION
#endif
    uint16_t buf[5] = {0, 0, 0, '!', 'x'};
    if (PathBuildRootW(buf, 25) != buf || buf[0] != 'Z' || buf[1] != ':' || buf[2] != '\\' ||
        buf[3] || buf[4] != 'x' || PathGetDriveNumberW(buf) != 25 ||
        PathBuildRootW(buf, 26) != buf || buf[0] != 'Z' ||
        PathBuildRootW(buf, -1) != buf || buf[0] != 'Z' || PathBuildRootW(NULL, 0))
        return 0;
    static const uint16_t cmd[] = L"\"C:\\Sample Dir\\app.exe\" /play";
    if (*PathGetArgsW(cmd) != '/' || *PathGetArgsW(L"app.exe") ||
        !PathIsRelativeW(L"foo\\bar") || PathIsRelativeW(L"\\foo") || PathIsRelativeW(L"d:foo") ||
        PathGetDriveNumberW(L"\\\\?\\C:\\Program Files") != 2 ||
        PathGetDriveNumberW(L"\\\\?\\z:\\") != 25 ||
        PathGetDriveNumberW(L"\\\\?\\UNC\\server\\share") != -1 ||
        PathGetDriveNumberW(L"\\\\?\\") != -1 ||
        PathGetDriveNumberW(L"f:\\") != 5 || PathGetDriveNumberW(L"9:") != -1 ||
        PathIsUNCW(L"\\server") || !PathIsUNCW(L"\\\\server\\share") ||
        PathIsNetworkPathW(NULL) || PathIsNetworkPathW(L"C:\\local") ||
        PathIsNetworkPathW(L"\\\\?\\C:\\local") || PathIsNetworkPathW(L"\\\\.\\pipe\\name") ||
        !PathIsNetworkPathW(L"\\\\server\\share") || !PathIsNetworkPathW(L"\\\\?\\uNc\\server\\share") ||
        PathGetCharTypeW('*') != 4 || PathGetCharTypeW('\\') != 8 || PathGetCharTypeW('A') != 3 ||
        PathGetCharTypeW(' ') != 1 || PathGetCharTypeW('<'))
        return 0;
    return 1;
}

#ifdef _WIN64
static int test_win64_volumes(void) {
    uintptr_t module = GetModuleHandleA("kernel32.dll");
    unsigned (*drives)(void) = GetProcAddress(module, "GetLogicalDrives");
    unsigned (*final)(uintptr_t, uint16_t *, unsigned, unsigned) =
        GetProcAddress(module, "GetFinalPathNameByHandleW");
    uintptr_t (*create)(const uint16_t *, unsigned, unsigned, void *, unsigned, unsigned, uintptr_t) =
        GetProcAddress(module, "CreateFileW");
    int (*remove)(const uint16_t *) = GetProcAddress(module, "DeleteFileW");
    int (*close)(uintptr_t) = GetProcAddress(module, "CloseHandle");
    if (!drives || drives() != 4 || !final || !create || !remove || !close) return 0;
    static const uint16_t path[] = L"\\\\?\\C:\\Windows\\Temp\\wxe-final-path.tmp";
    const unsigned len = sizeof path / sizeof *path - 1;
    static uint16_t full[80] = {123}, suffix[80] = {0};
    uintptr_t h = create(path + 4, 0x40000000u, 0, NULL, 1, 0, 0);
    if (!h || h == UINTPTR_MAX) return 0;
    int ok = final(h, NULL, 0, 0) == len + 1 &&
             final(h, full, len, 0) == len + 1 && full[0] == 123 &&
             final(h, full, len + 1, 0) == len &&
             final(h, suffix, 80, 4) == len - 6 &&
             !final(h, NULL, 0, 3) && GetLastError() == 87;
    for (unsigned i = 0; i <= len; ++i)
        if (full[i] != path[i] || (i >= 6 && suffix[i - 6] != path[i])) ok = 0;
    uintptr_t (*open2)(const uint16_t *, unsigned, unsigned, unsigned, const void *) =
        GetProcAddress(module, "CreateFile2");
    struct {
        unsigned size, attributes, flags, qos;
        uintptr_t security, template_file;
    } extra = {32, 0x80, 0x02000000, 0, 0, 0};
    if (!open2 || open2(path + 4, 0x80000000u, 7, 3, NULL) != UINTPTR_MAX ||
        GetLastError() != 32 || !close(h) || !ok ||
        final(h, NULL, 0, 0) || GetLastError() != 6) return 0;
    h = open2(path + 4, 0x80000000u, 7, 3, NULL);
    if (h == UINTPTR_MAX || !close(h)) return 0;
    h = open2(path + 4, 0, 7, 3, &extra);
    if (h == UINTPTR_MAX || final(h, full, 80, 0) != len || !close(h)) return 0;
    for (unsigned i = 0; i <= len; ++i)
        if (full[i] != path[i]) return 0;
    extra.size = 0;
    if (open2(path + 4, 0, 7, 3, &extra) != UINTPTR_MAX || GetLastError() != 87) return 0;
    extra.size = 32;
    extra.flags = 0x04000000; // FILE_FLAG_DELETE_ON_CLOSE
    h = open2(path + 4, 0, 7, 3, &extra);
    if (h == UINTPTR_MAX || !close(h) || remove(path + 4) || GetLastError() != 2) return 0;
    unsigned (*GetDriveTypeW)(const uint16_t *) = GetProcAddress(module, "GetDriveTypeW");
    unsigned (*GetDriveTypeA)(const char *) = GetProcAddress(module, "GetDriveTypeA");
    int (*space)(const uint16_t *, uint64_t *, uint64_t *, uint64_t *) =
        GetProcAddress(module, "GetDiskFreeSpaceExW");
    int (*geometry)(const uint16_t *, unsigned *, unsigned *, unsigned *, unsigned *) =
        GetProcAddress(module, "GetDiskFreeSpaceW");
    int (*ansi)(const char *, unsigned *, unsigned *, unsigned *, unsigned *) =
        GetProcAddress(module, "GetDiskFreeSpaceA");
    unsigned sectors, bytes, remaining, capacity;
    if (!geometry || !ansi || !geometry(L"C:\\", &sectors, &bytes, &remaining, &capacity) ||
        !sectors || !bytes || remaining > capacity || !ansi(NULL, NULL, NULL, NULL, &capacity) ||
        geometry(L"Q:\\", NULL, NULL, NULL, &capacity))
        return 0;
    if (!GetDriveTypeA || !GetDriveTypeW || !space)
        return 0;
    if (GetDriveTypeW(L"C:\\") != 3 || GetDriveTypeA("c:\\") != 3 ||
        GetDriveTypeW(0) != 3 || GetDriveTypeW(L"\\\\?\\C:\\") != 3 ||
        GetDriveTypeA("Q:\\") != 1 || GetDriveTypeW(L"\\\\server\\share\\") != 1)
        return 0;
    uint64_t available, total, free_bytes;
    return space(NULL, &available, &total, &free_bytes) && total && available <= free_bytes &&
           free_bytes <= total && (uint64_t)capacity * sectors * bytes == total &&
           !space(L"Q:\\", NULL, &total, NULL);
}
#endif
