// SPDX-License-Identifier: MIT
// Test Win32 string lengths in bytes and UTF-16 code units.
#include <stdint.h>
#define API __declspec(dllimport) __stdcall
API int WideCharToMultiByte(uint32_t, uint32_t, const uint16_t *, int, char *, int, const char *, int *);
API uint32_t GetLastError(void);
API void SetLastError(uint32_t);
API int lstrlenA(const char *);
API int lstrlenW(const uint16_t *);
API char *lstrcpynA(char *, const char *, int);
API uint16_t *lstrcpynW(uint16_t *, const uint16_t *, int);
API char *lstrcpyA(char *, const char *);
API uint16_t *lstrcpyW(uint16_t *, const uint16_t *);
API char *lstrcatA(char *, const char *);
API uint16_t *lstrcatW(uint16_t *, const uint16_t *);
API __declspec(noreturn) void ExitProcess(uint32_t);
#ifdef _M_IX86
#define CRT __declspec(dllimport)
CRT size_t strlen(const char *);
CRT size_t wcslen(const uint16_t *);
CRT char *strcpy(char *, const char *);
CRT char *strncpy(char *, const char *, size_t);
CRT uint16_t *wcscpy(uint16_t *, const uint16_t *);
CRT int strcmp(const char *, const char *);
CRT int wcscmp(const uint16_t *, const uint16_t *);
CRT char *strcat(char *, const char *);
CRT uint16_t *wcscat(uint16_t *, const uint16_t *);
CRT char *_strdup(const char *);
CRT void free(void *);
CRT void *memchr(const void *, int, size_t);
CRT char *strchr(const char *, int);
CRT char *strrchr(const char *, int);
CRT uint16_t *wcschr(const uint16_t *, uint16_t);
CRT char *strstr(const char *, const char *);

static void crt_strings(void) {
    char s[10];
    uint16_t wide[8];
    if (strcpy(s, "\xff" "ab") != s || strcat(s, "aba") != s ||
        strlen(s) != 6 || strcmp(s, "a") <= 0 || strcmp(s, "\xff" "ababa"))
        ExitProcess(16);
    if (memchr(s, 511, 1) != s || memchr(s, 'a', 1) || memchr(s, 255, 0) ||
        strchr(s, 'a') != s + 1 || strrchr(s, 'a') != s + 5 || strchr(s, 0) != s + 6 ||
        strrchr(s, 0) != s + 6 || strchr(s, 'x') || strrchr(s, 'x') ||
        strstr(s, "aba") != s + 1 || strstr(s, "") != s || strstr(s, "ababc"))
        ExitProcess(17);
    char *copy = _strdup(s);
    if (!copy || copy == s || strcmp(s, copy)) ExitProcess(18);
    free(copy);
    if (strncpy(s, "h", 4) != s || s[0] != 'h' || s[1] || s[2] || s[3] || s[4] != 'b' ||
        strncpy(s, "123456", 4) != s || s[3] != '4' || s[4] != 'b')
        ExitProcess(19);
    if (wcscpy(wide, L"A\U0001f600") != wide || wcscat(wide, L"B") != wide ||
        wcslen(wide) != 4 || wcschr(wide, 0xde00) != wide + 2 ||
        wcschr(wide, 0) != wide + 4 || wcscmp(wide, L"A\U0001f600B") || wcscmp(wide, L"AZ") <= 0)
        ExitProcess(20);
}

typedef uint16_t W;
API uint32_t GetVersion(void);
API uint32_t GetWindowsDirectoryW(W *, uint32_t);
__declspec(dllimport) int __cdecl wsprintfA(char *, const char *, ...);
__declspec(dllimport) int __cdecl wsprintfW(W *, const W *, ...);
API int wvsprintfA(char *, const char *, const unsigned *);
API int wvsprintfW(W *, const W *, const unsigned *);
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
    unsigned narrow[] = {(unsigned)"xyz", 10}, wide[] = {(unsigned)L"xy", 22};
    if (wvsprintfA(t, "%s:%04X", narrow) != 8 || t[7] != 'A' || t[8] ||
        wvsprintfW(s, L"%s:%04d", wide) != 7 || s[1] != 'y' || s[6] != '2' || s[7])
        ExitProcess(21);
    unsigned lang[] = {0x409};
    if (wsprintfA(t, "%#04x.ini", 0x409) != 10 || strcmp(t, "0x0409.ini") ||
        wvsprintfW(s, L"%#04X", lang) != 6 || s[0] != '0' || s[1] != 'X' ||
        s[2] != '0' || s[3] != '4' || s[4] != '0' || s[5] != '9' || s[6])
        ExitProcess(22);
    if (wsprintfA(t, "%#04x", 0) != 6 || strcmp(t, "0x0000"))
        ExitProcess(23);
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
    crt_strings();
#endif
    static const uint16_t pair[] = { 'A', 0xd83d, 0xde00, 0, 'x' };
    if (lstrlenA(0) || lstrlenA("") || lstrlenA("a\0b") != 1 || lstrlenA("\xc3\xa4") != 2)
        ExitProcess(1);
    if (lstrlenW(0) || lstrlenW(L"") || lstrlenW(pair) != 3 || lstrlenW(L"abc") != 3)
        ExitProcess(2);
    char clipped[] = "XXXX";
    uint16_t wide_copy[5] = {0, 0, 0, 1, 123};
    if (lstrcpynA(clipped, "long", 3) != clipped || clipped[0] != 'l' ||
        clipped[1] != 'o' || clipped[2] || clipped[3] != 'X' ||
        lstrcpynA(clipped, "empty", 1) != clipped || clipped[0] || clipped[1] != 'o')
        ExitProcess(21);
    if (lstrcpynW(wide_copy, pair, 4) != wide_copy || wide_copy[0] != 'A' ||
        wide_copy[1] != 0xd83d || wide_copy[2] != 0xde00 || wide_copy[3] ||
        wide_copy[4] != 123) ExitProcess(22);
    char name[5];
    uint16_t path[6];
    if (lstrcpyA(name, "A") != name || lstrcatA(name, "bc") != name ||
        name[0] != 'A' || name[1] != 'b' || name[2] != 'c' || name[3])
        ExitProcess(24);
    if (lstrcpyW(path, pair) != path || lstrcatW(path, L"42") != path ||
        path[0] != 'A' || path[1] != pair[1] || path[2] != pair[2] ||
        path[3] != '4' || path[4] != '2' || path[5])
        ExitProcess(25);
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
