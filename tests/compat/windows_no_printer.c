// SPDX-License-Identifier: MIT
// Printing without a printer, network places and mouse input: a program gets
// an answer and goes on. Exit code 0, or the line that failed.
#include <stddef.h>
#include <stdint.h>
#define API(type) __declspec(dllimport) type __stdcall
typedef uintptr_t H;
typedef uint32_t U;
API(__declspec(noreturn) void) ExitProcess(U);
API(U) GetLastError(void);
API(void) SetLastError(U);
API(H) GetDC(H);
API(int) ReleaseDC(H, H);
API(void) mouse_event(U, U, U, U, H);
API(int) StartDocW(H, const void *);
API(int) StartDocA(H, const void *);
API(int) PrintDlgW(void *);
API(int) PrintDlgA(void *);
API(int) PageSetupDlgW(void *);
API(U) PrintDlgExW(void *);
API(U) WNetOpenEnumW(U, U, U, const void *, H *);
API(U) WNetCloseEnum(H);
API(U) WNetAddConnection2W(const void *, const void *, const void *, U);
API(U) WNetCancelConnection2W(const void *, U, int);
API(int) IsNetworkAlive(U *);
API(int) IsDestinationReachableW(const wchar_t *, U *);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
enum { WIDE = sizeof(H) == 8 };
void mainCRTStartup(void) {
    static union { U u[40]; H h[20]; } r;
    U *const flags = &r.u[WIDE ? 10 : 5];
    r.u[0] = WIDE ? 120 : 66;
    *flags = 0x400; // PD_RETURNDEFAULT shows nothing
    CHECK(!PrintDlgW(&r) && !PrintDlgA(&r) && !PrintDlgW(0));
    *flags = 0x80; // PD_NOWARNING
    CHECK(!PrintDlgW(&r));
    r.u[0] = WIDE ? 136 : 84;
    CHECK(!PrintDlgExW(&r) && !r.u[r.u[0] / 4 - 1]);
    r.u[0] = 1;
    CHECK(PrintDlgExW(&r) == 0x80070057);
    r.u[0] = WIDE ? 128 : 84;
    r.u[WIDE ? 8 : 4] = 0x400, *flags = 0;
    CHECK(!PageSetupDlgW(&r));
    const H dc = GetDC(0);
    static const struct { int size; const void *name, *file, *type; U more; } doc = {sizeof doc, L"Test"};
    SetLastError(0);
    CHECK(StartDocW(dc, &doc) == -1 && GetLastError() == 1801 && StartDocA(dc, &doc) == -1);
    ReleaseDC(0, dc);
    mouse_event(1, 5, 5, 0, 0);
    H list = 5;
    CHECK(WNetOpenEnumW(2, 0, 0, 0, &list) == 1222 && !list && WNetCloseEnum(list) == 6);
    CHECK(WNetAddConnection2W(&doc, 0, 0, 0) == 1222 && WNetCancelConnection2W(L"Z:", 0, 0) == 2250);
    U kind = 9, info[4] = {16, 9, 9, 9};
    const int alive = IsNetworkAlive(&kind);
    CHECK(kind == (U)alive && !GetLastError());
    CHECK(IsDestinationReachableW(L"example.com", info) == alive && info[1] == 1 && !info[2]);
    CHECK(!IsNetworkAlive(0) && GetLastError() == 87 && !IsDestinationReachableW(L"", 0));
    ExitProcess(0);
}
