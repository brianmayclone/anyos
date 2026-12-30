// SPDX-License-Identifier: MIT
// PE32 task dialog probe. Import COMCTL32 ordinal 345 as a setup program
// would, exercise the modal loop, and check the callback ABI and results.
// No input is needed. The exit code identifies the failed check.
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
#define API __declspec(dllimport)
#define CHECK(code, cond) do { if (!(cond)) ExitProcess(code); } while (0)

typedef struct { int id; const W *text; } Button;
typedef struct {
    U size, parent, instance, flags, common;
    const W *title, *icon, *heading, *content;
    U count;
    const Button *buttons;
    int first;
    U radio_count;
    const Button *radios;
    int first_radio;
    const W *check, *expanded, *more, *less, *footer_icon, *footer;
    U (__stdcall *callback)(U, U, U, U, U);
    U data, width;
} Config;
_Static_assert(sizeof(Config) == 96 && sizeof(Button) == 8, "PE32 task dialog layout");

API __declspec(noreturn) void __stdcall ExitProcess(U);
API U __stdcall LoadLibraryW(const W *);
API void *__stdcall GetProcAddress(U, const char *);
API U __stdcall TaskDialogIndirect(const Config *, int *, int *, int *);
API U __stdcall SendMessageW(U, U, U, U);
API int __stdcall PostMessageW(U, U, U, U);
API int __stdcall IsWindow(U);
API int __stdcall IsWindowVisible(U);
API U __stdcall GetDlgItem(U, int);
enum { CREATED = 0, CLICKED = 2, TIMER = 4, DESTROYED = 5, RADIO = 6, CONSTRUCTED = 7, CHECKED = 8 };
enum { CLICK = 0x400 + 102, RANGE = 0x400 + 105, POSITION = 0x400 + 106,
       SELECT = 0x400 + 110, VERIFY = 0x400 + 113 };
enum { STAY = 101, FINISH = 102, FIRST = 201, SECOND = 202 };
static U window, constructed, created, ticks, selected, verified, clicks, destroyed;

static U __stdcall notify(U h, U event, U value, U extra, U data) {
    (void)extra;
    CHECK(10, data == 0x82345678u && h);
    if (event == CONSTRUCTED) {
        CHECK(11, !constructed && !created && GetDlgItem(h, STAY) && GetDlgItem(h, FINISH));
        window = h;
        ++constructed;
    }
    CHECK(12, h == window && !destroyed);
    switch (event) {
    case CREATED:
        CHECK(13, constructed && !created && IsWindow(h) && IsWindowVisible(h));
        CHECK(14, GetDlgItem(h, STAY) && GetDlgItem(h, FINISH));
        ++created;
        SendMessageW(h, RANGE, 0, 60u << 16);
        SendMessageW(h, POSITION, 27, 0);
        CHECK(15, SendMessageW(h, POSITION, 54, 0) == 27);
        break;
    case TIMER:
        if (++ticks == 1) {
            CHECK(16, created && IsWindowVisible(h));
            CHECK(17, PostMessageW(h, SELECT, SECOND, 0));
            CHECK(18, PostMessageW(h, VERIFY, 1, 0));
            CHECK(19, PostMessageW(h, CLICK, STAY, 0));
            CHECK(20, PostMessageW(h, CLICK, FINISH, 0));
        }
        CHECK(21, ticks < 25);
        break;
    case RADIO:
        CHECK(22, value == SECOND && !selected);
        ++selected;
        break;
    case CHECKED:
        CHECK(23, value == 1 && !verified);
        ++verified;
        break;
    case CLICKED:
        CHECK(24, selected && verified);
        if (++clicks == 1) {
            CHECK(25, value == STAY);
            return 1; // S_FALSE vetoes this click.
        }
        CHECK(26, clicks == 2 && value == FINISH);
        break;
    case DESTROYED:
        CHECK(27, clicks == 2);
        ++destroyed;
        break;
    }
    return 0;
}

void mainCRTStartup(void) {
    static const Button buttons[] = {{STAY, L"Stay"}, {FINISH, L"Finish"}};
    static const Button radios[] = {{FIRST, L"First"}, {SECOND, L"Second"}};
    static Config c = {
        .size = 1, .flags = 0x200 | 0x800, // progress bar and callback timer
        .title = L"WXE PE32", .heading = L"Task dialog", .content = L"Checking progress",
        .count = 2, .buttons = buttons, .first = STAY,
        .radio_count = 2, .radios = radios, .first_radio = FIRST,
        .check = L"Remember", .callback = notify, .data = 0x82345678u
    };
    U module = LoadLibraryW(L"comctl32.dll");
    CHECK(1, module);
    void *simple = GetProcAddress(module, "TaskDialog");
    void *indirect = GetProcAddress(module, "TaskDialogIndirect");
    CHECK(2, simple && simple == GetProcAddress(module, (const char *)344));
    CHECK(3, indirect && indirect != simple && indirect == GetProcAddress(module, (const char *)345));
    int pressed = -1, radio = -1, checked = -1;
    CHECK(4, TaskDialogIndirect(&c, &pressed, &radio, &checked) == 0x80070057u && !constructed);
    c.size = sizeof c;
    CHECK(5, !TaskDialogIndirect(&c, &pressed, &radio, &checked));
    CHECK(6, created && ticks && destroyed && !IsWindow(window));
    CHECK(7, pressed == FINISH && radio == SECOND && checked == 1);
    ExitProcess(0);
}
