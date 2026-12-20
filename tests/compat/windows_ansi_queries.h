// SPDX-License-Identifier: MIT
static int test_ansi_queries(void) {
    uintptr_t module = GetModuleHandleA("kernel32.dll");
    int (__stdcall *locale)(unsigned, unsigned, char *, int) = GetProcAddress(module, "GetLocaleInfoA");
    unsigned (__stdcall *temp)(unsigned, char *) = GetProcAddress(module, "GetTempPathA");
    unsigned (__stdcall *env)(const char *, char *, unsigned) =
        GetProcAddress(module, "GetEnvironmentVariableA");
    if (!locale || !env || !temp) return 0;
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
    --bytes;
    data[bytes - 1] = 0; // TEMP omits the final backslash.
    if (env("WXE_ABSENT_PROBE_1324", value, sizeof value) || GetLastError() != 203 ||
        env("temp", NULL, 0) != bytes || env("TEMP", value, bytes - 1) != bytes ||
        env("Temp", value, bytes) != bytes - 1)
        return 0;
    for (unsigned i = 0; i < bytes; ++i)
        if (data[i] != value[i]) return 0;
    return 1;
}
