// SPDX-License-Identifier: MIT
// gdi32 calls to a Windows graphics driver while none is installed (#3105).
// build-pe-display-driver.sh OUT64 OUT32. Exit 0: every answer is the documented one.
// Exit 77: the same with one card whose driver runs.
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
typedef unsigned short Unit;
typedef __UINTPTR_TYPE__ Key;
__declspec(dllimport) long __stdcall RegCreateKeyExW(Key, const Unit *, U, Unit *, U, U, void *, Key *, U *);
__declspec(dllimport) long __stdcall RegSetValueExW(Key, const Unit *, U, U, const void *, U);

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

#define EXPECT(what) do { if (!(what)) ExitProcess(code); code++; } while (0)
static U ask(U adapter, U type, void *data, U bytes) {
    query.adapter = adapter, query.type = type, query.data = data, query.bytes = bytes;
    return D3DKMTQueryAdapterInfo(&query);
}
static int put(const Unit *path, const Unit *name, const Unit *value, U bytes) {
    Key key;
    return !RegCreateKeyExW(0x80000002u, path, 0, 0, 0, 0x20006, 0, &key, 0) && !RegSetValueExW(key, name, 0, 1, value, bytes);
}
#define PUT(path, name, value) put(path, name, value, sizeof(value))
#define DEVICE L"SYSTEM\\CurrentControlSet\\Enum\\PCI\\VEN_1AF4&DEV_1050&SUBSYS_11001AF4&REV_01\\3&0"
#define CLASS L"{4d36e968-e325-11ce-bfc1-08002be10318}\\0042"
static struct { U query, flags; Unit name[260]; U type, card, bytes, status; Unit value[32]; } registry =
    {1, 1, L"VulkanDriverName", 1, 0, 0, 0, {0}};
// What the Vulkan loader asks for each card
static void with_registry(U card) {
    static const Unit driver[] = L"C:\\driver.json";
    U code = 121;
    // The probe of the other width may have left its entries.
    U first = ask(card, 48, &registry, 552);
    EXPECT(first == 0xc0000034u || (first == 0 && registry.status == 1));          // 121
    EXPECT(PUT(DEVICE, L"LocationInformation", L"PCI bus 0, device 8, function 0")); // 122
    EXPECT(PUT(DEVICE, L"Driver", CLASS));                                         // 123
    EXPECT(PUT(L"SYSTEM\\CurrentControlSet\\Control\\Class\\" CLASS, L"VulkanDriverName", driver)); // 124
    EXPECT(ask(card, 48, &registry, 552) == 0 && registry.status == 1);            // 125
    EXPECT(registry.bytes == sizeof driver);                                       // 126
    EXPECT(ask(card, 48, &registry, sizeof registry) == 0 && registry.status == 0); // 127
    for (U i = 0; i < sizeof driver / 2; i++)
        if (registry.value[i] != driver[i]) ExitProcess(128);
    registry.type = 7;
    code = 129;
    EXPECT(ask(card, 48, &registry, sizeof registry) == 0xc0000024u);              // 129
}
static void with_card(void) {
    static U place[3], names[7], type, count;
    U code = 101, card = all.list[0].handle;
    EXPECT(card && all.list[0].luid[0] && all.list[0].sources);                    // 101
    EXPECT(ask(card, 6, place, sizeof place) == 0 && place[1] < 32);               // 102
    EXPECT(ask(card, 15, &type, 4) == 0 && type == 2);                             // 103
    EXPECT(ask(card, 30, &count, 4) == 0 && count == 1);                           // 104
    EXPECT(ask(card, 31, names, sizeof names) == 0 && names[1] == 0x1af4);         // 105
    EXPECT(ask(card, 15, names, 8) == INVALID);                                    // 106
    luid.luid[0] = all.list[0].luid[0], luid.luid[1] = all.list[0].luid[1];
    EXPECT(D3DKMTOpenAdapterFromLuid(&luid) == 0 && luid.handle != card);          // 107
    EXPECT(D3DKMTCloseAdapter(&card) == 0 && D3DKMTCloseAdapter(&card) == INVALID); // 108
    EXPECT(ask(card, 15, &type, 4) == INVALID);                                    // 109
    EXPECT(ask(luid.handle, 15, &type, 4) == 0);                                   // 110
    // The driver answers this one. A driver without a half for programs refuses.
    EXPECT(ask(luid.handle, 0, names, sizeof names) >> 30 == 3);                   // 111
    with_registry(luid.handle);
    ExitProcess(77);
}

void mainCRTStartup(void) {
    U code = 1, data = 0x55aa55aa;
    all.count = 9;
    EXPECT(D3DKMTEnumAdapters(&all) == 0 && all.count <= 1);                    // 1
    if (all.count) with_card();
    some.count = 9;
    EXPECT(D3DKMTEnumAdapters2(&some) == 0 && some.count == 0);                    // 2
    some.count = 16, some.list = all.list;
    EXPECT(D3DKMTEnumAdapters2(&some) == 0 && some.count == 0);                    // 3
    EXPECT(D3DKMTOpenAdapterFromLuid(&luid) == INVALID && luid.handle == 7);       // 4
    EXPECT(D3DKMTCloseAdapter(&luid.handle) == INVALID);                           // 5
    query.adapter = 1, query.type = 15, query.data = &data, query.bytes = 4;
    EXPECT(D3DKMTQueryAdapterInfo(&query) == INVALID && data == 0x55aa55aa);       // 6
    escape.data = &data, escape.bytes = 4;
    EXPECT(D3DKMTEscape(&escape) == INVALID && data == 0x55aa55aa);                // 7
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
