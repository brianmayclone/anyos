// SPDX-License-Identifier: MIT
// Network List Manager and InternetGetConnectedState on PE32 and PE32+.
// The guest has one adapter with an address, a gateway and a name server.
#include <stddef.h>
#include <stdint.h>
typedef uint32_t U;
#define API(type) __declspec(dllimport) type __stdcall
API(void) ExitProcess(U);
API(void) Sleep(U);
API(int) InternetGetConnectedState(U *, U);
API(U) ConvertInterfaceGuidToLuid(const void *, uint64_t *);
API(U) ConvertInterfaceLuidToGuid(const uint64_t *, void *);
API(U) ConvertInterfaceIndexToLuid(U, uint64_t *);
API(U) ConvertInterfaceLuidToIndex(const uint64_t *, U *);
API(U) GetIfEntry2(void *);
API(U) GetIfEntry(void *);
API(U) GetIfTable(void *, U *, int);
API(long) CoInitializeEx(void *, U);
API(void) CoUninitialize(void);
API(long) CoCreateInstance(const void *, void *, U, const void *, void **);
typedef struct { void **v; } Obj;
#define FN(o, slot, ...) ((long(__stdcall *)(Obj *, ##__VA_ARGS__))(o)->v[slot])
#define NLM(n) {n, 0x4a9b570f, 0x9f19698d, 0x3b72a5db}
static const U class_id[] = NLM(0xdcb00c01), list_id[] = NLM(0xdcb00000), events[] = NLM(0xdcb00001),
               cost_id[] = NLM(0xdcb00008), cost_events[] = NLM(0xdcb00009), other[] = NLM(0xdcb000ff),
               unknown[] = {0, 0, 0xc0, 0x46000000}, points[] = {0xb196b284, 0x101abab4, 0xaa009cb6, 0x071d3400};
static long sink_refs = 1;
static int equal(const U *a, const U *b) { return a[0] == b[0] && a[1] == b[1] && a[2] == b[2] && a[3] == b[3]; }
static long __stdcall sink_query(Obj *o, const U *iid, void **out) {
    *out = NULL;
    if (!equal(iid, events)) return (long)0x80004002;
    ++sink_refs;
    *out = o;
    return 0;
}
static long __stdcall sink_ref(Obj *o) { return (void)o, ++sink_refs; }
static long __stdcall sink_drop(Obj *o) { return (void)o, --sink_refs; }
#define CHECK(n, x) do { if (!(x)) ExitProcess(n); } while (0)

void start(void) {
    U flags = 0, state = 0, cookie = 0;
    // The lease may arrive after the program started.
    for (int i = 0; i < 100 && !InternetGetConnectedState(&flags, 0); ++i) Sleep(100);
    CHECK(1, InternetGetConnectedState(&flags, 0) && flags == 2 && !InternetGetConnectedState(&flags, 1));
    CHECK(2, CoInitializeEx(NULL, 0) >= 0);
    Obj *list = NULL, *same = NULL, *cost = NULL, *box = NULL, *point = NULL, *none = (void *)1;
    CHECK(3, !CoCreateInstance(class_id, NULL, 1, list_id, (void **)&list) && list);
    CHECK(4, CoCreateInstance(class_id, NULL, 1, other, (void **)&none) == (long)0x80004002 && !none);
    short yes = 0;
    CHECK(5, !FN(list, 11, short *)(list, &yes) && yes == -1);
    yes = 0;
    CHECK(6, !FN(list, 12, short *)(list, &yes) && yes == -1 && !FN(list, 13, U *)(list, &state) && state == 0x40);
    CHECK(7, !FN(list, 0, const void *, Obj **)(list, cost_id, &cost) && !FN(cost, 3, U *, void *)(cost, &state, NULL) && state == 1);
    static U plan[14];
    CHECK(8, !FN(cost, 4, void *, void *)(cost, plan, NULL) && plan[4] == ~0u && !plan[5] && plan[13] == 0);
    // The plan names the adapter that IP Helper describes.
    uint64_t luid = 0, copy = 0;
    U adapter[4], index = 0;
    CHECK(20, !ConvertInterfaceGuidToLuid(plan, &luid) && luid && !ConvertInterfaceLuidToGuid(&luid, adapter) && equal(adapter, plan));
    CHECK(21, !ConvertInterfaceLuidToIndex(&luid, &index) && index && !ConvertInterfaceIndexToLuid(index, &copy) && copy == luid);
    CHECK(22, ConvertInterfaceGuidToLuid(class_id, &copy) == 87 && !copy && ConvertInterfaceIndexToLuid(index + 9, &copy) == 2);
    static U row[338];
    CHECK(23, GetIfEntry2(row) == 87);
    row[2] = index;
    CHECK(24, !GetIfEntry2(row) && equal(row + 3, plan) && row[264] == 6 && row[282] == 6 && !row[284] && row[289] == 1);
    // The older table has the same adapter: index, type, MAC and state.
    static U table[217], entry[215];
    U bytes = 0;
    CHECK(25, GetIfTable(NULL, NULL, 0) == 87 && GetIfTable(NULL, &bytes, 1) == 122 && bytes >= 864 && bytes <= sizeof table);
    bytes = 863;
    CHECK(26, GetIfTable(table, &bytes, 1) == 122 && !table[0]);
    CHECK(27, !GetIfTable(table, &bytes, 1) && table[0] == 1 && table[129] == index && table[130] == 6 && table[133] == 6 &&
              table[134] == row[264 + 1] && table[136] == 1 && table[137] == 5 && table[151]);
    CHECK(28, GetIfEntry(NULL) == 87 && GetIfEntry(entry) == 13);
    entry[128] = index;
    CHECK(29, !GetIfEntry(entry) && entry[129] == 6 && entry[133] == table[134] && entry[136] == 5);
    CHECK(9, !FN(cost, 0, const void *, Obj **)(cost, unknown, &same) && same == list && FN(same, 2)(same) == 2);
    CHECK(10, !FN(list, 0, const void *, Obj **)(list, points, &box) &&
              FN(box, 4, const void *, Obj **)(box, other, &none) == (long)0x80040200 && !none &&
              !FN(box, 4, const void *, Obj **)(box, events, &point));
    U id[4];
    CHECK(11, !FN(point, 3, U *)(point, id) && equal(id, events));
    static void *methods[3];
    methods[0] = (void *)sink_query;
    methods[1] = (void *)sink_ref;
    methods[2] = (void *)sink_drop;
    Obj sink = {methods};
    CHECK(12, !FN(point, 5, Obj *, U *)(point, &sink, &cookie) && cookie && sink_refs == 2);
    CHECK(13, !FN(point, 6, U)(point, cookie) && sink_refs == 1 && FN(point, 6, U)(point, cookie) < 0);
    // The last release drops a subscription that is still open.
    CHECK(14, !FN(point, 5, Obj *, U *)(point, &sink, &cookie) && sink_refs == 2);
    Obj *cost_point = NULL;
    CHECK(15, !FN(box, 4, const void *, Obj **)(box, cost_events, &cost_point) &&
              FN(cost_point, 5, Obj *, U *)(cost_point, &sink, &cookie) < 0 && !cookie);
    FN(cost_point, 2)(cost_point);
    FN(point, 2)(point);
    FN(box, 2)(box);
    FN(cost, 2)(cost);
    CHECK(16, sink_refs == 2 && !FN(list, 2)(list) && sink_refs == 1);
    CoUninitialize();
    ExitProcess(0);
}
