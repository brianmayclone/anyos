// SPDX-License-Identifier: MIT
// Read the actual resource embedded in this PE32+ executable.
IMPORT unsigned GetFileVersionInfoSizeExW(unsigned, const Unit *, unsigned *);
IMPORT int GetFileVersionInfoExW(unsigned, const Unit *, unsigned, unsigned, void *);
IMPORT int VerQueryValueW(const void *, const Unit *, void **, unsigned *);
IMPORT int VerQueryValueA(const void *, const char *, void **, unsigned *);

static void test_file_version(void) {
    Unit path[260];
    unsigned block[512], handle = ~0u;
    unsigned chars = GetModuleFileNameW(0, path, 260);
    if (!chars || chars >= 260 || GetFileVersionInfoSizeExW(8, path, NULL) || GetLastError() != 87)
        ExitProcess(215);
    unsigned bytes = GetFileVersionInfoSizeExW(2, path, &handle);
    if (!bytes || bytes > sizeof(block) || handle) ExitProcess(216);
    block[0] = 0xdeadbeef;
    if (GetFileVersionInfoExW(2, path, 0, bytes - 1, block) || GetLastError() != 122 ||
        block[0] != 0xdeadbeef || !GetFileVersionInfoExW(2, path, 0, bytes, block))
        ExitProcess(217);
    void *result;
    unsigned n;
    if (!VerQueryValueW(block, L"\\", &result, &n) || n != 52 || !result ||
        ((unsigned *)result)[0] != 0xfeef04bd || ((unsigned *)result)[2] != 0x50007 ||
        ((unsigned *)result)[3] != 0xb000d)
        ExitProcess(218);
    if (!VerQueryValueA(block, "\\StringFileInfo\\040904b0\\productname", &result, &n) ||
        n != sizeof("WXE fixture") || !result)
        ExitProcess(219);
    for (unsigned i = 0; i < n; ++i)
        if (((char *)result)[i] != "WXE fixture"[i]) ExitProcess(219);
    if (VerQueryValueW(block, L"\\NoSuchValue", &result, &n) || GetLastError() != 1814 || result || n)
        ExitProcess(220);
    const Unit *runtime[] = {L"kernel32.dll", L"kernelbase.dll", L"C:\\Windows\\System32\\kernel32.dll"};
    for (unsigned i = 0; i < 3; i++) {
        bytes = GetFileVersionInfoSizeExW(0, runtime[i], NULL);
        if (!bytes || bytes > sizeof(block) ||
            !GetFileVersionInfoExW(0, runtime[i], 0, bytes, block) ||
            !VerQueryValueW(block, L"\\", &result, &n) || n != 52 ||
            ((unsigned *)result)[2] != 10u << 16 || ((unsigned *)result)[3] != 19041u << 16 ||
            !VerQueryValueW(block, L"\\VarFileInfo\\Translation", &result, &n) || n != 4 ||
            ((Unit *)result)[0] != 0x409 || ((Unit *)result)[1] != 1200)
            ExitProcess(1796);
    }
    if (GetFileVersionInfoSizeExW(0, L"C:\\Windows\\Temp\\kernel32.dll", NULL))
        ExitProcess(1797);
}
