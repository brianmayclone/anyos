// SPDX-License-Identifier: MIT
// A task dialog without a timer is ended while its loop waits: by EndDialog of
// its own thread and of another one, and by TDM_CLICK_BUTTON of another one.
// Needs no input. The exit code is the line of the first failed check.
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
typedef uintptr_t H;
#define API(type) __declspec(dllimport) type __stdcall
#pragma pack(push, 1)
typedef struct {
    U size;
    H parent, instance;
    U flags, common;
    const W *title, *icon, *heading, *content;
    U count;
    const void *buttons;
    int first;
    U radio_count;
    const void *radios;
    int first_radio;
    const W *check, *expanded, *more, *less, *footer_icon, *footer;
    U (__stdcall *callback)(H, U, H, H, H);
    H data;
    U width;
} Config;
#pragma pack(pop)
API(void) ExitProcess(U);
API(void) Sleep(U);
API(H) CreateThread(void *, H, U (__stdcall *)(void *), void *, U, U *);
API(U) WaitForSingleObject(H, U);
API(U) GetLastError(void);
API(U) TaskDialogIndirect(const Config *, int *, int *, int *);
API(H) SendMessageW(H, U, H, H);
API(int) EndDialog(H, H);
API(int) IsWindow(H);
API(H) GetDesktopWindow(void);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
enum { OWN, OTHER, CLICK };
static volatile H window;
static volatile U clicked, destroyed;
static volatile int ended;

static U __stdcall notify(H h, U event, H value, H extra, H way) {
    (void)value, (void)extra;
    if (event == 0) { // TDN_CREATED
        window = h;
        if (way == OWN) CHECK(EndDialog(h, 7) && !clicked);
    }
    if (event == 2) ++clicked;   // TDN_BUTTON_CLICKED
    if (event == 5) ++destroyed; // TDN_DESTROYED
    return 0;
}
static U __stdcall other(void *way) {
    while (!window) Sleep(10);
    Sleep(500); // the loop has nothing left to do
    if ((H)way == CLICK) SendMessageW(window, 0x466, 2, 0);
    else ended = EndDialog(window, 9);
    return 0;
}
static U __stdcall watchdog(void *unused) {
    (void)unused;
    Sleep(15000);
    ExitProcess(255); // a dialog did not end
    return 0;
}

void start(void) {
    CHECK(CreateThread(0, 0, watchdog, 0, 0, 0));
    for (H way = OWN; way <= CLICK; ++way) {
        window = 0, clicked = destroyed = 0, ended = 0;
        Config c = {.size = sizeof c, .flags = 0x200, .common = 8, .title = L"Task dialog", .content = L"Ends by itself",
                    .callback = notify, .data = way};
        H thread = way == OWN ? 0 : CreateThread(0, 0, other, (void *)way, 0, 0);
        int pressed = -1;
        CHECK(!TaskDialogIndirect(&c, &pressed, 0, 0));
        if (thread) CHECK(!WaitForSingleObject(thread, 5000));
        CHECK(window && !IsWindow(window) && destroyed == 1);
        CHECK(way == CLICK ? clicked == 1 && pressed == 2 : !clicked);
        CHECK(way != OTHER || ended);
    }
    CHECK(!EndDialog(GetDesktopWindow(), 1) && !EndDialog(window, 1) && GetLastError() == 1400);
    ExitProcess(0);
}
