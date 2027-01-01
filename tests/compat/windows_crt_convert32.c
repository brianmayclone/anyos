// SPDX-License-Identifier: MIT
// PE32 CRT contracts. Exit zero on success or the first failed source line.
#include <stdint.h>
typedef uint16_t W;
typedef unsigned U;
#define I __declspec(dllimport)
#define CHECK(test) do { if (!(test)) ExitProcess(__LINE__); } while (0)
I __declspec(noreturn) void __stdcall ExitProcess(U);
I float strtof(const char *, char **);
I long double strtold(const char *, char **);
I double _wcstod_l(const W *, W **, void *);
I W *_wcslwr(W *);
I W *_wcsupr(W *);
I int _wcsicmp_l(const W *, const W *, void *);
I int memcpy_s(void *, U, const void *, U);
I int wmemmove_s(W *, U, const W *, U);
I unsigned long _byteswap_ulong(unsigned long);
I uint64_t _byteswap_uint64(uint64_t);
I W _byteswap_ushort(W);
I int _get_errno(int *);
I int _set_errno(int);
typedef void (*Handler)(const W *, const W *, const W *, U, uintptr_t);
I Handler _set_invalid_parameter_handler(Handler);
static volatile int invalid;
static void rejected(const W *a, const W *b, const W *c, U line, uintptr_t p) {
    CHECK(!a && !b && !c && !line && !p);
    ++invalid;
}
int _fltused = 1;

static void numbers(void) {
    static const char single[] = " -12.5x", extended[] = "+16777217!", invalid[] = "  -?";
    static const W wide[] = L"6.25e1;", none[] = L" ?";
    char *end = 0;
    W *last = 0;
    CHECK(strtof(single, &end) == -12.5f && end == single + 6);
    CHECK(strtof(invalid, &end) == 0 && end == invalid);
    // One beyond the consecutive integer range of binary32.
    CHECK(strtold(extended, &end) == 16777217.0L && end == extended + 9);
    CHECK(strtold("0.125", 0) == 0.125L);
    CHECK(_wcstod_l(wide, &last, 0) == 62.5 && last == wide + 6);
    CHECK(_wcstod_l(none, &last, 0) == 0 && last == none);
}

static void strings(void) {
    W s[] = {'A', 'b', '9', 0, '!'};
    CHECK(_wcslwr(s) == s && s[0] == 'a' && s[1] == 'b' && s[2] == '9');
    CHECK(_wcsupr(s) == s && s[0] == 'A' && s[1] == 'B' && !s[3] && s[4] == '!');
    CHECK(!_wcsicmp_l(s, L"aB9", 0) && _wcsicmp_l(s, L"ab", 0) > 0);
    CHECK(_wcsicmp_l(L"aa", s, 0) < 0);
    W moved[] = {0x1234, 0, 0x5678, 0, 0xabcd};
    CHECK(!wmemmove_s(moved + 1, 3, moved, 3));
    CHECK(moved[1] == 0x1234 && !moved[2] && moved[3] == 0x5678 && moved[4] == 0xabcd);
    CHECK(!wmemmove_s(moved, 3, moved + 1, 3));
    CHECK(moved[0] == 0x1234 && !moved[1] && moved[2] == 0x5678);
    unsigned char bytes[5] = {0, 0, 0, 0, 77};
    CHECK(!memcpy_s(bytes, 4, moved, 4));
    CHECK(bytes[0] == 0x34 && bytes[1] == 0x12 && !bytes[2] && !bytes[3] && bytes[4] == 77);
    CHECK(!memcpy_s(0, 0, 0, 0) && !wmemmove_s(0, 0, 0, 0));
    int error = 0;
    Handler previous = _set_invalid_parameter_handler(rejected);
    CHECK(!_set_errno(0) && wmemmove_s(moved, 1, s, 2) == 34);
    CHECK(!_get_errno(&error) && error == 34);
    CHECK(invalid == 1 && moved[0] == 0x1234);
    CHECK(memcpy_s(bytes, 4, moved, 5) == 34 && invalid == 2);
    CHECK(!bytes[0] && !bytes[1] && !bytes[2] && !bytes[3] && bytes[4] == 77);
    CHECK(_set_invalid_parameter_handler(previous) == rejected);
}

void mainCRTStartup(void) {
    int error = 0;
    CHECK(!_set_errno(73) && !_get_errno(&error) && error == 73);
    CHECK(!_set_errno(0) && !_get_errno(&error) && !error);
    numbers();
    strings();
    // Call through imported addresses even when the compiler knows intrinsics.
    unsigned long (*volatile swap32)(unsigned long) = _byteswap_ulong;
    uint64_t (*volatile swap64)(uint64_t) = _byteswap_uint64;
    W (*volatile swap16)(W) = _byteswap_ushort;
    CHECK(swap32(0x81234567UL) == 0x67452381UL);
    CHECK(swap64(0x0123456789abcdefULL) == 0xefcdab8967452301ULL);
    CHECK(swap16(0x80ff) == 0xff80);
    ExitProcess(0);
}
