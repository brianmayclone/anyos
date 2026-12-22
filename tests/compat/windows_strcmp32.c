// SPDX-License-Identifier: MIT
// PE32 SHLWAPI name imports, including the bounded forms used by MSXML.
#include <stdint.h>
typedef uint16_t W;
typedef uint32_t U;
#define API __declspec(dllimport) __stdcall
API __declspec(noreturn) void ExitProcess(U);
API U LoadLibraryA(const char *);
API void *GetProcAddress(U, const char *);
API int FreeLibrary(U);
API int StrCmpNIW(const W *, const W *, int);
API int StrCmpNW(const W *, const W *, int);
API int StrCmpW(const W *, const W *);
API int StrCmpIW(const W *, const W *);

static int test(void) {
    // Mismatched suffixes beyond the non-terminated input spans must
    // have no effect. Trailing guards make a stray full comparison fail.
    static const struct { W span[3], guard[2]; } a = {{'x','m','l'}, {'a',0}},
        b = {{'x','m','l'}, {'z',0}}, c = {{'X','M','L'}, {'z',0}};
    static const W early[] = {'x',0,'z',0}, shorter[] = {'x',0,'a',0};
    if (StrCmpNIW(L"x", L"y", 0) || StrCmpNW(L"x", L"y", 0)) return 10;
    if (StrCmpNIW(L"X1", L"x2", 1) || StrCmpNW(L"x1", L"x2", 1) ||
        !StrCmpNW(L"X", L"x", 1)) return 11;
    if (StrCmpNW(a.span, b.span, 3) || StrCmpNIW(a.span, c.span, 3) ||
        !StrCmpNW(a.span, c.span, 3)) return 12;
    if (StrCmpNW(early, shorter, 3) || StrCmpNIW(early, shorter, 3) ||
        StrCmpW(early, shorter) || StrCmpIW(early, shorter)) return 13;
    if (StrCmpNW(early, L"xy", 3) >= 0 || StrCmpNIW(L"XY", shorter, 3) <= 0 ||
        StrCmpW(L"", L"xml") >= 0 || StrCmpIW(L"Xml", L"") <= 0) return 14;
    if (StrCmpNW(L"ab", L"ac", 2) >= 0 || StrCmpNW(L"ac", L"ab", 2) <= 0 ||
        StrCmpNIW(L"Ab", L"ac", 2) >= 0 || StrCmpNIW(L"ac", L"Ab", 2) <= 0) return 15;
    if (StrCmpW(L"ab", L"ac") >= 0 || StrCmpW(L"ac", L"ab") <= 0 ||
        StrCmpIW(L"Ab", L"ac") >= 0 || StrCmpIW(L"ac", L"Ab") <= 0) return 16;
    if (StrCmpIW(L"Größe", L"GRÖßE") || StrCmpNIW(L"größe", L"GRÖSSE", 3) ||
        !StrCmpW(L"Xml", L"xml") || StrCmpW(L"Xml", L"Xml")) return 17;
    U module = LoadLibraryA("shlwapi.dll");
    if (!module) return 18;
    if (GetProcAddress(module, "StrCmpNIW") != (void *)StrCmpNIW ||
        GetProcAddress(module, "StrCmpNW") != (void *)StrCmpNW ||
        GetProcAddress(module, "StrCmpW") != (void *)StrCmpW ||
        GetProcAddress(module, "StrCmpIW") != (void *)StrCmpIW) return 19;
    return FreeLibrary(module) ? 0 : 20;
}

void mainCRTStartup(void) { ExitProcess(test()); }
