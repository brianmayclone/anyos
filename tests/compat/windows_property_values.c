// SPDX-License-Identifier: MIT
// Property values made from what a program has, their order, a store in memory
// and the answers of a computer without network drives. Exit code 0, or the
// number of the failed check.
#include <stddef.h>
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
typedef struct { W type, reserved[3]; union { uint64_t bits; void *data; struct { U count; void *items; } list; }; } Value;
typedef struct { U format[4], id; } Key;
#define API __declspec(dllimport)
API void ExitProcess(U);
__declspec(dllimport) void *__stdcall LoadLibraryA(const char *);
__declspec(dllimport) void *__stdcall GetProcAddress(void *, const char *);
API U PropVariantClear(Value *);
API void SysFreeString(W *);
API U SysStringLen(const W *);
API U InitPropVariantFromBuffer(const void *, U, Value *);
API U InitPropVariantFromFileTime(const void *, Value *);
API U InitPropVariantFromStringVector(const W *const *, U, Value *);
API U PropVariantToBSTR(const Value *, W **);
API int PropVariantCompareEx(const Value *, const Value *, U, U);
API U PSCreateMemoryPropertyStore(const void *, void **);
API U WNetGetUserW(const W *, W *, U *);
API U WNetGetUniversalNameW(const W *, U, void *, U *);
API U WNetGetLastErrorW(U *, W *, U, W *, U);
#define CALL(o, slot, ...) ((U (__stdcall *)(void *, ##__VA_ARGS__))(*(void ***)(o))[slot])
#define CHECK(code, what) do { if (!(what)) ExitProcess(code); } while (0)
static int equal(const W *a, const W *b) {
    while (*a && *a == *b) ++a, ++b;
    return *a == *b;
}
static int text(W type, uint64_t bits, const W *expected) {
    Value v = {.type = type, .bits = bits};
    W *out = 0;
    int ok = !PropVariantToBSTR(&v, &out) && out && equal(out, expected) && SysStringLen(out) > 0;
    SysFreeString(out);
    return ok;
}
static int order(W a, uint64_t x, W b, uint64_t y) {
    Value v = {.type = a, .bits = x}, w = {.type = b, .bits = y};
    return PropVariantCompareEx(&v, &w, 0, 0);
}
static int words(const W *a, const W *b, U flags) {
    Value v = {.type = 31, .data = (void *)a}, w = {.type = 31, .data = (void *)b};
    return PropVariantCompareEx(&v, &w, 0, flags);
}
void mainCRTStartup(void) {
    static const U store_id[4] = {0x886d8eeb, 0x44468cf2, 0xbacd028d, 0x99cfbd1d}, other[4] = {1, 2, 3, 4};
    static const W *const list[] = {L"one", L"two"};
    Value v, w = {0};
    CHECK(1, !InitPropVariantFromBuffer("abc", 3, &v) && v.type == 0x1011 && v.list.count == 3 && ((char *)v.list.items)[2] == 'c');
    CHECK(2, !PropVariantClear(&v) && !InitPropVariantFromStringVector(list, 2, &v) && v.type == 0x101f && v.list.count == 2);
    CHECK(3, equal(((W **)v.list.items)[1], L"two") && ((W **)v.list.items)[1] != list[1] && !PropVariantClear(&v));
    const uint64_t time = 0x01dc7000abcdef01;
    CHECK(4, !InitPropVariantFromFileTime(&time, &v) && v.type == 64 && v.bits == time);

    CHECK(10, text(3, (U)-120, L"-120") && text(21, ~0ull, L"18446744073709551615") && text(20, 1ull << 63, L"-9223372036854775808"));
    CHECK(11, text(19, 0, L"0") && text(31, (uintptr_t)L"Text", L"Text") && text(30, (uintptr_t)"Text", L"Text"));
    W *none = 0;
    v = (Value){.type = 13};
    CHECK(12, PropVariantToBSTR(&v, &none) >> 31 && !none);

    CHECK(20, order(3, 5, 21, 7) == -1 && order(20, ~0ull, 19, 1) == -1 && order(3, (U)-5, 3, (U)-7) == 1 && !order(2, 9, 17, 9));
    CHECK(21, order(0, 0, 3, 1) == -1 && !order(0, 0, 1, 0) && order(13, 0, 3, 1) == 1);
    CHECK(22, order(5, 0x3ff0000000000000, 5, 0x4000000000000000) == -1 && order(5, 0xc000000000000000, 5, 0xbff0000000000000) == -1);
    CHECK(23, order(4, 0xbf800000, 4, 0x3f800000) == -1 && !order(4, 0x80000000, 4, 0));
    CHECK(24, words(L"apple", L"Banana", 0) < 0 && words(L"apple", L"APPLE", 0) && !words(L"apple", L"APPLE", 8));
    CHECK(25, words(L"apple", L"Banana", 4) > 0 && !words(L"same", L"same", 4));

    void *store = &store;
    CHECK(30, PSCreateMemoryPropertyStore(other, &store) == 0x80004002 && !store);
    CHECK(31, !PSCreateMemoryPropertyStore(store_id, &store) && store);
    Key key = {{1, 2, 3, 4}, 0}, got;
    U count = 9;
    for (U i = 0; i < 20; ++i) {
        key.id = i;
        CHECK(32, !InitPropVariantFromStringVector(list, 2, &v) && !CALL(store, 6, const Key *, const Value *)(store, &key, &v));
        PropVariantClear(&v);
    }
    CHECK(33, !CALL(store, 3, U *)(store, &count) && count == 20 && !CALL(store, 4, U, Key *)(store, 19, &got) && got.id == 19);
    CHECK(34, CALL(store, 4, U, Key *)(store, 20, &got) >> 31);
    v = (Value){.type = 19, .bits = 77}, key.id = 3;
    CHECK(35, !CALL(store, 6, const Key *, const Value *)(store, &key, &v) && !CALL(store, 3, U *)(store, &count) && count == 20);
    CHECK(36, !CALL(store, 5, const Key *, Value *)(store, &key, &w) && w.type == 19 && w.bits == 77);
    key.id = 19;
    CHECK(37, !CALL(store, 5, const Key *, Value *)(store, &key, &w) && w.type == 0x101f && equal(*(W **)w.list.items, L"one"));
    key.id = 99;
    CHECK(38, !CALL(store, 5, const Key *, Value *)(store, &key, &v) && !v.type && !CALL(store, 7)(store) && !CALL(store, 2)(store));
    CHECK(39, equal(((W **)w.list.items)[1], L"two") && !PropVariantClear(&w)); // the copy outlives the store

    W name[64];
    U size = 1, error = 5;
    CHECK(40, WNetGetUserW(0, name, &size) == 234 && size > 1);
    size = 64;
    CHECK(41, !WNetGetUserW(0, name, &size) && name[0] && WNetGetUserW(L"Z:", name, &size) == 2250);
    CHECK(42, WNetGetUniversalNameW(L"C:\\a", 1, name, &size) == 2250 && !WNetGetLastErrorW(&error, name, 64, name, 64) && !error);
    // Programs also look these libraries up while they run.
    static const char *const late[][2] = {{"mpr.dll", "WNetGetConnectionW"}, {"sensapi", "IsNetworkAlive"}};
    for (U i = 0; i < 2; ++i) {
        void *library = LoadLibraryA(late[i][0]);
        CHECK(43 + 2 * i, library);
        CHECK(44 + 2 * i, GetProcAddress(library, late[i][1]));
    }
    ExitProcess(0);
}
