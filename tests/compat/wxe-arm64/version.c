// SPDX-License-Identifier: MIT
// Query the real RT_VERSION linked into this probe by shell_build.resource.
typedef unsigned short WCHAR;
typedef unsigned DWORD;
#define IMPORT __declspec(dllimport)
IMPORT void *FindResourceW(void *, const WCHAR *, const WCHAR *);
IMPORT DWORD SizeofResource(void *, void *);
IMPORT void *LoadResource(void *, void *);
IMPORT const WCHAR *LockResource(void *);
IMPORT DWORD GetModuleFileNameW(void *, WCHAR *, DWORD);
IMPORT DWORD GetFileVersionInfoSizeW(const WCHAR *, DWORD *);
IMPORT int GetFileVersionInfoW(const WCHAR *, DWORD, DWORD, void *);
IMPORT int VerQueryValueW(const void *, const WCHAR *, void **, DWORD *);
IMPORT __declspec(noreturn) void ExitProcess(DWORD);

void mainCRTStartup(void) {
    static DWORD data[2048];
    WCHAR path[260];
    DWORD handle = 0, length = GetModuleFileNameW(0, path, 260);
    if (!length || length >= 260) ExitProcess(61);
    DWORD size = GetFileVersionInfoSizeW(path, &handle);
    if (!size || size > sizeof(data)) ExitProcess(62);
    if (GetFileVersionInfoW(path, 0, size - 1, data)) ExitProcess(63);
    if (!GetFileVersionInfoW(path, 0, size, data)) ExitProcess(64);
    void *result = 0;
    if (!VerQueryValueW(data, L"\\", &result, &length) || length != 52 || !result)
        ExitProcess(65);
    const DWORD *fixed = result;
    if (fixed[0] != 0xfeef04bd || fixed[2] != 0x10002 || fixed[3] != 0x3002a ||
        fixed[4] != 0x40005 || fixed[5] != 0x60007) ExitProcess(66);
    static const WCHAR expected[] = L"anyOS ARM64";
    if (!VerQueryValueW(data, L"\\StringFileInfo\\040904b0\\FileDescription", &result, &length)
        || !result || length != sizeof(expected) / sizeof(WCHAR)) ExitProcess(67);
    for (DWORD i = 0; i < length; i++)
        if (((const WCHAR *)result)[i] != expected[i]) ExitProcess(68);
    void *resource = FindResourceW(0, (const WCHAR *)1, (const WCHAR *)16);
    if (!resource || SizeofResource(0, resource) < 52) ExitProcess(69);
    const WCHAR *words = LockResource(LoadResource(0, resource));
    if (!words || words[1] != 52 || words[3] != 'V') ExitProcess(70);
    ExitProcess(42);
}
