// SPDX-License-Identifier: MIT
// EnumServicesStatusW and EnumServicesStatusExW, whole and in pages, against
// a service of this test's own. PE32 and PE32+. Needs administrator rights.
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
typedef uintptr_t H;
#define API __declspec(dllimport) __stdcall
API void ExitProcess(U);
API U GetLastError(void);
API H OpenSCManagerW(const W *, const W *, U);
API H CreateServiceW(H, const W *, const W *, U, U, U, U, const W *, const W *, U *, const W *, const W *, const W *);
API H OpenServiceW(H, const W *, U);
API int DeleteService(H);
API int CloseServiceHandle(H);
API int GetServiceKeyNameW(H, const W *, W *, U *);
API int GetServiceDisplayNameW(H, const W *, W *, U *);
API int EnumServicesStatusW(H, U, U, void *, U, U *, U *, U *);
API int EnumServicesStatusExW(H, U, U, U, void *, U, U *, U *, U *, const W *);
typedef struct { W *name, *display; U status[7]; } Row;
typedef struct { W *name, *display; U status[9]; } RowEx;
_Static_assert(sizeof(Row) == (sizeof(void *) == 4 ? 36 : 48), "ENUM_SERVICE_STATUSW");
static W fold(W c) { return c >= 'a' && c <= 'z' ? c - 32 : c; }
static int same(const W *a, const W *b) { // Service names ignore case.
    while (*a && fold(*a) == fold(*b)) ++a, ++b;
    return fold(*a) == fold(*b);
}
static H service;
static void check(int ok, U line) {
    if (ok) return;
    if (service) DeleteService(service);
    ExitProcess(line);
}
#define CHECK(x) check(!!(x), __LINE__)

void mainCRTStartup(void) {
    static __declspec(align(8)) unsigned char buffer[65536], page[1200];
    U needed = 0, count = 9, resume = 0, total = 0;
    H sc = OpenSCManagerW(0, 0, 0xf003f), limited = OpenSCManagerW(0, 0, 1);
    CHECK(sc && limited);
    if ((service = OpenServiceW(sc, L"anyOSListTest", 0x10000))) DeleteService(service), CloseServiceHandle(service);
    service = CreateServiceW(sc, L"anyOSListTest", L"List test display", 0xf01ff, 0x10, 3, 1, L"C:\\none.exe", L"anyOSGroup", 0, 0, 0, 0);
    CHECK(service);
    CHECK(!EnumServicesStatusW(limited, 0x30, 3, buffer, sizeof buffer, &needed, &count, 0) && GetLastError() == 5);
    CHECK(!EnumServicesStatusW(sc, 0x30, 0, buffer, sizeof buffer, &needed, &count, 0) && GetLastError() == 87);
    CHECK(!EnumServicesStatusW(sc, 0x30, 3, 0, 0, &needed, &count, &resume) && GetLastError() == 234 && needed && !count);
    U whole = needed;
    resume = 0;
    CHECK(!EnumServicesStatusW(sc, 0x30, 3, buffer, whole - 2, &needed, &count, 0) && GetLastError() == 234);
    CHECK(EnumServicesStatusW(sc, 0x30, 3, buffer, whole, &needed, &count, &resume) && !needed && !resume && count);
    int found = 0;
    for (U i = 0; i < count; ++i) {
        const Row *r = (Row *)buffer + i;
        CHECK(r->status[0] & 0x30);
        if (same(r->name, L"anyOSListTest")) {
            CHECK(same(r->display, L"List test display") && r->status[0] == 0x10 && r->status[1] == 1);
            ++found;
        }
    }
    CHECK(found == 1);
    // In pages every service appears exactly once.
    U part = 0, last;
    resume = 0;
    do {
        last = EnumServicesStatusW(sc, 0x30, 3, page, sizeof page, &needed, &part, &resume);
        CHECK(last || (GetLastError() == 234 && part && resume));
        total += part;
    } while (!last);
    CHECK(total == count);
    // Stopped services only, by state, by type and by group.
    CHECK(EnumServicesStatusW(sc, 0x30, 1, buffer, sizeof buffer, &needed, &count, 0));
    for (U i = 0; i < count; ++i) CHECK(((Row *)buffer)[i].status[1] != 1);
    CHECK(EnumServicesStatusExW(sc, 0, 0x30, 2, buffer, sizeof buffer, &needed, &count, 0, L"anyOSGroup"));
    CHECK(count == 1 && same(((RowEx *)buffer)->name, L"anyOSListTest") && !((RowEx *)buffer)->status[7]);
    CHECK(EnumServicesStatusExW(sc, 0, 0x0b, 3, buffer, sizeof buffer, &needed, &count, 0, L"anyOSGroup") && !count);
    CHECK(!EnumServicesStatusExW(sc, 1, 0x30, 3, buffer, sizeof buffer, &needed, &count, 0, 0) && GetLastError() == 124);
    // Between the two names of a service
    W text[64];
    U n = 5;
    CHECK(!GetServiceKeyNameW(limited, L"List test display", text, &n) && GetLastError() == 122 && n == 13);
    n = 64;
    CHECK(GetServiceKeyNameW(limited, L"list TEST display", text, &n) && n == 13 && same(text, L"anyOSListTest"));
    n = 17;
    CHECK(!GetServiceDisplayNameW(limited, L"anyOSListTest", text, &n) && GetLastError() == 122 && n == 17);
    n = 18;
    CHECK(GetServiceDisplayNameW(limited, L"anyOSListTest", text, &n) && n == 17 && same(text, L"List test display"));
    CHECK(!GetServiceKeyNameW(limited, L"anyOSListTest", text, &n) && GetLastError() == 1060);
    CHECK(!GetServiceDisplayNameW(limited, L"anyOSNoSuch", text, &n) && GetLastError() == 1060);
    CHECK(DeleteService(service) && CloseServiceHandle(service));
    service = 0;
    CHECK(CloseServiceHandle(limited) && CloseServiceHandle(sc));
    ExitProcess(0);
}
