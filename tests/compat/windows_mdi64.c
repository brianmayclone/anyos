// SPDX-License-Identifier: MIT
// PE32+ MDI frame, client and document windows. Exit code 0 is success,
// any other value is the failing source line.
#include <stdint.h>
typedef uintptr_t H;
typedef uint16_t W;
#define API __declspec(dllimport)
API H CreateWindowExW(unsigned, const W *, const W *, unsigned, int, int, int, int, H, H, H, void *);
API H CreateMDIWindowW(const W *, const W *, unsigned, int, int, int, int, H, H, intptr_t);
API uint16_t RegisterClassExW(const void *);
API intptr_t DefFrameProcW(H, H, unsigned, uintptr_t, intptr_t);
API intptr_t DefMDIChildProcW(H, unsigned, uintptr_t, intptr_t);
API intptr_t SendMessageW(H, unsigned, uintptr_t, intptr_t);
API int SendMessageTimeoutW(H, unsigned, uintptr_t, intptr_t, unsigned, unsigned, uintptr_t *);
API int GetClientRect(H, int *), GetWindowRect(H, int *), GetWindowInfo(H, void *);
API int IsWindow(H), IsZoomed(H), ShowWindow(H, int), DestroyWindow(H), SetWindowPos(H, H, int, int, int, int, unsigned);
API int GetWindowLongW(H, int), SetMenu(H, H), DestroyMenu(H), InSendMessage(void);
API H GetParent(H), GetMenu(H), CreateMenu(void), SetFocus(H), GetFocus(void);
API unsigned GetLastError(void);
API _Noreturn void ExitProcess(unsigned);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)

static H client, activated[2];
static unsigned activations, maximized_sizes, closes;
static intptr_t seen_param;

// Frames usually create their client while they handle WM_CREATE.
static intptr_t frame_proc(H h, unsigned m, uintptr_t w, intptr_t l) {
    if (m == 1) {
        uintptr_t setup[2] = {0, 1000}; // CLIENTCREATESTRUCT
        client = CreateWindowExW(0, L"mdiclient", 0, 0x46000001, 0, 0, 0, 0, h, 0xcac, 0x140000000, setup); // any module
        return client ? 0 : -1;
    }
    return DefFrameProcW(h, client, m, w, l);
}
static intptr_t child_proc(H h, unsigned m, uintptr_t w, intptr_t l) {
    if (m == 0x81) { // CREATESTRUCT.lpCreateParams is an MDICREATESTRUCT
        const char *mdi = *(const char *const *)l;
        seen_param = *(const intptr_t *)(mdi + 48);
    }
    if (m == 0x222) activated[0] = w, activated[1] = l, activations++;
    if (m == 5 && w == 2) maximized_sizes++;
    if (m == 2) closes++;
    if (m == 0x401) return InSendMessage() ? -1 : 77;
    return DefMDIChildProcW(h, m, w, l);
}
static void add_class(const W *name, void *proc) {
    uintptr_t wc[10] = {80, (uintptr_t)proc, 0, 0, 0, 0, 0, 0, (uintptr_t)name, 0};
    CHECK(RegisterClassExW(wc));
}
static H active(int *zoomed) { return (H)SendMessageW(client, 0x229, 0, (intptr_t)zoomed); }

void start(void) {
    add_class(L"MdiProbeFrame", frame_proc);
    add_class(L"MdiProbeChild", child_proc);
    H frame = CreateWindowExW(0, L"MdiProbeFrame", L"MDI probe", 0x10cf0000, 0, 0, 640, 480, 0, 0, 0, 0);
    CHECK(frame);
    CHECK(ShowWindow(client, 5) == 0);
    CHECK(client && GetParent(client) == frame && !active(0));
    CHECK(!DefFrameProcW(frame, client, 5, 0, 300 << 16 | 400));
    int r[4], a[4], zoomed = 5;
    CHECK(GetClientRect(client, r) && r[2] == 400 && r[3] == 300);

    uintptr_t create[7] = {(uintptr_t)L"MdiProbeChild", (uintptr_t)L"one", 0,
                           10 | (uint64_t)20 << 32, 200 | (uint64_t)100 << 32, 0x10cf0000, 0x1234};
    H one = (H)SendMessageW(client, 0x220, 0, (intptr_t)create);
    CHECK(one && seen_param == 0x1234 && GetParent(one) == client);
    CHECK((GetWindowLongW(one, -20) & 0x40) && GetWindowLongW(one, -12) == 1000);
    CHECK(active(&zoomed) == one && !zoomed && activated[1] == one);
    CHECK(GetWindowRect(one, a) && a[2] - a[0] == 200 && a[3] - a[1] == 100);
    H two = CreateMDIWindowW(L"MdiProbeChild", L"two", 0x10000000, 0, 0, 120, 80, client, 0, 7);
    CHECK(two && seen_param == 7 && active(0) == two && GetWindowLongW(two, -12) == 1001);
    CHECK(activated[0] == one && activated[1] == two);

    SendMessageW(client, 0x225, two, 0); // maximize, then follow the client
    CHECK(IsZoomed(two) && maximized_sizes && active(&zoomed) == two && zoomed);
    CHECK(GetClientRect(two, a) && a[2] == 400 && a[3] == 300);
    DefFrameProcW(frame, client, 5, 0, 320 << 16 | 500);
    CHECK(GetClientRect(two, a) && a[2] == 500 && a[3] == 320);
    SendMessageW(client, 0x224, 0, 0); // the next document inherits the state
    CHECK(active(&zoomed) == one && zoomed && !IsZoomed(two));
    CHECK(GetWindowRect(two, a) && a[2] - a[0] == 120 && a[3] - a[1] == 80);
    CHECK(ShowWindow(one, 9) && !IsZoomed(one) && GetWindowRect(one, a) && a[2] - a[0] == 200);

    DefFrameProcW(frame, client, 0x111, 1001, 0); // window menu command
    CHECK(active(0) == two);
    SetFocus(client);
    CHECK(GetFocus() == two);
    SendMessageW(two, 0x10, 0, 0);
    CHECK(!IsWindow(two) && closes == 1 && active(0) == one);

    uintptr_t reply = 0;
    CHECK(SendMessageTimeoutW(one, 0x401, 0, 0, 2, 500, &reply) && reply == 77);
    CHECK(!SendMessageTimeoutW(two, 0x401, 0, 0, 2, 500, &reply) && GetLastError() == 1400);
    H menu = CreateMenu();
    CHECK(menu && !GetMenu(frame) && SetMenu(frame, menu) && GetMenu(frame) == menu);
    CHECK(!SetMenu(one, menu) && SetMenu(frame, 0) && !GetMenu(frame) && DestroyMenu(menu));
    // Maximizing or restoring by message also shows a hidden document.
    ShowWindow(one, 0);
    CHECK(!(GetWindowLongW(one, -16) & 0x10000000));
    SendMessageW(client, 0x225, one, 0);
    CHECK(IsZoomed(one) && (GetWindowLongW(one, -16) & 0x10000000));
    ShowWindow(one, 0);
    SendMessageW(client, 0x223, one, 0);
    CHECK(!IsZoomed(one) && (GetWindowLongW(one, -16) & 0x10000000));
    unsigned info[15] = {60};
    CHECK(GetWindowInfo(one, info) && info[3] - info[1] == 200 && !GetWindowInfo(two, info));
    // A document can be created hidden. It is not the active one before it shows,
    // and then takes the size that was asked for.
    CHECK(DestroyWindow(one) && !active(0));
    create[5] = 0x00cf0000;
    H late = (H)SendMessageW(client, 0x220, 0, (intptr_t)create);
    CHECK(late && !(GetWindowLongW(late, -16) & 0x10000000) && !active(0));
    ShowWindow(late, 3);
    CHECK((GetWindowLongW(late, -16) & 0x10000000) && active(&zoomed) == late && zoomed);
    CHECK(GetClientRect(late, a) && a[2] == 500 && a[3] == 320);
    CHECK(DestroyWindow(late) && !active(0) && DestroyWindow(frame) && !IsWindow(client));
    ExitProcess(0);
}
