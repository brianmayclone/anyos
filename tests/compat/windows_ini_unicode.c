// SPDX-License-Identifier: MIT
// Private profiles in UTF-16: reading, updating, and the encoding of the file.
#include <stddef.h>
#include <stdint.h>
typedef uint32_t U;
#define API __declspec(dllimport) __stdcall
API __declspec(noreturn) void ExitProcess(U);
API U GetTempPathW(U, wchar_t *);
API U GetTempFileNameW(const wchar_t *, const wchar_t *, U, wchar_t *);
API uintptr_t CreateFileW(const wchar_t *, U, U, void *, U, U, uintptr_t);
API int WriteFile(uintptr_t, const void *, U, U *, void *);
API int ReadFile(uintptr_t, void *, U, U *, void *);
API int CloseHandle(uintptr_t);
API int DeleteFileW(const wchar_t *);
API int WideCharToMultiByte(U, U, const wchar_t *, int, char *, int, const char *, int *);
API U GetPrivateProfileStringW(const wchar_t *, const wchar_t *, const wchar_t *, wchar_t *, U, const wchar_t *);
API U GetPrivateProfileStringA(const char *, const char *, const char *, char *, U, const char *);
API U GetPrivateProfileIntW(const wchar_t *, const wchar_t *, U, const wchar_t *);
API U GetPrivateProfileIntA(const char *, const char *, U, const char *);
API U GetPrivateProfileSectionNamesW(wchar_t *, U, const wchar_t *);
API U GetPrivateProfileSectionW(const wchar_t *, wchar_t *, U, const wchar_t *);
API int WritePrivateProfileStringW(const wchar_t *, const wchar_t *, const wchar_t *, const wchar_t *);
API int WritePrivateProfileStringA(const char *, const char *, const char *, const char *);

static wchar_t path[260], buf[256];
static char narrow[260], text[64];

static int same(const wchar_t *a, const wchar_t *b, U n) {
    for (U i = 0; i < n; ++i)
        if (a[i] != b[i]) return 0;
    return 1;
}
static int put(const void *data, U n) {
    uintptr_t h = CreateFileW(path, 0x40000000u, 0, 0, 2, 0x80, 0);
    U done = 0;
    if (h == UINTPTR_MAX) return 0;
    int ok = WriteFile(h, data, n, &done, 0);
    return CloseHandle(h) && ok && done == n;
}
static int file_is(const wchar_t *expected, U n) {
    uintptr_t h = CreateFileW(path, 0x80000000u, 1, 0, 3, 0, 0);
    U got = 0;
    if (h == UINTPTR_MAX) return 0;
    int ok = ReadFile(h, buf, sizeof buf, &got, 0);
    CloseHandle(h);
    return ok && got == n * 2 && same(buf, expected, n);
}
#define UNITS(s) (sizeof(s) / 2 - 1)
#define IS(call, s) ((call) == UNITS(s) && same(buf, s, UNITS(s) + 1))
#define GET(section, key) GetPrivateProfileStringW(section, key, L"none", buf, 256, path)

static U probe(void) {
    static const wchar_t seed[] =
        L"\xfeff[Settings]\r\nRect=1044\r\nNumFields = 3\r\n; \x3b1\x3b2\r\n[Field 1]\r\nText=\x395\x3bb\x3bb \xfc\r\n";
    if (!put(seed, UNITS(seed) * 2)) return 3;
    if (GetPrivateProfileIntW(L"Settings", L"Rect", 7, path) != 1044) return 10;
    if (GetPrivateProfileIntA("settings", "numfields", 7, narrow) != 3) return 11;
    if (!IS(GET(L"Field 1", L"text"), L"\x395\x3bb\x3bb \xfc")) return 12;
    if (GetPrivateProfileStringA("Settings", "Rect", "", text, sizeof text, narrow) != 4 ||
        text[0] != '1' || text[3] != '4' || text[4]) return 13;
    if (!IS(GetPrivateProfileSectionNamesW(buf, 256, path), L"Settings\0Field 1\0")) return 14;
    if (!IS(GetPrivateProfileSectionW(L"Settings", buf, 256, path), L"Rect=1044\0NumFields=3\0")) return 15;
    if (GetPrivateProfileStringW(L"Field 1", L"Text", L"", buf, 3, path) != 2 || buf[1] != 0x3bb || buf[2]) return 16;
    if (!IS(GetPrivateProfileStringW(L"Field 1", L"x", L"\x3b3  ", buf, 256, path), L"\x3b3")) return 17;

    // An update keeps the encoding, the comment and the other values.
    if (!WritePrivateProfileStringA("Settings", "Rect", "1018", narrow) ||
        !WritePrivateProfileStringW(L"Field 1", L"\x3ba", L"\x3b4", path)) return 20;
    static const wchar_t after[] =
        L"\xfeff[Settings]\r\nRect=1018\r\nNumFields = 3\r\n; \x3b1\x3b2\r\n[Field 1]\r\nText=\x395\x3bb\x3bb \xfc\r\n\x3ba=\x3b4\r\n";
    if (!file_is(after, UNITS(after))) return 21;
    if (!IS(GET(L"Field 1", L"\x3ba"), L"\x3b4")) return 22;

    // A file with just the mark is an empty Unicode profile.
    if (!put(seed, 2) || !WritePrivateProfileStringW(L"A", L"b", L"\x3b1", path)) return 30;
    static const wchar_t fresh[] = L"\xfeff[A]\r\nb=\x3b1\r\n";
    if (!file_is(fresh, UNITS(fresh))) return 31;

    // Other files stay in the ANSI code page.
    static const char plain[] = "[A]\r\nb=1\r\n";
    if (!put(plain, sizeof plain - 1) || !WritePrivateProfileStringW(L"A", L"c", L"2", path)) return 40;
    static const char want[] = "[A]\r\nb=1\r\nc=2\r\n";
    uintptr_t h = CreateFileW(path, 0x80000000u, 1, 0, 3, 0, 0);
    U got = 0;
    int ok = ReadFile(h, text, sizeof text, &got, 0);
    CloseHandle(h);
    if (!ok || got != sizeof want - 1) return 41;
    for (U i = 0; i < got; ++i)
        if (text[i] != want[i]) return 42;
    return 0;
}

void mainCRTStartup(void) {
    wchar_t dir[260];
    U n = GetTempPathW(260, dir);
    if (!n || n >= 260 || !GetTempFileNameW(dir, L"ini", 0, path) ||
        !WideCharToMultiByte(0, 0, path, -1, narrow, sizeof narrow, 0, 0)) ExitProcess(1);
    U result = probe();
    if (!DeleteFileW(path) && !result) result = 39;
    ExitProcess(result);
}
