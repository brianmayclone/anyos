// SPDX-License-Identifier: MIT
// Canonical property names and their keys, exit 0
#define API __declspec(dllimport) __stdcall
typedef unsigned U;
typedef unsigned short W;
typedef struct { U a; W b, c; unsigned char d[8]; U id; } Key;
API void ExitProcess(U);
API void CoTaskMemFree(void *);
API U PSGetPropertyKeyFromName(const W *, Key *);
API U PSGetNameFromPropertyKey(const Key *, W **);
static int same(const void *a, const void *b, U n) {
    const unsigned char *x = a, *y = b;
    while (n && *x == *y) ++x, ++y, --n;
    return !n;
}
#define CHECK(code, condition) do { if (!(condition)) ExitProcess(code); } while (0)
void mainCRTStartup(void) {
    static const struct { const W *name; Key key; } known[] = {
        {L"System.AppUserModel.ID", {0x9f4c2855, 0x9f79, 0x4b39, {0xa8, 0xd0, 0xe1, 0xd4, 0x2d, 0xe1, 0xd5, 0xf3}, 5}},
        {L"System.Title", {0xf29f85e0, 0x4ff9, 0x1068, {0xab, 0x91, 0x08, 0x00, 0x2b, 0x27, 0xb3, 0xd9}, 2}},
        {L"System.Size", {0xb725f130, 0x47ef, 0x101a, {0xa5, 0xf1, 0x02, 0x60, 0x8c, 0x9e, 0xeb, 0xac}, 12}},
        {L"System.FileVersion", {0x0cef7d53, 0xfa64, 0x11d1, {0xa2, 0x03, 0x00, 0x00, 0xf8, 0x1f, 0xed, 0xee}, 4}},
        {L"System.Link.TargetParsingPath", {0xb9b4b3fc, 0x2b51, 0x4a42, {0xb5, 0xd8, 0x32, 0x41, 0x46, 0xaf, 0xcf, 0x25}, 2}},
        {L"System.Link.Arguments", {0x436f2667, 0x14e2, 0x4feb, {0xb3, 0x0a, 0x14, 0x6c, 0x53, 0xb5, 0xb6, 0x74}, 100}},
    };
    Key key;
    W *name;
    for (U i = 0; i < sizeof known / sizeof *known; ++i) {
        CHECK(10 + i, !PSGetPropertyKeyFromName(known[i].name, &key) && same(&key, &known[i].key, sizeof key));
        CHECK(20 + i, !PSGetNameFromPropertyKey(&key, &name) && same(name, known[i].name, 24));
        CoTaskMemFree(name);
    }
    CHECK(30, PSGetPropertyKeyFromName(L"system.title", &key) == 0x8002802b);
    CHECK(31, PSGetPropertyKeyFromName(L"System.Titles", &key) == 0x8002802b);
    key.id = 9999;
    CHECK(32, PSGetNameFromPropertyKey(&key, &name) == 0x8002802b && !name);
    ExitProcess(0);
}
