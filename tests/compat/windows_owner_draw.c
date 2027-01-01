// SPDX-License-Identifier: MIT
// PE32 and PE32+ owner-drawn buttons. Captions are accessibility text, not their artwork.
#include <stdint.h>
#include <stddef.h>
typedef unsigned U;
typedef uintptr_t H;
typedef const uint16_t *Text;
#define API(type) __declspec(dllimport) type __stdcall
API(void) ExitProcess(U);
API(H) GetModuleHandleW(Text);
API(H) GetStdHandle(int);
API(int) WriteFile(H, const char *, U, U *, void *);
API(void) Sleep(U);
API(uint16_t) RegisterClassExW(const H *);
API(int) UnregisterClassW(Text, H);
API(H) FindWindowExW(H, H, Text, Text);
API(H) FindWindowExA(H, H, const char *, const char *);
API(H) CreateWindowExW(U, Text, Text, U, int, int, int, int, H, H, H, void *);
API(H) DefWindowProcW(H, U, H, H);
API(int) DestroyWindow(H);
API(int) ShowWindow(H, int);
API(int) GetWindowRect(H, int *);
API(int) SetWindowPos(H, H, int, int, int, int, U);
API(int) MoveWindow(H, int, int, int, int, int);
API(int) UpdateWindow(H);
API(H) GetDC(H);
API(int) ReleaseDC(H, H);
API(U) GetClassLongA(H, int);
API(U) SetClassLongW(H, int, U);
API(U) GetLastError(void);
#ifdef _M_X64
API(H) GetClassLongPtrW(H, int);
API(H) SetClassLongPtrA(H, int, H);
API(U) GetWindowLongW(H, int);
API(U) SetWindowLongW(H, int, U);
#else
#define GetClassLongPtrW GetClassLongA
#define SetClassLongPtrA SetClassLongW
#endif
API(int) GetPointerDevices(U *, void *);
API(int) GetClassInfoA(H, const char *, void *);
API(int) GetClassInfoW(H, Text, void *);
API(int) GetClassInfoExA(H, const char *, void *);
API(int) GetClassInfoExW(H, Text, void *);
API(int) GetClassNameA(H, char *, int);
API(int) GetClassNameW(H, uint16_t *, int);
API(int) GetTextMetricsA(H, int *);
API(int) GetTextMetricsW(H, int *);
API(int) GetTextExtentPoint32W(H, Text, int, int *);
API(int) InvalidateRect(H, const int *, int);
API(int) GetWindowTextW(H, uint16_t *, int);
API(int) PeekMessageW(void *, H, U, U, U);
API(H) DispatchMessageW(const void *);
API(H) CreateSolidBrush(U);
API(int) DeleteObject(H);
API(H) SelectObject(H, H);
API(int) DrawTextExW(H, Text, int, int *, U, U *);
API(int) Rectangle(H, int, int, int, int);

static H buttons[2];
static U painted, clicked;
static void print(const char *text, U n) {
    U written;
    WriteFile(GetStdHandle(-11), text, n, &written, NULL);
}
static H __stdcall proc(H hwnd, U m, H w, H l) {
    if (m == 0x111 && w == 43 && l == buttons[1])
        clicked++;
    if (m != 0x2b)
        return DefWindowProcW(hwnd, m, w, l);
    struct Draw {
        U type, id, item, action, state;
        H window, dc;
        int left, top, right, bottom;
        H data;
    } *item = (struct Draw *)l;
    if (!item || w < 42 || w > 43 || item->type != 4 || item->id != w ||
        !(item->action & 1) || item->left || item->top || item->window != buttons[w-42])
        ExitProcess(32);
    U width = item->right, height = item->bottom;
    H dc = item->dc;
    H brush = CreateSolidBrush(w == 42 ? 0x40b8fc : 0x8233a1);
    H old = SelectObject(dc, brush);
    if (!old || !Rectangle(dc, 0, 0, width, height))
        ExitProcess(33);
    SelectObject(dc, old);
    DeleteObject(brush);
    if (width == 16 && height == 16 && w == 42)
        painted |= 1;
    if (width == 280 && height == 72 && w == 43)
        painted |= 2;
    return 1;
}

void mainCRTStartup(void) {
    H module = GetModuleHandleW(NULL);
#ifdef _M_X64
    H wc[10] = {80, (H)proc, 12, module, 0, 0, 0, 0, (H)L"OwnerProbe", 0};
#else
    H wc[12] = {48, 0, (H)proc, 12, 0, module, 0, 0, 0, 0, (H)L"OwnerProbe", 0};
#endif
    H atom = RegisterClassExW(wc);
    if (!atom) ExitProcess(1);
    struct ClassInfo {
        U style;
        H callback;
        int cls, wnd;
        H instance, icon, cursor, background, menu, name;
    };
    struct { struct ClassInfo info; H guard; } result;
    result.guard = 0xabcdef;
    if (!GetClassInfoA(module, "OwnerProbe", &result.info) ||
        result.info.callback != (H)proc || result.info.instance != module ||
        !result.info.name || ((char *)result.info.name)[1] != 'w' ||
        result.guard != 0xabcdef) ExitProcess(68);
    if (!GetClassInfoW(module, (Text)atom, &result.info) ||
        !result.info.name || ((Text)result.info.name)[1] != 'w' ||
        result.guard != 0xabcdef || GetClassInfoA(module, "UnknownProbe", &result.info) ||
        GetClassInfoW(module+1, L"OwnerProbe", &result.info)) ExitProcess(69);
    H ex[sizeof wc / sizeof(H)];
    if (!GetClassInfoExA(module, (const char *)atom, ex) || (U)ex[0] != sizeof wc ||
        !GetClassInfoExW(module, L"OwnerProbe", ex) || (U)ex[0] != sizeof wc)
        ExitProcess(70);
    // An EXE and a DLL may register independent local classes with the
    // same name. The second registration must not overwrite the first.
    H secondary = GetModuleHandleW(L"kernel32.dll");
    if (!secondary || secondary == module) ExitProcess(71);
#ifdef _M_X64
    wc[3] = secondary;
#else
    wc[5] = secondary;
#endif
    H sibling = RegisterClassExW(wc);
    if (!sibling || sibling == atom || RegisterClassExW(wc) ||
        !GetClassInfoA(secondary, "ownerprobe", &result.info) || result.info.instance != secondary ||
        !GetClassInfoW(module, L"OwnerProbe", &result.info) || result.info.instance != module ||
        UnregisterClassW((Text)atom, secondary) ||
        !UnregisterClassW(L"OwnerProbe", secondary) ||
        GetClassInfoA(secondary, "OwnerProbe", &result.info) ||
        !GetClassInfoW(module, L"OwnerProbe", &result.info)) ExitProcess(72);
    H root = CreateWindowExW(0, L"OwnerProbe", L"Owner probe", 0x92000000, 120, 110, 340, 0,
                             0, 0, module, NULL);
    if (!root) ExitProcess(2);
    char name[12];
    uint16_t wide[12];
    if (GetClassNameA(root, name, 12) != 10 || GetClassNameW(root, wide, 12) != 10)
        ExitProcess(65);
    for (unsigned i = 0; i <= 10; ++i)
        if (name[i] != "OwnerProbe"[i] || wide[i] != L"OwnerProbe"[i]) ExitProcess(66);
    if (GetClassNameA(root, name, 4) != 3 || name[3] || name[4] != 'r' ||
        GetClassNameW(root, wide, 4) != 3 || wide[3] || wide[4] != 'r' ||
        GetClassNameW(root, wide, 0) || GetClassNameA(root, NULL, 4)) ExitProcess(67);
    H dc = GetDC(root);
    int metrics[16], extent[2];
    if (!dc || !GetTextMetricsW(dc, metrics) || metrics[0] <= 0 ||
        !GetTextExtentPoint32W(dc, L"Sample", 6, extent) || extent[0] <= 0 || extent[1] <= 0)
        ExitProcess(6);
    int ansi[15];
    ansi[14] = 123456;
    if (GetTextMetricsA(dc, NULL) || !GetTextMetricsA(dc, ansi) || ansi[14] != 123456)
        ExitProcess(61);
    for (unsigned i = 0; i < 11; ++i)
        if (ansi[i] != metrics[i]) ExitProcess(62);
    const uint8_t *a = (const uint8_t *)ansi, *w = (const uint8_t *)metrics;
    for (unsigned i = 0; i < 4; ++i)
        if (a[44 + i] != (w[45 + i * 2] ? 255 : w[44 + i * 2])) ExitProcess(63);
    for (unsigned i = 0; i < 5; ++i)
        if (a[48 + i] != w[52 + i]) ExitProcess(64);
#ifdef CLASS_PROBE
    struct Device {
        U orientation;
        H device;
        U kind;
        H monitor;
        U cursor;
        uint16_t contacts, product[520];
    };
    _Static_assert(sizeof(struct Device) == (sizeof(H) == 8 ? 1080 : 1064), "POINTER_DEVICE_INFO ABI");
    static struct Device devices[33];
    U count = 0;
    if (GetPointerDevices(NULL, NULL) || GetLastError() != 87 ||
        !GetPointerDevices(&count, NULL) || count > 33 || !GetPointerDevices(&count, devices))
        ExitProcess(77);
    for (U i = 0; i < count; ++i)
        if (!devices[i].device || devices[i].kind != 4 || !devices[i].product[0])
            ExitProcess(78);
    H sink = CreateWindowExW(0, L"OwnerProbe", L"Sink", 0, 0, 0, 0, 0,
                             (H)-3, 0, module, NULL);
    if (!sink || FindWindowExW((H)-3, 0, (Text)atom, L"sink") != sink ||
        FindWindowExA((H)-3, sink, NULL, NULL) ||
        FindWindowExA(0, 0, "OwnerProbe", "owner probe") != root ||
        FindWindowExW(0, 0, NULL, L"Sink") != sink ||
        FindWindowExW(0, root, (Text)atom, L"Owner probe")) ExitProcess(73);
    // Extra class bytes are shared across HWNDs, with byte-aligned indices.
    H sentinel = (H)UINT64_C(0x87654321abcdef98);
    if (GetClassLongPtrW(root, 1) || SetClassLongPtrA(root, 1, sentinel) ||
        GetClassLongPtrW(sink, 1) != sentinel || GetClassLongA(root, 1) != (U)sentinel ||
        SetClassLongW(sink, 1, 123) != (U)sentinel || GetClassLongA(root, 1) != 123 ||
        SetClassLongW(root, 9, 123) || GetLastError() != 1413 ||
        SetClassLongW(root, -26, 3) || GetClassLongA(sink, -26) != 3 ||
        SetClassLongW(sink, -26, 0) != 3 || SetClassLongPtrA(root, -12, sentinel) ||
        GetClassLongPtrW(sink, -12) != sentinel || SetClassLongPtrA(root, -12, 0) != sentinel)
        ExitProcess(76);
    H first = CreateWindowExW(0, L"Static", L"First", 0x40000000, 0, 0, 8, 8, root, 40, module, NULL);
    H second = CreateWindowExW(0, L"Static", L"Second", 0x40000000, 0, 0, 8, 8, root, 41, module, NULL);
    if (!first || !second || FindWindowExW(root, 0, L"static", NULL) != second ||
        FindWindowExA(root, second, "Static", "FIRST") != first ||
        FindWindowExW(root, first, NULL, NULL) || FindWindowExW(root, sink, NULL, NULL) ||
        FindWindowExA(root, 0, "Button", NULL)) ExitProcess(74);
    if (!DestroyWindow(sink) || FindWindowExW((H)-3, 0, NULL, NULL)) ExitProcess(75);
    if (!ReleaseDC(root, dc) || !DestroyWindow(root) || GetClassNameA(root, name, 12))
        ExitProcess(68);
    ExitProcess(0);
#endif
    if (!ReleaseDC(root, dc) || !MoveWindow(root, 120, 110, 340, 170, 1))
        ExitProcess(7);
    dc = GetDC(root);
    if (!dc || !Rectangle(dc, 0, 0, 340, 170) || !ReleaseDC(root, dc))
        ExitProcess(8);
    dc = GetDC(root);
    U params[5] = {20, 0, 3, 5, 0};
    int rect[4] = {0, 0, 300, 30};
    int plain[4] = {0, 0, 300, 30};
    if (!DrawTextExW(dc, L"Sample", -1, plain, 0xc20, NULL) ||
        !DrawTextExW(dc, L"Sample", -1, rect, 0xc20, params) || params[4] != 6 ||
        rect[2] != plain[2] + 8)
        ExitProcess(9);
    int note[4] = {24, 8, 24 + plain[2], 8};
    if (DrawTextExW(dc, L"Sample Sample", -1, note, 0x110, NULL) != 2 * plain[3] ||
        note[0] != 24 || note[1] != 8 || note[2] != 24 + plain[2] || note[3] != 8 ||
        !ReleaseDC(root, dc))
        ExitProcess(10);
    ShowWindow(root, 5);
    buttons[0] = CreateWindowExW(0, L"BUTTON", L"Small", 0x5003000b, 302, 12, 16, 16, root, 42, module, NULL);
#ifdef _M_X64
    // A flat pushbutton acquires BS_OWNERDRAW after dialog creation.
    const U flat = 0x50018300, owner = flat | 0xb;
    buttons[1] = CreateWindowExW(0, L"Button", L"Custom", flat, 24, 54, 75, 12, root, 43, module, NULL);
    if (!buttons[1] || !ShowWindow(buttons[1], 0)) ExitProcess(78);
    U hidden = GetWindowLongW(buttons[1], -16);
    if (hidden != (flat & ~0x10000000u) ||
        SetWindowLongW(buttons[1], -16, hidden | 11) != hidden ||
        GetWindowLongW(buttons[1], -16) != (hidden | 11) || ShowWindow(buttons[1], 5))
        ExitProcess(79);
    if (SetWindowLongW(buttons[1], -16, owner) != owner ||
        GetWindowLongW(buttons[1], -16) != owner)
        ExitProcess(80);
#else
    buttons[1] = CreateWindowExW(0, L"Button", L"Custom", 0x5000000b, 24, 54, 75, 12, root, 43, module, NULL);
#endif
    uint16_t title[12];
    if (!buttons[0] || !buttons[1] || !MoveWindow(buttons[1], 24, 54, 280, 72, 1)
        || GetWindowTextW(buttons[0], title, 12) != 5 || title[0] != 'S')
        ExitProcess(3);
    InvalidateRect(root, NULL, 0);
    UpdateWindow(root);
    for (U i = 0; i < 500 && !clicked; i++) {
        H msg[7];
        while (PeekMessageW(msg, 0, 0, 0, 1))
            DispatchMessageW(msg);
        if (i == 4) {
            if (painted != 3) ExitProcess(4);
            print("DRAW READY\n", 11);
        }
        Sleep(25);
    }
    int bounds[4];
    if (!GetWindowRect(buttons[1], bounds) || bounds[0] != 144 || bounds[1] != 164 ||
        bounds[2] != 424 || bounds[3] != 236)
        ExitProcess(12);
    if (!ShowWindow(root, 0) || ShowWindow(root, 0) ||
        !SetWindowPos(root, 0, -42, 133, 0, 0, 5) || !GetWindowRect(root, bounds) ||
        bounds[0] != -42 || bounds[1] != 133 || bounds[2] != 298 || bounds[3] != 303)
        ExitProcess(10);
    Sleep(400);
    print("DRAW HIDDEN\n", 12);
    Sleep(1200);
    if (!SetWindowPos(root, 0, 90, 90, 0, 0, 5) || ShowWindow(root, 5) || !ShowWindow(root, 5))
        ExitProcess(11);
    Sleep(400);
    print("DRAW RESTORED\n", 14);
    Sleep(1200);
    DestroyWindow(root);
    ExitProcess(clicked == 1 ? 0 : 5);
}
