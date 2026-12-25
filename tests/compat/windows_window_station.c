// SPDX-License-Identifier: MIT
// Window stations and desktops of a program, as a browser sandbox makes them.
#include <stdint.h>
typedef uintptr_t H;
typedef uint32_t U;
typedef uint16_t W;
#define I __declspec(dllimport)
#define A __stdcall
I H A GetProcessWindowStation(void);
I int A SetProcessWindowStation(H);
I H A CreateWindowStationW(const W *, U, U, void *);
I H A OpenWindowStationW(const W *, int, U);
I int A CloseWindowStation(H);
I H A CreateDesktopW(const W *, const W *, void *, U, U, void *);
I H A OpenDesktopW(const W *, U, int, U);
I int A CloseDesktop(H);
I H A GetThreadDesktop(U);
I int A SetThreadDesktop(H);
I int A GetUserObjectInformationW(H, int, void *, U, U *);
I int A GetUserObjectInformationA(H, int, void *, U, U *);
I U A GetCurrentThreadId(void);
I U A GetLastError(void);
I void *A LocalFree(void *);
I U A GetSecurityInfo(H, U, U, void **, void **, void **, void **, void **);
I U A SetSecurityInfo(H, U, U, void *, void *, void *, void *);
I __declspec(noreturn) void A ExitProcess(U);
#define CHECK(n, x) do { if (!(x)) ExitProcess(n); } while (0)

static int same(const W *a, const W *b) {
    while (*a && *a == *b) ++a, ++b;
    return *a == *b;
}
static int named(H object, const W *name) {
    W text[64];
    U size;
    return GetUserObjectInformationW(object, 2, text, sizeof text, &size) && same(text, name);
}

void start(void) {
    H home = GetProcessWindowStation(), desk = GetThreadDesktop(GetCurrentThreadId());
    CHECK(1, home && desk && named(home, L"WinSta0") && named(desk, L"Default"));
    struct { U length; void *descriptor; int inherit; } attributes = {sizeof attributes, 0, 0};
    void *list = 0, *other = 0, *descriptor = 0;
    CHECK(2, !GetSecurityInfo(home, 7, 4, 0, 0, &list, 0, &attributes.descriptor) && list);

    H station = CreateWindowStationW(0, 0, 0x80000008, &attributes);
    W text[64];
    char type[16];
    U size, flags[3];
    CHECK(3, station && station != home);
    CHECK(4, GetUserObjectInformationW(station, 2, text, sizeof text, &size) && size > 2 && !same(text, L"WinSta0"));
    CHECK(5, GetUserObjectInformationW(station, 1, flags, sizeof flags, 0) && !flags[2]);
    CHECK(6, SetProcessWindowStation(station) && GetProcessWindowStation() == station);
    CHECK(7, !CloseWindowStation(station)); // still in use
    H desktop = CreateDesktopW(L"wxe_test", 0, 0, 0, 0xe0003, &attributes);
    CHECK(8, desktop && desktop != desk && named(desktop, L"wxe_test"));
    CHECK(9, GetUserObjectInformationA(desktop, 3, type, sizeof type, &size) && size == 8 && type[0] == 'D');
    CHECK(10, SetProcessWindowStation(home) && GetProcessWindowStation() == home);
    CHECK(11, !OpenDesktopW(L"wxe_test", 0, 0, 1) && GetLastError() == 2); // on the other station

    CHECK(12, !GetSecurityInfo(desktop, 7, 4, 0, 0, &other, 0, &descriptor) && ((W *)other)[1] == ((W *)list)[1]);
    U empty[2] = {0x00080002, 0};
    CHECK(13, !SetSecurityInfo(desktop, 7, 4, 0, 0, empty, 0));
    LocalFree(descriptor);
    CHECK(14, !GetSecurityInfo(desktop, 7, 4, 0, 0, &other, 0, &descriptor) && ((W *)other)[1] == 8);
    LocalFree(descriptor);
    // An integrity label: none at first, then a low one, never above our own
    CHECK(19, !GetSecurityInfo(desktop, 7, 16, 0, 0, 0, &other, &descriptor) && !other);
    LocalFree(descriptor);
    U label[7] = {0x001c0002, 1, 0x00140011, 1, 0x00000101, 0x10000000, 0x1000};
    CHECK(20, !SetSecurityInfo(desktop, 7, 16, 0, 0, 0, label));
    CHECK(21, !GetSecurityInfo(desktop, 7, 16, 0, 0, 0, &other, &descriptor) && other && ((U *)other)[6] == 0x1000);
    LocalFree(descriptor);
    label[6] = 0x4000;
    CHECK(22, SetSecurityInfo(desktop, 7, 16, 0, 0, 0, label) == 1314);
    label[2] = 0x00140000;
    CHECK(23, SetSecurityInfo(desktop, 7, 16, 0, 0, 0, label) == 1336);
    LocalFree(attributes.descriptor);

    CHECK(15, SetThreadDesktop(desk) && !SetThreadDesktop(desktop + 4) && GetLastError() == 6);
    CHECK(16, CloseDesktop(desktop) && !CloseDesktop(desktop) && GetLastError() == 6);
    CHECK(17, CloseWindowStation(station) && !CloseWindowStation(station));
    H again = OpenWindowStationW(L"winsta0", 0, 1);
    CHECK(18, again && CloseWindowStation(again) && named(home, L"WinSta0"));
    ExitProcess(0);
}
