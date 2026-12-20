// SPDX-License-Identifier: MIT
// Exercise the same CRT operations through the PE32 UCRT and PE32+
// string API set. All lengths are element counts, including on Win64.
#pragma once
#include <stddef.h>
#include <stdint.h>

__declspec(dllimport) uint16_t towlower(uint16_t);
__declspec(dllimport) uint16_t towupper(uint16_t);
__declspec(dllimport) int iswalpha(uint16_t);
__declspec(dllimport) int iswspace(uint16_t);
__declspec(dllimport) int isxdigit(int);
__declspec(dllimport) uint16_t *wcstok_s(uint16_t *, const uint16_t *, uint16_t **);
__declspec(dllimport) size_t wcsnlen(const uint16_t *, size_t);
__declspec(dllimport) int wcsncmp(const uint16_t *, const uint16_t *, size_t);
__declspec(dllimport) int _wcsnicmp(const uint16_t *, const uint16_t *, size_t);
__declspec(dllimport) int _strnicmp(const char *, const char *, size_t);
__declspec(dllimport) int wmemcpy_s(uint16_t *, size_t, const uint16_t *, size_t);
__declspec(dllimport) int strcpy_s(char *, size_t, const char *);
__declspec(dllimport) size_t wcscspn(const uint16_t *, const uint16_t *);
__declspec(dllimport) size_t strcspn(const char *, const char *);
__declspec(dllimport) size_t strspn(const char *, const char *);
__declspec(dllimport) int *_errno(void);
__declspec(dllimport) int _wmakepath_s(uint16_t *, size_t, const uint16_t *, const uint16_t *,
                                      const uint16_t *, const uint16_t *);
__declspec(dllimport) int _wsplitpath_s(const uint16_t *, uint16_t *, size_t, uint16_t *, size_t,
                                       uint16_t *, size_t, uint16_t *, size_t);

static int split_components(void) {
    uint16_t drive[3], dir[16], name[16], ext[5];
    const uint16_t *path = L"C:\\1.2/abc\\file.\u00e4.dat";
    if (_wsplitpath_s(path, drive, 3, dir, 16, name, 16, ext, 5) ||
        wcsncmp(drive, L"C:", 3) || wcsncmp(dir, L"\\1.2/abc\\", 16) ||
        wcsncmp(name, L"file.\u00e4", 16) || wcsncmp(ext, L".dat", 5))
        return 0;
    uint16_t joined[32];
    if (_wmakepath_s(joined, 32, drive, dir, name, ext) || wcsncmp(joined, path, 32) ||
        _wmakepath_s(joined, 12, L"D", L"dir", L"a", L"txt") ||
        wcsncmp(joined, L"D:dir\\a.txt", 12) ||
        _wmakepath_s(joined, 11, L"D", L"dir", L"a", L"txt") != 34 || *joined || *_errno() != 34 ||
        _wmakepath_s(joined, 1, NULL, NULL, NULL, NULL) || *joined ||
        _wmakepath_s(joined, 0, NULL, NULL, NULL, NULL) != 22 || *_errno() != 22)
        return 0;
    if (_wsplitpath_s(L"\\Device\\Test\\bin.exe", NULL, 0, NULL, 0, name, 4, NULL, 0) ||
        wcsncmp(name, L"bin", 4) ||
        _wsplitpath_s(L"foo.bar/baz", drive, 3, dir, 16, name, 16, ext, 5) ||
        *drive || wcsncmp(dir, L"foo.bar/", 16) || wcsncmp(name, L"baz", 16) || *ext)
        return 0;
    // A missing terminator slot must clear every requested component.
    *drive = *dir = *name = *ext = '?';
    *_errno() = 0;
    if (_wsplitpath_s(path, drive, 3, dir, 16, name, 16, ext, 4) != 34 ||
        *_errno() != 34 || *drive || *dir || *name || *ext)
        return 0;
    *name = '?';
    return _wsplitpath_s(path, NULL, 3, NULL, 0, name, 16, NULL, 0) == 22 &&
           *_errno() == 22 && !*name &&
           _wsplitpath_s(path, NULL, 0, dir, 0, NULL, 0, NULL, 0) == 22 &&
           _wsplitpath_s(NULL, NULL, 0, NULL, 0, NULL, 0, NULL, 0) == 22;
}

static int test_crt_strings(void) {
    if (strspn("ab\xff" "c", "\xff" "ba") != 3 || strspn("a", "") ||
        strspn("", "a") || strspn("abab", "ba") != 4 || !split_components())
        return 225;
    if (towlower('C') != 'c' || towlower(0xffff) != 0xffff || towupper('z') != 'Z' ||
        !iswalpha('C') || iswalpha(':') || !iswspace('\t') || iswspace(0) ||
        !isxdigit('F') || isxdigit('g'))
        return 226;
    uint16_t text[] = L"::one;;TWO:", *next = NULL;
    uint16_t *piece = wcstok_s(text, L":;", &next);
    if (piece != text + 2 || wcsnlen(piece, 4) != 3 || wcsncmp(piece, L"one", 4) ||
        wcsncmp(piece, L"only", 2) || !_wcsnicmp(piece, L"onX", 3))
        return 227;
    piece = wcstok_s(NULL, L":;", &next);
    if (piece != text + 7 || wcsnlen(piece, 2) != 2 || _wcsnicmp(piece, L"two", SIZE_MAX) ||
        wcstok_s(NULL, L":;", &next) || wcstok_s(text, NULL, &next))
        return 228;
    if (wcscspn(L"abc", L"") != 3 || wcscspn(L"", L"ab") ||
        wcscspn(L":abc", L"=:") || wcscspn(L"a\u20acb", L"\u20ac") != 1 ||
        wcscspn(L"C:\\Test", L"/\\") != 2)
        return 229;
    char name[5];
    if (strcpy_s(name, sizeof name, "Ab:c") || _strnicmp(name, "aBcd", 2) ||
        !_strnicmp(name, "aBcd", 3) || strcspn(name, ",:") != 2 ||
        strcspn("ab\xff", "\xff") != 2 || strcpy_s(name, 3, "abc") != 34 || *name)
        return 229;
    uint16_t dst[3] = {1, 2, 3};
    if (wmemcpy_s(dst, 3, L"ok", 3) || wcsncmp(dst, L"ok", 3) ||
        wmemcpy_s(dst, 2, L"ok", 3) != 34 || dst[0] || dst[1] ||
        wmemcpy_s(NULL, 0, NULL, 0))
        return 230;
    return 0;
}
