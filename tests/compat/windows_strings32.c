// SPDX-License-Identifier: MIT
// Test Win32 string lengths in bytes and UTF-16 code units.
#include <stdint.h>
#define API __declspec(dllimport) __stdcall
API int WideCharToMultiByte(uint32_t, uint32_t, const uint16_t *, int, char *, int, const char *, int *);
API uint32_t GetLastError(void);
API void SetLastError(uint32_t);
API int lstrlenA(const char *);
API int lstrlenW(const uint16_t *);
API __declspec(noreturn) void ExitProcess(uint32_t);
#ifdef _M_IX86
typedef uint16_t W;
API W *lstrcpynW(W *, const W *, int);
API W *lstrcatW(W *, const W *);
API uint32_t GetVersion(void);
API uint32_t GetWindowsDirectoryW(W *, uint32_t);
__declspec(dllimport) int __cdecl wsprintfA(char *, const char *, ...);
__declspec(dllimport) int __cdecl wsprintfW(W *, const W *, ...);
API int IsWindow(unsigned);
API unsigned CallWindowProcW(unsigned (__stdcall *)(unsigned, unsigned, unsigned, unsigned),
                             unsigned, unsigned, unsigned, unsigned);
typedef struct { unsigned icon, index, attrs; W name[260], type[80]; } FileInfo;
API unsigned SHGetFileInfoW(const W *, unsigned, FileInfo *, unsigned, unsigned);

static unsigned __stdcall procedure(unsigned a, unsigned b, unsigned c, unsigned d) {
    return a + 2 * b + 3 * c + 4 * d;
}

static void legacy(void) {
    W s[32] = {0};
    char t[32];
    if ((GetVersion() & 65535) != 10 || GetWindowsDirectoryW(s, 1) != 11 ||
        GetWindowsDirectoryW(s, 32) != 10 || lstrlenW(s) != 10 || s[9] != 's')
        ExitProcess(10);
    if (lstrcpynW(s, L"abcdef", 4) != s || s[3] || lstrcatW(s, L"42") != s || s[4] != '2')
        ExitProcess(11);
    if (wsprintfA(t, "%s:%04X", "xyz", 10) != 8 || t[7] != 'A' || t[8])
        ExitProcess(12);
    if (wsprintfW(s, L"%s:%04d", L"xy", 22) != 7 || s[1] != 'y' || s[6] != '2' || s[7])
        ExitProcess(13);
    if (IsWindow(0) || CallWindowProcW(procedure, 1, 2, 3, 4) != 30)
        ExitProcess(14);
    FileInfo info;
    if (!SHGetFileInfoW(L"C:\\Temp\\foo", 16, &info, sizeof info, 0x610) ||
        lstrlenW(info.name) != 3 || info.name[0] != 'f' || !info.type[0])
        ExitProcess(15);
}
#endif

void mainCRTStartup(void) {
#ifdef _M_IX86
    legacy();
#endif
    static const uint16_t pair[] = { 'A', 0xd83d, 0xde00, 0, 'x' };
    if (lstrlenA(0) || lstrlenA("") || lstrlenA("a\0b") != 1 || lstrlenA("\xc3\xa4") != 2)
        ExitProcess(1);
    if (lstrlenW(0) || lstrlenW(L"") || lstrlenW(pair) != 3 || lstrlenW(L"abc") != 3)
        ExitProcess(2);
    char bytes[8];
    int used = 1;
    // PE32 resolves the legacy code pages to UTF-8. Win64 uses ANSI 1252.
#ifdef _M_X64
    if (WideCharToMultiByte(0, 0, pair, -1, 0, 0, "?", &used) != 3 || !used)
        ExitProcess(3);
    for (unsigned cp = 0; cp <= 3; ++cp) {
        if (cp == 2) continue;
        used = 1;
        if (WideCharToMultiByte(cp, 0, L"\u00fc", -1, bytes, 8, "?", &used) != 2 || used ||
            (unsigned char)bytes[0] != 0xfc || bytes[1])
            ExitProcess(4);
    }
#else
    if (WideCharToMultiByte(0, 0, pair, -1, 0, 0, "?", &used) != 6 || used)
        ExitProcess(3);
    for (unsigned cp = 0; cp <= 3; ++cp) {
        if (cp == 2) continue;
        used = 1;
        if (WideCharToMultiByte(cp, 0, L"\u00fc", -1, bytes, 8, "?", &used) != 3 || used ||
            (unsigned char)bytes[0] != 0xc3 || (unsigned char)bytes[1] != 0xbc || bytes[2])
            ExitProcess(4);
    }
#endif
    // Windows 10 1709+ permits these optional arguments for CP_UTF8.
    // The MSVC locale facet requests the substitution flag for each unit.
    used = 1;
    if (WideCharToMultiByte(65001, 0, L"\u20ac", 1, bytes, 4, 0, &used) != 3 || used ||
        (unsigned char)bytes[0] != 0xe2 || (unsigned char)bytes[1] != 0x82 || (unsigned char)bytes[2] != 0xac)
        ExitProcess(5);
    if (WideCharToMultiByte(65001, 0, pair, -1, bytes, 8, "?", 0) != 6 || bytes[0] != 'A' ||
        (unsigned char)bytes[1] != 0xf0 || (unsigned char)bytes[2] != 0x9f ||
        (unsigned char)bytes[3] != 0x98 || (unsigned char)bytes[4] != 0x80 || bytes[5])
        ExitProcess(7);
    used = 1;
    if (WideCharToMultiByte(65001, 0, pair, -1, 0, 0, "?", &used) != 6 || used)
        ExitProcess(8);
    SetLastError(0);
    if (WideCharToMultiByte(65001, 0x100, pair, -1, bytes, 8, 0, &used) || GetLastError() != 1004)
        ExitProcess(9);
    static const uint16_t lone[] = {0xd800};
    used = 0;
    if (WideCharToMultiByte(65001, 0, lone, 1, bytes, 4, "?", &used) != 3 || !used ||
        (unsigned char)bytes[0] != 0xef || (unsigned char)bytes[1] != 0xbf || (unsigned char)bytes[2] != 0xbd)
        ExitProcess(16);
    SetLastError(0);
    if (WideCharToMultiByte(65001, 0x80, lone, 1, bytes, 4, 0, &used) || GetLastError() != 1113)
        ExitProcess(17);
    SetLastError(0);
    if (WideCharToMultiByte(65001, 0, pair, -1, bytes, 4, 0, &used) || GetLastError() != 122)
        ExitProcess(18);
    if (WideCharToMultiByte(1252, 0, L"\u4e00", -1, bytes, 8, "!", &used) != 2 || !used ||
        bytes[0] != '!' || bytes[1])
        ExitProcess(6);
    ExitProcess(0);
}
