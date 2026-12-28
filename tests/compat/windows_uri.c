// SPDX-License-Identifier: MIT
// Addresses in their parts, and the numbers of UI Automation. Exit code 0, or
// the number of the failed check.
#include <stddef.h>
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
#define API __declspec(dllimport)
API void ExitProcess(U);
API void SysFreeString(W *);
API U CreateUri(const W *, U, uintptr_t, void **);
API U CreateUriWithFragment(const W *, const W *, U, uintptr_t, void **);
API U IsValidURL(void *, const W *, U);
API int UiaLookupId(U, const void *);
#define CALL(o, slot, ...) ((U (__stdcall *)(void *, ##__VA_ARGS__))(*(void ***)(o))[slot])
#define CHECK(code, what) do { if (!(what)) ExitProcess(code); } while (0)
static int equal(const W *a, const W *b) {
    while (*a && *a == *b) ++a, ++b;
    return *a == *b;
}
// The property as the numbered function and as the general one give it.
static int part(void *uri, U property, U expected, const W *text) {
    W *a = 0, *b = 0;
    U n = 0, hr = CALL(uri, 7 + property, W **)(uri, &a);
    int ok = hr == expected && a && equal(a, text) && CALL(uri, 3, U, W **, U)(uri, property, &b, 0) == hr && b && equal(b, text);
    ok = ok && CALL(uri, 4, U, U *, U)(uri, property, &n, 0) == hr && !text[n];
    SysFreeString(a);
    SysFreeString(b);
    return ok;
}
static U number(void *uri, U slot) {
    U value = 0;
    return CALL(uri, slot, U *)(uri, &value) ? 0xffff0000 : value;
}
void mainCRTStartup(void) {
    void *uri = &uri, *same, *found;
    int is = 0;
    CHECK(1, !CreateUri(L"HTTPS://me:key@Login.Example.com:443/a/../b c.HTM?q=1#top", 0, 0, &uri) && uri);
    CHECK(2, part(uri, 0, 0, L"https://me:key@login.example.com/b%20c.HTM?q=1#top"));
    CHECK(3, part(uri, 1, 0, L"me:key@login.example.com") && part(uri, 2, 0, L"https://login.example.com/b%20c.HTM?q=1#top"));
    CHECK(4, part(uri, 3, 0, L"example.com") && part(uri, 4, 0, L".HTM") && part(uri, 5, 0, L"#top") && part(uri, 6, 0, L"login.example.com"));
    CHECK(5, part(uri, 7, 0, L"key") && part(uri, 8, 0, L"/b%20c.HTM") && part(uri, 9, 0, L"/b%20c.HTM?q=1") && part(uri, 10, 0, L"?q=1"));
    CHECK(6, part(uri, 12, 0, L"https") && part(uri, 13, 0, L"me:key") && part(uri, 14, 0, L"me"));
    CHECK(7, number(uri, 22) == 1 && number(uri, 23) == 443 && number(uri, 24) == 11 && number(uri, 26) == 0x3ffff);
    CHECK(8, !CreateUri(L"https://me:key@login.example.com/b%20c.HTM?q=1#top", 0, 0, &same));
    CHECK(9, !CALL(uri, 27, void *, int *)(uri, same, &is) && is == 1 && !CALL(uri, 6, U, int *)(uri, 5, &is) && is == 1);
    static const U iuri[4] = {0xa39ee748, 0x48176a27, 0x9113f2a6, 0x9058ef4b}, other[4] = {1};
    CHECK(10, !CALL(uri, 0, const void *, void **)(uri, iuri, &found) && found == uri && CALL(uri, 2)(uri) == 1);
    CHECK(11, CALL(uri, 0, const void *, void **)(uri, other, &found) == 0x80004002 && !found && !CALL(uri, 2)(uri) && !CALL(same, 2)(same));

    CHECK(20, !CreateUri(L"C:\\My Files\\a.docx", 4, 0, &uri) && part(uri, 0, 0, L"file:///C:/My%20Files/a.docx") && part(uri, 6, 1, L""));
    CHECK(21, number(uri, 24) == 9 && number(uri, 23) == 0xffff0000 && !CALL(uri, 2)(uri));
    CHECK(22, !CreateUri(L"a/b.txt", 1, 0, &uri) && part(uri, 0, 1, L"") && part(uri, 8, 0, L"a/b.txt") && !CALL(uri, 2)(uri));
    CHECK(23, !CreateUriWithFragment(L"http://a.example/", L"part", 0, 0, &uri) && part(uri, 5, 0, L"#part") && !CALL(uri, 2)(uri));
    CHECK(24, CreateUri(L"a/b.txt", 0, 0, &uri) == 0x80070057 && !uri && CreateUri(L"http://", 0, 0, &uri) == 0x80070057);
    CHECK(25, CreateUri(L"http://a", 0x110, 0, &uri) == 0x80070057 && CreateUri(0, 0, 0, &uri) == 0x80070057);
    CHECK(26, !IsValidURL(0, L"http://a.example/x", 0) && IsValidURL(0, L"no address", 0) == 1);

    static const U name[4] = {0xc3a6921b, 0x44f14a99, 0x1861a6bc, 0x31c45270}, button[4] = {0x5a78e369, 0x4f33c6a1, 0xf279d7a9, 0x8e780c0d};
    CHECK(30, UiaLookupId(0, name) == 30005 && UiaLookupId(3, button) == 50000 && !UiaLookupId(1, name) && !UiaLookupId(0, other));
    ExitProcess(0);
}
