// SPDX-License-Identifier: MIT
// gdi32 calls to a Windows graphics driver while none is installed (#3105).
// build-pe-display-driver.sh OUT64 OUT32. Exit 0: every answer is the documented one.
typedef unsigned U;
typedef unsigned long long U64;
#define API __declspec(dllimport) U __stdcall
API D3DKMTOpenAdapterFromLuid(void *);
API D3DKMTCloseAdapter(const void *);
API D3DKMTEnumAdapters(void *);
API D3DKMTEnumAdapters2(void *);
API D3DKMTEnumAdapters3(void *);
API D3DKMTQueryAdapterInfo(void *);
API D3DKMTCreateDevice(void *);
API D3DKMTEscape(const void *);
__declspec(dllimport) void __stdcall ExitProcess(U);

#define INVALID 0xc000000du
#define UNREADABLE 0xc0000005u
#define UNSUPPORTED 0xc00000bbu
typedef struct { U handle, luid[2], sources, precise; } Info;
static struct { U count; Info list[16]; } all;
static struct { U count; Info *list; } some;
static struct { U64 filter; U count; Info *list; } more;
static struct { U adapter, rest[15]; } device;
static struct { U luid[2], handle; } luid = {{0x1234, 0}, 7};
static struct { U adapter, type; void *data; U bytes; } query;
static struct { U adapter, device, type, flags; void *data; U bytes, context; } escape;
_Static_assert(sizeof all == 324 && sizeof luid == 12, "the same in both widths");
_Static_assert(sizeof some == 2 * sizeof(void *) && sizeof query == 8 + 2 * sizeof(void *), "D3DKMT_QUERYADAPTERINFO");
_Static_assert(sizeof escape == (sizeof(void *) == 8 ? 32 : 28), "D3DKMT_ESCAPE");

void mainCRTStartup(void) {
    U code = 1, data = 0x55aa55aa;
#define EXPECT(what) do { if (!(what)) ExitProcess(code); code++; } while (0)
    all.count = 9;
    EXPECT(D3DKMTEnumAdapters(&all) == 0 && all.count == 0);                       // 1
    some.count = 9;
    EXPECT(D3DKMTEnumAdapters2(&some) == 0 && some.count == 0);                    // 2
    some.count = 16, some.list = all.list;
    EXPECT(D3DKMTEnumAdapters2(&some) == 0 && some.count == 0);                    // 3
    EXPECT(D3DKMTOpenAdapterFromLuid(&luid) == UNSUPPORTED && luid.handle == 7);   // 4
    EXPECT(D3DKMTCloseAdapter(&luid.handle) == INVALID);                           // 5
    query.adapter = 1, query.type = 15, query.data = &data, query.bytes = 4;
    EXPECT(D3DKMTQueryAdapterInfo(&query) == INVALID && data == 0x55aa55aa);       // 6
    escape.data = &data, escape.bytes = 4;
    EXPECT(D3DKMTEscape(&escape) == UNSUPPORTED && data == 0x55aa55aa);            // 7
    // Addresses that are not the program's own.
    EXPECT(D3DKMTEscape(0) == INVALID && D3DKMTEnumAdapters(0) == INVALID);        // 8
    EXPECT(D3DKMTEscape((void *)16) == UNREADABLE);                                // 9
    query.data = (void *)16;
    EXPECT(D3DKMTQueryAdapterInfo(&query) == UNREADABLE);                          // 10
    // Code can be read but not written.
    EXPECT(D3DKMTEnumAdapters((void *)mainCRTStartup) == UNREADABLE);              // 11
    more.count = 9;
    EXPECT(D3DKMTEnumAdapters3(&more) == 0 && more.count == 0);                    // 12
    device.adapter = 1;
    EXPECT(D3DKMTCreateDevice(&device) == UNSUPPORTED);                            // 13
#if _WIN64
    EXPECT(D3DKMTEscape((void *)0xffffffff80000000ull) == UNREADABLE);             // 14
#endif
    ExitProcess(0);
}
