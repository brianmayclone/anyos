// SPDX-License-Identifier: MIT
// Resolve the same dynamic entry points as ATL on a Windows desktop.
#include <stdint.h>
typedef uint32_t U;
typedef U (__stdcall *Proc)(U, U, U, U);
#define API __declspec(dllimport) __stdcall
U API LoadLibraryW(const uint16_t *);
API void *GetProcAddress(U, const char *);
U API VirtualQuery(const void *, U *, U);
__declspec(noreturn) void API ExitProcess(U);

static void (__stdcall *release)(void *);
static void *second;
static U __stdcall receive(U object, U msg, U w, U l) {
    if (msg != 0x401 || w != 0xfedcba98 || l != 0x81234567) ExitProcess(9);
    if (object == 2) release(second);
    return object + 0x80000000;
}

// Legacy ATL 3 binds a WNDPROC to its C++ object using the PE32
// _stdcallthunk layout. The binding is writable data, not an RX stub.
static struct {
    U signature, object;
    uint8_t branch, displacement[4], padding[3];
} binding;
_Static_assert(sizeof(binding) == 16, "ATL 3 binding layout");
static struct { U calls; } window;

static U __stdcall legacy_window(U object, U message, U w, U l) {
    if (object != (U)&window) ExitProcess(12);
    if (message != 0x402 || w != 0x8bad1234 || l != 0xfedc5678) ExitProcess(13);
    ++window.calls;
    return 0x80123456;
}

unsigned short API RegisterClassA(const U *);
U API CreateWindowExA(U, const char *, const char *, U, int, int, int, int, U, U, U, U);
U API SetWindowLongA(U, int, U);
int API DestroyWindow(U);

static U created, destroyed;
static U __stdcall instance(U h, U msg, U w, U l) {
    (void)h; (void)w; (void)l;
    if (msg == 1 && ++created == 2) DestroyWindow(h);
    if (msg == 2 || msg == 0x82) ++destroyed;
    return 0;
}
static U __stdcall bootstrap(U h, U msg, U w, U l) {
    (void)w; (void)l;
    if (msg != 0x81 || SetWindowLongA(h, -4, (U)instance) != (U)bootstrap)
        ExitProcess(16);
    return 1;
}
static void check_subclass(void) {
    static const char name[] = "WXE instance";
    const U cls[10] = {0, (U)bootstrap, 0, 0, 0, 0, 0, 0, 0, (U)name};
    if (!RegisterClassA(cls)) ExitProcess(17);
    U h = CreateWindowExA(0, name, name, 0, 0, 0, 64, 64, 0, 0, 0, 0);
    if (!h || created != 1 || !DestroyWindow(h) || destroyed != 2) ExitProcess(18);
    if (CreateWindowExA(0, name, name, 0, 0, 0, 64, 64, 0, 0, 0, 0) ||
        created != 2 || destroyed != 4) ExitProcess(19);
}

static void check_legacy(void) {
    U before[7], after[7];
    binding.signature = 0x042444c7;
    binding.object = (U)&window;
    binding.branch = 0xe9;
    U delta = (U)legacy_window - ((U)&binding + 13);
    for (U i = 0; i < 4; ++i)
        binding.displacement[i] = (uint8_t)(delta >> (8 * i));
    if (VirtualQuery(&binding, before, sizeof before) != sizeof before || before[5] != 4)
        ExitProcess(10);
    if (VirtualQuery(legacy_window, after, sizeof after) != sizeof after || after[5] != 0x20)
        ExitProcess(11);
    Proc callback = (Proc)&binding;
    for (U i = 1; i <= 2; ++i) {
        if (callback(0x1000 + i, 0x402, 0x8bad1234, 0xfedc5678) != 0x80123456 ||
            window.calls != i) ExitProcess(14);
        if (VirtualQuery(&binding, after, sizeof after) != sizeof after ||
            after[0] != before[0] || after[5] != before[5]) ExitProcess(15);
    }
}

void mainCRTStartup(void) {
    U m = LoadLibraryW(L"atlthunk.dll");
    if (!m) ExitProcess(1);
    void *(__stdcall *allocate)(void) = GetProcAddress(m, "AtlThunk_AllocateData");
    void (__stdcall *init)(void *, Proc, U) = GetProcAddress(m, "AtlThunk_InitData");
    Proc (__stdcall *code)(void *) = GetProcAddress(m, "AtlThunk_DataToCode");
    release = GetProcAddress(m, "AtlThunk_FreeData");
    if (!allocate || !init || !code || !release) ExitProcess(2);
    void *first = allocate();
    second = allocate();
    if (!first || !second || first == second) ExitProcess(3);
    init(first, receive, 1);
    init(second, receive, 2);
    Proc a = code(first), b = code(second);
    if (!a || !b || a == b) ExitProcess(4);
    U info[7];
    if (VirtualQuery(a, info, sizeof info) != sizeof info || info[5] != 0x20 ||
        VirtualQuery(first, info, sizeof info) != sizeof info || info[5] != 4) ExitProcess(5);
    if (a(123, 0x401, 0xfedcba98, 0x81234567) != 0x80000001 ||
        b(456, 0x401, 0xfedcba98, 0x81234567) != 0x80000002) ExitProcess(6);
    init(first, receive, 3);
    if (code(first) != a || a(789, 0x401, 0xfedcba98, 0x81234567) != 0x80000003)
        ExitProcess(7);
    release(first);
    for (U i = 0; i < 2048; ++i) {
        void *slot = allocate();
        if (!slot) ExitProcess(8);
        release(slot);
    }
    check_legacy();
    check_subclass();
    ExitProcess(0);
}
