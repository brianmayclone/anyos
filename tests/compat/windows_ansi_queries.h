// SPDX-License-Identifier: MIT
static int test_find_ansi(uintptr_t module, const char *dir) {
    uintptr_t (__stdcall *first)(const char *, void *) = GetProcAddress(module, "FindFirstFileA");
    int (__stdcall *next)(uintptr_t, void *) = GetProcAddress(module, "FindNextFileA");
    int (__stdcall *close)(uintptr_t) = GetProcAddress(module, "FindClose");
    if (!first || !next || !close) return 0;
    char pattern[263];
    unsigned n = 0, seen = 0;
    while (n < 260 && dir[n]) { pattern[n] = dir[n]; ++n; }
    pattern[n++] = '\\';
    pattern[n++] = '*';
    pattern[n] = 0;
    struct { unsigned fields[11]; char name[260], alternate[14]; unsigned guard; } record;
    record.guard = 0xbadc0de;
    if (first(pattern, NULL) != UINTPTR_MAX || GetLastError() != 87) return 0;
    uintptr_t h = first(pattern, &record);
    if (h == UINTPTR_MAX) return 0;
    do {
        const char *name = record.name;
        unsigned bit = name[0] != '.' ? 0 : !name[1] ? 1 :
                       name[1] == '.' && !name[2] ? 2 : 0;
        if (!(record.fields[0] & 16) || !bit || (seen & bit) || record.alternate[0] ||
            record.guard != 0xbadc0de) {
            close(h);
            return 0;
        }
        seen |= bit;
    } while (next(h, &record));
    unsigned error = GetLastError();
    return close(h) && seen == 3 && error == 18;
}
static int test_ansi_queries(void) {
    uintptr_t module = GetModuleHandleA("kernel32.dll");
    int (__stdcall *locale)(unsigned, unsigned, char *, int) = GetProcAddress(module, "GetLocaleInfoA");
    unsigned (__stdcall *temp)(unsigned, char *) = GetProcAddress(module, "GetTempPathA");
    unsigned (__stdcall *env)(const char *, char *, unsigned) =
        GetProcAddress(module, "GetEnvironmentVariableA");
    unsigned (__stdcall *create)(const char *, const char *, unsigned, char *) =
        GetProcAddress(module, "GetTempFileNameA");
    int (__stdcall *remove_file)(const uint16_t *) = GetProcAddress(module, "DeleteFileW");
    if (!locale || !env || !temp || !create || !remove_file) return 0;
    int (__stdcall *rmdir_w)(const uint16_t *) = GetProcAddress(module, "RemoveDirectoryW");
    int (__stdcall *mkdir_a)(const char *, void *) = GetProcAddress(module, "CreateDirectoryA");
    if (!mkdir_a || !rmdir_w) return 0;
#ifdef _M_X64
    unsigned (*cwd)(unsigned, char *) = GetProcAddress(module, "GetCurrentDirectoryA");
    char here[512];
    unsigned needed = cwd ? cwd(0, NULL) : 0;
    if (needed < 3 || needed > sizeof here ||
        cwd(needed - 1, here) != needed || cwd(needed, here) != needed - 1 || here[needed - 1])
        return 0;
#endif
    unsigned number = 0;
    char data[64], value[64];
    if (locale(0x409, 0x5c, NULL, 0) != 6 ||
        locale(0x409, 0x5c, data, 5) || GetLastError() != 122 ||
        locale(0x409, 0x5c, data, 6) != 6 ||
        locale(0x409, 0x20001004, (char *)&number, 4) != 4 || number != 1252)
        return 0;
    for (unsigned i = 0; i < 6; ++i)
        if (data[i] != "en-US"[i]) return 0;
    unsigned bytes = temp(0, NULL);
    if (bytes < 3 || bytes > sizeof data || temp(bytes - 1, data) != bytes ||
        temp(bytes, data) != bytes - 1 || data[bytes - 1] || data[bytes - 2] != '\\')
        return 0;
    char path[260];
    if (create(data, "ABCDEF", 42, NULL) || GetLastError() != 87 ||
        create(data, "ABCDEF", 42, path) != 42) return 0;
    for (unsigned i = 0; i < 12; ++i)
        if (path[bytes - 1 + i] != "ABC002A.tmp"[i]) return 0;
    if (!create(data, "WXE", 0, path)) return 0;
    uint16_t wide[260];
    unsigned i = 0;
    while (i < 260 && path[i]) { wide[i] = (unsigned char)path[i]; ++i; }
    if (i == 260) return 0;
    wide[i] = 0;
#ifdef _M_IX86
    int (__stdcall *copy)(const char *, const char *, int) =
        GetProcAddress(module, "CopyFileA");
    char target[260];
    if (!copy || !create(data, "DST", 0, target)) return 0;
    uint16_t destination[260];
    for (i = 0; i < 260 && target[i]; ++i) destination[i] = (unsigned char)target[i];
    if (i == 260) return 0;
    destination[i] = 0;
    if (copy(path, target, 1) || GetLastError() != 80 ||
        !copy(path, target, 0) || !remove_file(destination) ||
        !copy(path, target, 1) || !remove_file(destination)) return 0;
#endif
    if (!remove_file(wide)) return 0;
    if (!mkdir_a(path, NULL) || mkdir_a(path, NULL) || GetLastError() != 183 ||
        !test_find_ansi(module, path) || !rmdir_w(wide)) return 0;
    unsigned (__stdcall *create_wide)(const uint16_t *, const uint16_t *, unsigned, uint16_t *) =
        GetProcAddress(module, "GetTempFileNameW");
    uint16_t dir[64];
    for (unsigned j = 0; j < bytes; ++j) dir[j] = (unsigned char)data[j];
    if (!create_wide || !create_wide(dir, NULL, 0, wide) || !remove_file(wide) ||
        create(data, NULL, 42, path) != 42) return 0;
    for (unsigned j = 0; j < 9; ++j)
        if (path[bytes - 1 + j] != "002A.tmp"[j]) return 0;
    --bytes;
    data[bytes - 1] = 0; // TEMP omits the final backslash.
    unsigned id_len = env("PROCESSOR_IDENTIFIER", value, sizeof value);
    if (id_len < 12 || id_len >= sizeof value || value[id_len]) return 0;
    for (unsigned j = 0; j < 12; ++j)
        if (value[j] != "AMD64 Family"[j]) return 0;
    unsigned cpus = env("NUMBER_OF_PROCESSORS", value, sizeof value);
    if (!cpus || cpus > 2 || value[0] < '1' || value[0] > '9' ||
        env("PROCESSOR_REVISION", value, sizeof value) != 4 ||
        !env("PROCESSOR_LEVEL", value, sizeof value)) return 0;
    if (env("WXE_ABSENT_PROBE_1324", value, sizeof value) || GetLastError() != 203 ||
        env("temp", NULL, 0) != bytes || env("TEMP", value, bytes - 1) != bytes ||
        env("Temp", value, bytes) != bytes - 1)
        return 0;
    for (unsigned i = 0; i < bytes; ++i)
        if (data[i] != value[i]) return 0;
    return 1;
}
