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
__declspec(dllimport) size_t strcspn(const char *, const char *);

static int test_crt_strings(void) {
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
