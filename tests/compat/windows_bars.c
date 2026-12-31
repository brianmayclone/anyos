// SPDX-License-Identifier: MIT
// Tool bars, status bars, rebars and extended combo boxes as programs combine
// them. Exit code 0, or the number of the line that failed. With the argument
// "show" the window stays open.
#include <stddef.h>
#include <stdint.h>
#define API(type) __declspec(dllimport) type __stdcall
typedef uintptr_t H;
typedef intptr_t I;
typedef uint32_t U;
typedef struct { H hwnd, id; int code; } Header;
typedef struct { int image, id; uint8_t state, style, pad[sizeof(H) == 8 ? 6 : 2]; H data, text; } Button;
typedef struct {
    U size, mask, style, fore, back; void *text; U room; int image; H child; U least_x, least_y, width; H bitmap; U id;
    U height, most, step, ideal; H data; U header;
} Band;
typedef struct { U mask; I index; const wchar_t *text; int room, image, selected, overlay, indent; H data; } Item;
typedef struct { Header header; int changed, selection; wchar_t text[260]; int why; } EndEdit;
typedef struct { U style; H (__stdcall *proc)(H, U, H, H); int a, b; H module, icon, cursor, brush; const wchar_t *menu, *name; } Class;
API(H) GetModuleHandleW(const wchar_t *);
API(const wchar_t *) GetCommandLineW(void);
API(__declspec(noreturn) void) ExitProcess(U);
API(uint16_t) RegisterClassW(const Class *);
API(H) CreateWindowExW(U, const wchar_t *, const wchar_t *, U, int, int, int, int, H, H, H, void *);
API(int) DestroyWindow(H);
API(H) DefWindowProcW(H, U, H, H);
API(H) SendMessageW(H, U, H, H);
API(int) GetMessageW(void *, H, U, U);
API(H) DispatchMessageW(const void *);
API(int) TranslateMessage(const void *);
API(int) GetClientRect(H, int *);
API(int) GetWindowRect(H, int *);
API(H) GetParent(H);
API(H) SetParent(H, H);
API(int) MoveWindow(H, int, int, int, int, int);
API(int) IsWindow(H);
API(int) UpdateWindow(H);
API(int) SetWindowTextW(H, const wchar_t *);
API(int) GetWindowTextW(H, wchar_t *, int);
API(int) GetWindowTextLengthW(H);
API(int) InitCommonControlsEx(const U *);
API(H) CreateStatusWindowW(int, const wchar_t *, H, U);
API(H) CreateToolbarEx(H, U, U, int, H, H, const Button *, int, int, int, int, int, U);
API(int) ImageList_GetImageCount(H);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
static int command, drawn, dropped, height_told, tip_asked, edit_why, edit_answer;
static wchar_t edit_text[40];
static H command_from, bar, combo;
static int same(const wchar_t *a, const wchar_t *b) {
    while (*a && *a == *b) ++a, ++b;
    return *a == *b;
}
static H __stdcall proc(H h, U m, H w, H l) {
    if (m == 0x111) command = (int)(w & 0xffff), command_from = l;
    if (m == 0x2b && ((const U *)l)[2] == 1) ++drawn; // the part number of WM_DRAWITEM
    if (m == 0x4e) {
        const Header *n = (const Header *)l;
        if (n->code == -831) ++height_told;
        if (n->code == -710) return ++dropped, 0;
        if (n->code == -719) ++tip_asked;
        if (n->code == -806) {
            const EndEdit *e = (const EndEdit *)l;
            for (int i = 0; i < 39; ++i) if (!(edit_text[i] = e->text[i])) break;
            return edit_why = e->why, edit_answer;
        }
    }
    if (m == 0x10 && GetCommandLineW()) ExitProcess(0);
    return DefWindowProcW(h, m, w, l);
}
static void click(H h, int x, int y) {
    SendMessageW(h, 0x201, 1, (H)(U)(y << 16 | x));
    SendMessageW(h, 0x202, 0, (H)(U)(y << 16 | x));
}

static H status_bar(H root) {
    int r[4], client[4], edges[] = {100, 200, -1}, got[3];
    wchar_t text[20];
    H h = CreateStatusWindowW(0x50000000, L"Ready", root, 11);
    CHECK(h && GetClientRect(root, client) && GetWindowRect(h, r) && r[2] - r[0] == client[2]);
    CHECK(SendMessageW(h, 0x40d, 0, (H)text) == 5 && same(text, L"Ready"));
    CHECK(SendMessageW(h, 0x404, 3, (H)edges) && SendMessageW(h, 0x406, 3, (H)got) == 3 && got[1] == 200 && got[2] == -1);
    CHECK(SendMessageW(h, 0x40b, 2, (H)L"\tmiddle\tright") && SendMessageW(h, 0x40c, 2, 0) == 13);
    CHECK(!SendMessageW(h, 0x40b, 3, (H)L"no such part"));
    CHECK(SendMessageW(h, 0x40b, 1 | 0x1000, 77) && SendMessageW(h, 0x40d, 1, 0) == 77);
    CHECK(SendMessageW(h, 0x40a, 1, (H)r) && r[2] == 200 && r[0] >= 100 && r[3] > r[1]);
    UpdateWindow(h);
    CHECK(drawn);
    CHECK(SendMessageW(h, 0x401, 0, (H)"narrow") && SendMessageW(h, 0x40d, 0, (H)text) == 6 && same(text, L"narrow"));
    SendMessageW(h, 0x409, 1, 0);
    CHECK(SendMessageW(h, 0x40e, 0, 0) && SendMessageW(h, 0x40b, 255, (H)L"one text") && SendMessageW(h, 0x409, 0, 0));
    return h;
}

static void tool_bar(H root) {
    static const Button standard[] = {{0, 101, 4, 0, {0}, 0, -1}, {0, 0, 4, 1, {0}, 0, 0}, {7, 102, 4, 0, {0}, 5, (H)L"Open"},
                                      {8, 103, 0, 0, {0}, 0, (H)L"Save"}};
    static const Button group[] = {{-2, 201, 5, 6, {0}, 0, -1}, {-2, 202, 4, 6, {0}, 0, -1}, {-2, 203, 4, 8, {0}, 0, -1}};
    int r[4], size[2], narrow;
    Button got;
    wchar_t text[20];
    // Pictures of the common controls. The texts lie below them.
    bar = CreateToolbarEx(root, 0x50000000 | 0x800 | 0x100, 21, 15, (H)-1, 0, standard, 4, 0, 0, 0, 0, sizeof(Button));
    CHECK(bar && ImageList_GetImageCount(SendMessageW(bar, 0x431, 0, 0)) == 15);
    CHECK(SendMessageW(bar, 0x418, 0, 0) == 4 && SendMessageW(bar, 0x419, 102, 0) == 2 && SendMessageW(bar, 0x417, 2, (H)&got) && got.data == 5);
    CHECK(SendMessageW(bar, 0x44b, 102, (H)text) == 4 && same(text, L"Open"));
    CHECK(SendMessageW(bar, 0x41d, 2, (H)r) && r[3] - r[1] > 24);
    narrow = r[3] - r[1];
    click(bar, r[0] + 5, 5);
    CHECK(command == 102 && command_from == bar);
    command = 0;
    CHECK(SendMessageW(bar, 0x41d, 3, (H)r));
    click(bar, r[0] + 5, 5);
    CHECK(!command && !SendMessageW(bar, 0x409, 103, 0) && SendMessageW(bar, 0x401, 103, 1) && SendMessageW(bar, 0x409, 103, 0));
    // Beside the pictures the rows need less height.
    SendMessageW(bar, 0x438, 0, SendMessageW(bar, 0x439, 0, 0) | 0x1000);
    CHECK(SendMessageW(bar, 0x41d, 2, (H)r) && r[3] - r[1] < narrow);
    SendMessageW(bar, 0x200, 0, (H)(U)(5 << 16 | (r[0] + 5)));
    CHECK(SendMessageW(bar, 0x447, 0, 0) == 2 && tip_asked);
    CHECK(SendMessageW(bar, 0x404, 102, 1) && !SendMessageW(bar, 0x41d, 2, (H)r) && SendMessageW(bar, 0x404, 102, 0));
    CHECK(DestroyWindow(bar));

    bar = CreateWindowExW(0, L"ToolbarWindow32", 0, 0x50000200, 0, 0, 100, 30, root, 22, 0, 0);
    CHECK(bar && SendMessageW(bar, 0x41e, sizeof(Button), 0) && SendMessageW(bar, 0x444, 3, (H)group));
    CHECK(SendMessageW(bar, 0x40a, 201, 0) && SendMessageW(bar, 0x41d, 1, (H)r));
    click(bar, r[0] + 5, 5);
    CHECK(command == 202 && SendMessageW(bar, 0x40a, 202, 0) && !SendMessageW(bar, 0x40a, 201, 0));
    command = 0;
    CHECK(SendMessageW(bar, 0x41d, 2, (H)r));
    click(bar, r[0] + 5, 5);
    CHECK(dropped == 1 && !command); // the menu of the button, no command
    SendMessageW(bar, 0x454, 1, 1);  // an arrow of its own beside the button
    click(bar, r[0] + 5, 5);
    CHECK(dropped == 1 && command == 203 && SendMessageW(bar, 0x41d, 2, (H)r));
    click(bar, r[2] - 4, 5);
    CHECK(dropped == 2 && SendMessageW(bar, 0x453, 0, (H)size) && size[0] == r[2]);
    CHECK(SendMessageW(bar, 0x416, 0, 0) && SendMessageW(bar, 0x418, 0, 0) == 2 && !SendMessageW(bar, 0x416, 2, 0));
    CHECK(DestroyWindow(bar));
}

static H address_bar(H root) {
    static const Button up = {8, 301, 4, 0, {0}, 0, -1};
    const U info[4] = {sizeof(H) == 8 ? 16 : 12};
    int size[2], r[4], outer[4];
    wchar_t text[40];
    H rebar = CreateWindowExW(0x80, L"ReBarWindow32", 0, 0x56800000 | 0x600 | 0x49, 0, 0, 0, 0, root, 0, 0, 0);
    bar = CreateToolbarEx(root, 0x50000000 | 0x944, 31, 11, (H)-1, 4, &up, 1, 0, 0, 0, 0, sizeof(Button));
    combo = CreateWindowExW(0, L"ComboBoxEx32", 0, 0x50800042, 0, 0, 100, 620, bar, 32, 0, 0);
    CHECK(rebar && bar && combo && SendMessageW(rebar, 0x404, 0, (H)info));
    CHECK(GetWindowRect(combo, r) && r[3] - r[1] > 10 && r[3] - r[1] < 60); // closed, not 620
    CHECK(SendMessageW(bar, 0x453, 0, (H)size) && size[0] > 15 && size[1] > 15);
    Band band = {.size = sizeof band, .mask = 0x71, .style = 0x100, .child = bar, .least_x = size[0], .least_y = size[1], .height = size[1], .width = size[0]};
    CHECK(SendMessageW(rebar, 0x40a, (H)-1, (H)&band) && height_told);
    band.child = combo, band.least_x = 30, band.least_y = r[3] - r[1], band.width = 1000;
    CHECK(SendMessageW(rebar, 0x40a, (H)-1, (H)&band) && SendMessageW(rebar, 0x40c, 0, 0) == 2);
    CHECK(GetParent(bar) == rebar && GetParent(combo) == rebar);
    CHECK(MoveWindow(rebar, 0, 60, 400, 0, 1) && GetWindowRect(rebar, outer) && outer[2] - outer[0] == 400);
    CHECK(outer[3] - outer[1] >= size[1] && SendMessageW(rebar, 0x40d, 0, 0) == 1);
    CHECK(GetWindowRect(combo, r) && r[2] <= outer[2] && r[2] > outer[2] - 12 && r[0] >= outer[0] + size[0] && r[1] >= outer[1] && r[3] <= outer[3]);

    Item item = {.mask = 0x33, .index = 0, .text = L"C:\\", .image = 3, .indent = 1, .data = 42};
    CHECK(!SendMessageW(combo, 0x40b, 0, (H)&item));
    item.index = -1, item.text = L"D:\\", item.data = 43;
    CHECK(SendMessageW(combo, 0x40b, 0, (H)&item) == 1 && SendMessageW(combo, 0x146, 0, 0) == 2);
    Item got = {.mask = 0x33, .index = 1, .text = text, .room = 40};
    CHECK(SendMessageW(combo, 0x40d, 0, (H)&got) && same(text, L"D:\\") && got.data == 43 && got.image == 3 && got.indent == 1);
    CHECK(SendMessageW(combo, 0x14e, 1, 0) == 1 && SendMessageW(combo, 0x147, 0, 0) == 1);
    item.mask = 1, item.text = L"C:\\Users";
    CHECK(SendMessageW(combo, 0x40c, 0, (H)&item) && SendMessageW(combo, 0x0d, 40, (H)text) == 8 && same(text, L"C:\\Users"));
    // The window functions reach the field as well.
    CHECK(SetWindowTextW(combo, L"D:\\Work") && GetWindowTextLengthW(combo) == 7);
    CHECK(GetWindowTextW(combo, text, 40) == 7 && same(text, L"D:\\Work"));
    // Enter and Escape in the field are told with its text, the caller may keep them.
    const H field = SendMessageW(combo, 0x407, 0, 0);
    edit_answer = 1;
    CHECK(!SendMessageW(field, 0x100, 13, 0) && edit_why == 2 && same(edit_text, L"D:\\Work"));
    SendMessageW(field, 0x100, 27, 0);
    CHECK(edit_why == 3);
    SendMessageW(field, 0x100, 'A', 0);
    CHECK(edit_why == 3);
    CHECK(SendMessageW(combo, 0x407, 0, 0) && SendMessageW(combo, 0x144, 0, 0) == 1 && SendMessageW(combo, 0x150, 0, 0) == 43);
    // A band of fixed size fills its row as well when no other one can.
    const Band whole = {.size = sizeof whole, .mask = 1};
    for (int fixed = 1; fixed >= 0; --fixed) {
        band = whole, band.style = 0x100 | (fixed ? 2 : 0);
        CHECK(SendMessageW(rebar, 0x40b, 0, (H)&band) && SendMessageW(rebar, 0x40b, 1, (H)&band));
        CHECK(SendMessageW(rebar, 0x409, 1, (H)r) && r[2] >= 380 && GetWindowRect(combo, r) && r[2] > outer[2] - 12);
    }
    // The bands have ids, change places and go away.
    band = (Band){.size = sizeof band, .mask = 0x100, .id = 9};
    CHECK(SendMessageW(rebar, 0x40b, 1, (H)&band) && SendMessageW(rebar, 0x410, 9, 0) == 1 && SendMessageW(rebar, 0x427, 1, 0));
    CHECK(!SendMessageW(rebar, 0x410, 9, 0) && SendMessageW(rebar, 0x427, 0, 1) && SendMessageW(rebar, 0x410, 8, 0) == (H)-1);
    CHECK(SendMessageW(rebar, 0x409, 1, (H)r) && r[0] >= size[0]);
    command = 0;
    click(bar, 5, 5);
    CHECK(command == 301 && command_from == bar); // through the rebar
    return rebar;
}

void mainCRTStartup(void) {
    const U classes[] = {8, 4 | 0x200 | 0x400};
    const H module = GetModuleHandleW(0);
    const Class c = {.proc = proc, .module = module, .brush = 16, .name = L"bars"};
    int stays = 0;
    for (const wchar_t *p = GetCommandLineW(); *p; ++p) stays |= p[0] == ' ' && p[1] == 's' && p[2] == 'h' && p[3] == 'o';
    CHECK(InitCommonControlsEx(classes) && RegisterClassW(&c));
    H root = CreateWindowExW(0, L"bars", L"Bars", 0x10cf0000, 100, 100, 500, 300, 0, 0, module, 0);
    CHECK(root);
    H status = status_bar(root);
    tool_bar(root);
    H rebar = address_bar(root);
    if (stays) {
        H message[8];
        H tools = CreateToolbarEx(root, 0x50000000 | 0x1900, 51, 15, (H)-1, 0, 0, 0, 0, 0, 0, 0, sizeof(Button));
        for (int i = 0; i < 15; ++i) {
            const Button b = {i, 400 + i, i == 4 ? 0 : i == 6 ? 5 : 4, i == 7 ? 8 : 0, {0}, 0, i == 7 ? (H)L"Open" : (H)-1};
            SendMessageW(tools, 0x444, 1, (H)&b);
        }
        SendMessageW(tools, 0x454, 1, 1);
        while (GetMessageW(message, 0, 0, 0) > 0) TranslateMessage(message), DispatchMessageW(message);
    }
    CHECK(DestroyWindow(rebar));
    CHECK(!IsWindow(bar));
    CHECK(!IsWindow(combo));
    CHECK(DestroyWindow(status) && DestroyWindow(root));
    ExitProcess(0);
}
