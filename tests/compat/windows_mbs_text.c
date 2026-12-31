// SPDX-License-Identifier: MIT
// The CRT functions for texts of characters with one or more bytes, in the
// code page that a program starts with. Exit code 0, or the failed line.
#include <stddef.h>
typedef unsigned char B;
#define API(t) __declspec(dllimport) t __cdecl
API(int) _mbscmp(const B *, const B *);
API(int) _mbsicmp(const B *, const B *);
API(int) _mbsnbicmp(const B *, const B *, size_t);
API(int) _mbsnbcmp(const B *, const B *, size_t);
API(size_t) _mbsnccnt(const B *, size_t);
API(size_t) _mbsnbcnt(const B *, size_t);
API(B *) _mbsinc(const B *);
API(B *) _mbsdec(const B *, const B *);
API(B *) _mbschr(const B *, unsigned);
API(B *) _mbsrchr(const B *, unsigned);
API(B *) _mbsstr(const B *, const B *);
API(B *) _mbspbrk(const B *, const B *);
API(size_t) _mbscspn(const B *, const B *);
API(size_t) _mbsspn(const B *, const B *);
API(B *) _mbstok_s(B *, const B *, B **);
API(int) _mbslwr_s(B *, size_t);
API(int) _mbsupr_s(B *, size_t);
API(B *) _mbsrev(B *);
API(int) _mbscpy_s(B *, size_t, const B *);
API(int) _mbscat_s(B *, size_t, const B *);
API(int) _mbsnbcpy_s(B *, size_t, const B *, size_t);
API(B *) _mbsnbcpy(B *, const B *, size_t);
API(B *) _mbsnbcat(B *, const B *, size_t);
API(int) _ismbcspace(unsigned);
__declspec(dllimport) __declspec(noreturn) void __stdcall ExitProcess(unsigned);
#define T(s) ((const B *)(s))
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)

void start(void) {
    static B text[32], tokens[] = ",,one, two;three";
    const B *path = T("C:\\Demo\\a.txt");
    B *next = 0;
    CHECK(_mbscmp(T("abc"), T("abc")) == 0 && _mbscmp(T("abc"), T("abd")) < 0 && _mbscmp(T("b"), T("abc")) > 0);
    CHECK(_mbscmp(T("ab"), T("abc")) < 0 && _mbsicmp(T("Setup.EXE"), T("sETUP.exe")) == 0);
    CHECK(_mbsnbicmp(T("ABCx"), T("abcy"), 3) == 0 && _mbsnbicmp(T("ABCx"), T("abcy"), 4) < 0);
    CHECK(_mbsnbcmp(T("abX"), T("abY"), 2) == 0 && _mbsnbcmp(T("abX"), T("abY"), 3) < 0);
    CHECK(_mbsnccnt(path, 3) == 3 && _mbsnccnt(T("ab"), 9) == 2 && _mbsnbcnt(path, 4) == 4);
    CHECK(_mbsinc(path) == path + 1 && _mbsdec(path, path + 5) == path + 4 && !_mbsdec(path, path));
    CHECK(_mbschr(path, '\\') == path + 2 && _mbsrchr(path, '\\') == path + 7 && !_mbsrchr(path, '?'));
    CHECK(_mbsrchr(path, 0) == path + 13 && _mbschr(path, 0) == path + 13);
    CHECK(_mbsstr(path, T("Demo")) == path + 3 && !_mbsstr(path, T("demo")) && _mbsstr(path, T("")) == path);
    CHECK(_mbspbrk(path, T(".\\")) == path + 2 && !_mbspbrk(path, T("?*")));
    CHECK(_mbscspn(path, T("\\")) == 2 && _mbsspn(path, T("C:\\")) == 3);
    B *one = _mbstok_s(tokens, T(",; "), &next), *two = _mbstok_s(0, T(",; "), &next);
    B *three = _mbstok_s(0, T(",; "), &next);
    CHECK(!_mbscmp(one, T("one")) && !_mbscmp(two, T("two")) && !_mbscmp(three, T("three")));
    CHECK(!_mbstok_s(0, T(",; "), &next));
    CHECK(!_mbscpy_s(text, 32, T("Citrus")) && !_mbscat_s(text, 32, T(" 12")) && !_mbscmp(text, T("Citrus 12")));
    CHECK(!_mbslwr_s(text, 32) && !_mbscmp(text, T("citrus 12")) && !_mbsupr_s(text, 32));
    CHECK(!_mbscmp(_mbsrev(text), T("21 SURTIC")));
    CHECK(_mbsnbcpy_s(text, 4, T("abcdef"), (size_t)-1) == 80 && !_mbscmp(text, T("abc")));
    CHECK(!_mbsnbcpy_s(text, 4, T("abcdef"), 2) && !_mbscmp(text, T("ab")));
    CHECK(!_mbscmp(_mbsnbcat(text, T("cdef"), 2), T("abcd")));
    text[4] = text[5] = 'x';
    CHECK(_mbsnbcpy(text, T("zy"), 5) == text && !_mbscmp(text, T("zy")) && !text[4] && text[5] == 'x');
    CHECK(_ismbcspace(' ') && _ismbcspace('\t') && !_ismbcspace('x'));
    ExitProcess(0);
}
