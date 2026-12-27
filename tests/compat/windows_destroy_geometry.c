// SPDX-License-Identifier: MIT
// A window keeps its geometry while it handles WM_DESTROY and WM_NCDESTROY.
// Console handles can be duplicated, executable heaps run code. PE32 and PE32+.
#include <stdint.h>
#include <stddef.h>
typedef uint32_t U;
typedef uint16_t W;
typedef uintptr_t H;
#define API __declspec(dllimport) __stdcall
typedef intptr_t (__stdcall *Proc)(H, U, uintptr_t, intptr_t);
typedef struct { U size, style; Proc proc; int extra, window_extra; H instance, icon, cursor, brush; const W *menu, *name; H small; } Class;
API void ExitProcess(U);
API H GetModuleHandleW(const W *);
API uint16_t RegisterClassExW(const Class *);
API H CreateWindowExW(U, const W *, const W *, U, int, int, int, int, H, H, H, void *);
API int DestroyWindow(H);
API int IsWindow(H);
API intptr_t DefWindowProcW(H, U, uintptr_t, intptr_t);
API int GetWindowRect(H, int *);
API int GetClientRect(H, int *);
API int ClientToScreen(H, int *);
API int ScreenToClient(H, int *);
API H GetStdHandle(U);
API H GetCurrentProcess(void);
API int DuplicateHandle(H, H, H, H *, U, int, U);
API int CloseHandle(H);
API U GetFileType(H);
API U GetLastError(void);
API H HeapCreate(U, size_t, size_t);
API void *HeapAlloc(H, U, size_t);
API int HeapDestroy(H);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
static int frame[4], client[4], origin[2];
static unsigned seen, calls;
static int same(const int *a, const int *b, int n) {
    while (n--) if (a[n] != b[n]) return 0;
    return 1;
}
static intptr_t __stdcall proc(H h, U m, uintptr_t w, intptr_t l) {
    if (m == 2 || m == 0x82) {
        int r[4], p[2] = {0, 0};
        CHECK(IsWindow(h));
        CHECK(GetWindowRect(h, r) && same(r, frame, 4));
        CHECK(GetClientRect(h, r) && same(r, client, 4));
        CHECK(ClientToScreen(h, p) && same(p, origin, 2));
        CHECK(ScreenToClient(h, p) && !p[0] && !p[1]);
        calls++;
        // A call from here starts a second round and completes it. One from
        // there changes nothing.
        const int second = seen & 1;
        seen |= m == 2 ? 1 : 2;
        CHECK(m != 2 || (DestroyWindow(h) && !IsWindow(h) == !second));
    }
    return DefWindowProcW(h, m, w, l);
}
void mainCRTStartup(void) {
    Class c = {sizeof c, 0, proc, 0, 0, GetModuleHandleW(0), 0, 0, 0, 0, L"DestroyGeometry", 0};
    CHECK(RegisterClassExW(&c));
    H h = CreateWindowExW(0, c.name, L"Geometry", 0x10cf0000, 60, 70, 320, 240, 0, 0, c.instance, 0);
    CHECK(h && GetWindowRect(h, frame) && GetClientRect(h, client) && ClientToScreen(h, origin));
    CHECK(client[2] > 0 && client[3] > 0);
    CHECK(DestroyWindow(h) && seen == 3 && calls == 3 && !IsWindow(h));
    int r[4], p[2] = {0, 0};
    CHECK(!GetWindowRect(h, r) && !ClientToScreen(h, p));

    H out = GetStdHandle((U)-11), copy = 0, self = GetCurrentProcess();
    CHECK(DuplicateHandle(self, out, self, &copy, 0, 0, 2) && copy && GetFileType(copy) == GetFileType(out));
    CHECK(CloseHandle(copy));
    CHECK(!DuplicateHandle(self, 0x7654, self, &copy, 0, 0, 2) && GetLastError() == 6);

    H heap = HeapCreate(0x40000, 0, 0); // HEAP_CREATE_ENABLE_EXECUTE
    volatile unsigned char *code = heap ? HeapAlloc(heap, 8, 16) : 0;
    CHECK(code && !code[15]);
    code[0] = 0xb8; code[1] = 42; code[5] = 0xc3; // mov eax, 42; ret
    CHECK(((int (*)(void))(uintptr_t)code)() == 42);
    CHECK(HeapDestroy(heap));
    ExitProcess(0);
}
