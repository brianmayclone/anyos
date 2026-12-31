// SPDX-License-Identifier: MIT
// What a program with a web view asks about its windows and handles: the
// property store of a window, children at a point, kinds of handles, user
// objects and the answer to an accessibility client. Both architectures.
typedef __UINTPTR_TYPE__ P;
typedef unsigned u32;
typedef unsigned short W;
typedef struct { unsigned char b[16]; } Guid;
typedef struct { Guid fmt; u32 pid; } Key;
typedef struct { unsigned long long type; const W *text; P rest; } Variant;
_Static_assert(sizeof(Variant) == 8 + 2 * sizeof(P), "PROPVARIANT");
typedef struct { int x, y; } Point;
#define I __declspec(dllimport)
#define S __stdcall
I void S ExitProcess(u32);
I int S CloseHandle(P);
I u32 S GetLastError(void);
I void S SetLastError(u32);
I P S CreateEventW(void *, int, int, const W *);
I int S K32QueryWorkingSetEx(P, void *, u32);
I int S CreateProcessWithTokenW(P, u32, const W *, W *, u32, void *, const W *, void *, void *);
I u32 S NtQueryObject(P, u32, void *, u32, u32 *);
I u32 S RtlGetLastNtStatus(void);
I u32 S RtlNtStatusToDosError(u32);
I P S CreateWindowExW(u32, const W *, const W *, u32, int, int, int, int, P, P, P, void *);
I int S DestroyWindow(P);
I int S EnableWindow(P, int);
I P S ChildWindowFromPoint(P, Point);
I P S ChildWindowFromPointEx(P, Point, u32);
I u32 S GetGuiResources(P, u32);
I u32 S SHGetPropertyStoreForWindow(P, const Guid *, void **);
I u32 S PropVariantClear(Variant *);
I P S UiaReturnRawElementProvider(P, P, P, void *);
I u32 S UiaHostProviderFromHwnd(P, void **);
#define CHECK(x) do { ++step; if (!(x)) ExitProcess(step); } while (0)
static u32 step;
typedef struct Store Store;
struct Store {
    const struct {
        u32 (S *query)(Store *, const Guid *, void **);
        u32 (S *add)(Store *);
        u32 (S *release)(Store *);
        u32 (S *count)(Store *, u32 *);
        u32 (S *at)(Store *, u32, Key *);
        u32 (S *get)(Store *, const Key *, Variant *);
        u32 (S *set)(Store *, const Key *, const Variant *);
        u32 (S *commit)(Store *);
    } *vt;
};
static int same(const W *a, const W *b) {
    while (*a && *a == *b) ++a, ++b;
    return *a == *b;
}
void mainCRTStartup(void) {
    static const Guid iid = {{0xeb,0x8e,0x6d,0x88,0xf2,0x8c,0x46,0x44,0x8d,0x02,0xcd,0xba,0x1d,0xbd,0xcf,0x99}};
    static const Key app = {{{0x55,0x28,0x4c,0x9f,0x79,0x9f,0x39,0x4b,0xa8,0xd0,0xe1,0xd4,0x2d,0xe1,0xd5,0xf3}}, 5};
    P top = CreateWindowExW(0, L"STATIC", L"host", 0x10CF0000, 40, 40, 300, 200, 0, 0, 0, 0);
    P left = CreateWindowExW(0, L"STATIC", L"l", 0x50000000, 0, 0, 50, 50, top, 0, 0, 0);
    P hidden = CreateWindowExW(0, L"STATIC", L"h", 0x40000000, 100, 0, 50, 50, top, 0, 0, 0);
    CHECK(top && left && hidden);

    Store *store = 0, *again = 0;
    u32 n = 9;
    CHECK(SHGetPropertyStoreForWindow(1, &iid, (void **)&store) == 0x80070578 && !store);
    CHECK(!SHGetPropertyStoreForWindow(top, &iid, (void **)&store) && store);
    CHECK(!store->vt->count(store, &n) && !n);
    Variant name = {31, L"anyOS.Test", 0}, seen = {0};
    CHECK(!store->vt->set(store, &app, &name) && !store->vt->commit(store));
    CHECK(!SHGetPropertyStoreForWindow(top, &iid, (void **)&again) && again == store);
    CHECK(again->vt->release(again));
    CHECK(!store->vt->get(store, &app, &seen) && seen.type == 31 && seen.text != name.text && same(seen.text, name.text));
    CHECK(!PropVariantClear(&seen) && !seen.type);
    Key key;
    CHECK(!store->vt->count(store, &n) && n == 1 && !store->vt->at(store, 0, &key) && key.pid == 5);
    CHECK(store->vt->at(store, 1, &key) == 0x80070057);

    CHECK(ChildWindowFromPoint(top, (Point){10, 10}) == left);
    CHECK(ChildWindowFromPoint(top, (Point){110, 10}) == hidden);
    CHECK(ChildWindowFromPointEx(top, (Point){110, 10}, 1) == top);
    CHECK(ChildWindowFromPoint(top, (Point){80, 80}) == top && !ChildWindowFromPoint(top, (Point){-1, 5}));
    EnableWindow(left, 0);
    CHECK(ChildWindowFromPointEx(top, (Point){10, 10}, 2) == top);
    CHECK(GetGuiResources((P)-1, 1) >= 3);

    // The store outlives its window, which gives it up.
    CHECK(DestroyWindow(top));
    CHECK(!store->vt->count(store, &n) && n == 1 && !store->vt->release(store));

    P event = CreateEventW(0, 0, 0, 0);
    static P info[128];
    CHECK(!NtQueryObject(event, 2, info, sizeof info, &n) && *(W *)info == 10 && same((const W *)info[1], L"Event"));
    CHECK(CloseHandle(event) && NtQueryObject(event, 2, info, sizeof info, 0) == 0xc0000008);
    CHECK(!K32QueryWorkingSetEx((P)-1, info, sizeof info) && GetLastError() == 50);
    CHECK(RtlNtStatusToDosError(RtlGetLastNtStatus()) == 50);
    SetLastError(0);
    CHECK(!RtlGetLastNtStatus());
    W line[] = L"x";
    CHECK(!CreateProcessWithTokenW(0, 0, 0, line, 0, 0, 0, info, info) && GetLastError() == 6);
    void *host = info;
    CHECK(!UiaReturnRawElementProvider(0, 0, 0, 0) && UiaHostProviderFromHwnd(0x654320, &host) == 0x80070006 && !host);
    ExitProcess(0);
}
