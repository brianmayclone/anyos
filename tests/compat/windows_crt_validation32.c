// SPDX-License-Identifier: MIT
// PE32 CRT calls use cdecl. Exit zero on success or the first failed line.
typedef unsigned U;
typedef unsigned short W;
typedef int (__cdecl *NewHandler)(U);
typedef void (__cdecl *InvalidHandler)(const W *, const W *, const W *, U, U);
#define CRT __declspec(dllimport)
CRT void __stdcall ExitProcess(U);
CRT int *__cdecl _errno(void);
CRT NewHandler __cdecl _set_new_handler(NewHandler);
CRT NewHandler __cdecl _query_new_handler(void);
CRT int __cdecl _callnewh(U);
CRT InvalidHandler __cdecl _set_invalid_parameter_handler(InvalidHandler);
CRT void __cdecl _invalid_parameter_noinfo(void);
CRT int __cdecl _wcsset_s(W *, U, W);
CRT double __cdecl _difftime64(long long, long long);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
int _fltused = 1;

static volatile U calls, request, invalid;
static int __cdecl retry(U bytes) {
    ++calls;
    request = bytes;
    return 7;
}
static int __cdecl stop(U bytes) {
    ++calls;
    request = bytes;
    return 0;
}
static void __cdecl rejected(const W *expr, const W *fn, const W *file, U line, U reserved) {
    CHECK(!expr && !fn && !file && !line && !reserved);
    ++invalid;
}

static void allocation(void) {
    CHECK(!_query_new_handler() && !_callnewh(1));
    CHECK(!_set_new_handler(retry) && _query_new_handler() == retry);
    CHECK(_callnewh(0x81234567) == 1 && calls == 1 && request == 0x81234567);
    CHECK(_set_new_handler(stop) == retry && _query_new_handler() == stop);
    CHECK(!_callnewh(0) && calls == 2 && request == 0);
    CHECK(_set_new_handler(0) == stop && !_query_new_handler());
    CHECK(!_callnewh(64) && calls == 2 && !invalid);
}

static void strings(void) {
    W s[] = {0xaaaa, 'a', 'b', 0, 0xeeee};
    CHECK(!_wcsset_s(s + 1, 3, 0x3a9));
    CHECK(s[0] == 0xaaaa && s[1] == 0x3a9 && s[2] == 0x3a9 && !s[3] && s[4] == 0xeeee);
    CHECK(!_wcsset_s(s + 3, 1, 'x') && !s[3] && s[4] == 0xeeee && !invalid);
    *_errno() = 0;
    CHECK(_wcsset_s(0, 1, 'x') == 22 && *_errno() == 22 && invalid == 1);
    *_errno() = 0;
    CHECK(_wcsset_s(s + 1, 0, 'x') == 22 && *_errno() == 22 && invalid == 2);
    CHECK(s[1] == 0x3a9 && s[2] == 0x3a9);
    // No NUL within the supplied two units. Neither guard may change.
    s[3] = 0xcccc;
    *_errno() = 0;
    CHECK(_wcsset_s(s + 1, 2, 'x') == 22 && *_errno() == 22 && invalid == 3);
    CHECK(s[0] == 0xaaaa && !s[1] && s[3] == 0xcccc && s[4] == 0xeeee);
}

static void difference(void) {
    CHECK(_difftime64(0, 0) == 0.0);
    CHECK(_difftime64(0x100000001LL, 0) == 4294967297.0);
    CHECK(_difftime64(4, 0x100000007LL) == -4294967299.0);
    CHECK(_difftime64(0x20000000000001LL, 0x20000000000000LL) == 1.0 && invalid == 3);
    *_errno() = 0;
    CHECK(_difftime64(-1, 1) == 0.0 && *_errno() == 22 && invalid == 4);
    *_errno() = 0;
    CHECK(_difftime64(1, -0x100000000LL) == 0.0 && *_errno() == 22 && invalid == 5);
}

void mainCRTStartup(void) {
    CHECK(!_set_invalid_parameter_handler(rejected));
    allocation();
    strings();
    difference();
    _invalid_parameter_noinfo();
    CHECK(invalid == 6 && _set_invalid_parameter_handler(0) == rejected);
    ExitProcess(0);
}
