// SPDX-License-Identifier: MIT
// SysListView32 and SysHeader32: columns, texts that the program supplies,
// states, sorting, virtual lists, activation and what a program may still ask
// while the list goes away. The exit code is the line of the first failure.
#include <stddef.h>
#include <stdint.h>
typedef uintptr_t U;
#ifdef _M_IX86
#define CALL __stdcall
#else
#define CALL
#endif
#define IMPORT __declspec(dllimport)
IMPORT __declspec(noreturn) void CALL ExitProcess(unsigned);
IMPORT unsigned CALL GetDpiForWindow(U);
IMPORT int CALL SetProcessDPIAware(void);
IMPORT U CALL CreateFontW(int, int, int, int, int, unsigned, unsigned, unsigned, unsigned, unsigned, unsigned, unsigned, unsigned, const uint16_t *);
IMPORT int CALL DeleteObject(U);
IMPORT int CALL InitCommonControlsEx(const unsigned *);
IMPORT U CALL CreateWindowExW(unsigned, const uint16_t *, const uint16_t *, unsigned, int, int, int, int, U, U, U, void *);
IMPORT int CALL DestroyWindow(U);
IMPORT U CALL SendMessageW(U, unsigned, U, U);
IMPORT U CALL SendMessageA(U, unsigned, U, U);
IMPORT U CALL DefWindowProcW(U, unsigned, U, U);
IMPORT uint16_t CALL RegisterClassW(const void *);
IMPORT int CALL GetClassNameW(U, uint16_t *, int);
IMPORT int CALL GetClassInfoW(U, const uint16_t *, void *);
IMPORT int CALL PeekMessageW(void *, U, unsigned, unsigned, unsigned);
IMPORT int CALL TranslateMessage(const void *);
IMPORT U CALL DispatchMessageW(const void *);
IMPORT void CALL Sleep(unsigned);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
#define TEXT(x) ((U)(x))
#define CALLBACK ((void *)(intptr_t)-1)

typedef struct { unsigned style; U proc; int extra, window_extra; U module, icon, cursor, brush; const uint16_t *menu, *name; } Class;
typedef struct { U hwnd, id; int code; } Notice;
typedef struct {
    unsigned mask; int index, sub; unsigned state, state_mask; void *text; int capacity, image; U data; int indent, group;
    unsigned columns; void *ids, *formats; int group_index;
} Item;
typedef struct { unsigned mask; int format, width; void *text; int capacity, sub, image, order; } Column;
typedef struct { unsigned mask; int width; void *text; U bitmap; int capacity, format; U data; int image, order; unsigned type; void *filter; unsigned state; } Title;
typedef struct { Notice header; int item, sub; unsigned state, old, changed; int x, y; U data; } Change;
typedef struct { int x, y; unsigned flags; int item, sub, group; } Hit;

static U list, header;
static int asked, activated, clicked, inserted, deleted, all_deleted, changes, selected_on, last_deleted, closing, lost;
static unsigned refuse;

static int same(const uint16_t *a, const uint16_t *b) {
    while (*a && *a == *b) ++a, ++b;
    return *a == *b;
}
static U CALL window(U h, unsigned m, U w, U l) {
    if (m != 0x4e) return DefWindowProcW(h, m, w, l);
    const Notice *n = (const Notice *)l;
    const Change *c = (const Change *)l;
    if (n->hwnd != list && list) return 0;
    switch (n->code) {
    case -177: { // LVN_GETDISPINFOW
        Item *item = &((struct { Notice header; Item item; } *)l)->item;
        ++asked;
        if (item->mask & 1) {
            uint16_t *to = item->text;
            to[0] = 'v', to[1] = '0' + item->index % 10, to[2] = 'a' + item->sub, to[3] = 0;
        }
        return 0;
    }
    case -100: return refuse && c->state & refuse && !(c->old & refuse);
    case -101:
        ++changes;
        if (c->state & 2 && !(c->old & 2)) selected_on = c->item;
        if (closing) { // the item must still be there with its value
            Item item = {.mask = 4, .index = c->item};
            if (!SendMessageW(list, 0x104b, 0, (U)&item) || item.data != 100u + c->item) lost = 1;
        }
        return 0;
    case -102: ++inserted; return 0;
    case -103: {
        ++deleted, last_deleted = (int)c->data;
        Item item = {.mask = 4, .index = c->item};
        if (!SendMessageW(list, 0x104b, 0, (U)&item) || item.data != c->data) lost = 1;
        return 0;
    }
    case -104: ++all_deleted; return 0;
    case -108: clicked = c->sub; return 0;
    case -114: activated = c->item; return 0;
    }
    return 0;
}
static int CALL by_value(U a, U b, U down) { return down ? (int)b - (int)a : (int)a - (int)b; }
static int CALL by_index(U a, U b, U h) {
    uint16_t x[16], y[16];
    Item p = {.text = x, .capacity = 16}, q = {.text = y, .capacity = 16};
    SendMessageW(h, 0x1073, a, (U)&p), SendMessageW(h, 0x1073, b, (U)&q);
    return x[0] - y[0];
}
static int next(int from, unsigned flags) { return (int)SendMessageW(list, 0x100c, (U)(intptr_t)from, flags); }
static unsigned state(int i, unsigned mask) { return (unsigned)SendMessageW(list, 0x102c, i, mask); }
static void set(int i, unsigned now, unsigned mask) {
    Item item = {.state = now, .state_mask = mask};
    SendMessageW(list, 0x102b, (U)(intptr_t)i, (U)&item);
}
static const uint16_t *text(int i, int sub) {
    static uint16_t out[32];
    Item item = {.sub = sub, .text = out, .capacity = 32};
    out[0] = 0;
    SendMessageW(list, 0x1073, i, (U)&item);
    return out;
}
static int insert(int at, const void *label, U data) {
    Item item = {.mask = 5, .index = at, .text = (void *)label, .data = data};
    return (int)SendMessageW(list, 0x104d, 0, (U)&item);
}
static int column(int at, const uint16_t *label, int width) {
    Column c = {.mask = 15, .width = width, .text = (void *)label, .sub = at};
    return (int)SendMessageW(list, 0x1061, at, (U)&c);
}
static void click(U h, int x, int y, int twice) {
    const U at = (U)(x | y << 16);
    SendMessageW(h, 0x201, 1, at), SendMessageW(h, 0x202, 0, at);
    if (twice) SendMessageW(h, 0x203, 1, at), SendMessageW(h, 0x202, 0, at);
}
static void run(void) {
    U message[8];
    for (int i = 0; i < 20; ++i, Sleep(10))
        while (PeekMessageW(message, 0, 0, 0, 1)) TranslateMessage(message), DispatchMessageW(message);
}

// App-provided fonts and dimensions arrive in device pixels. Compare the
// default on a scaled desktop with a font already created at the window DPI.
static void check_scale(U owner) {
    const unsigned dpi = GetDpiForWindow(list);
    CHECK(dpi >= 96 && dpi == GetDpiForWindow(owner) && dpi == GetDpiForWindow(header));
    int row[4] = {0}, bounds[4] = {0, 0, 400, 300};
    struct { U hwnd, after; int x, y, width, height; unsigned flags; } position;
    struct { int *rect; void *place; } layout = {bounds, &position};
    CHECK(SendMessageW(header, 0x1205, 0, (U)&layout));
    CHECK(SendMessageW(list, 0x100e, 0, (U)row));
    CHECK(row[1] == position.height && row[1] == bounds[1]);
    const int line = row[3] - row[1] - (int)((3 * dpi + 48) / 96);
    CHECK(line > 0 && row[1] == line + (int)((8 * dpi + 48) / 96));
    if (dpi > 96) {
        const U width = SendMessageW(list, 0x1057, 0, TEXT(L"Filename"));
        U font = CreateFontW(-(int)((13 * dpi + 48) / 96), 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, L"Segoe UI");
        CHECK(font && width);
        SendMessageW(list, 0x30, font, 0);
        CHECK(SendMessageW(header, 0x31, 0, 0) == font && SendMessageW(list, 0x1057, 0, TEXT(L"Filename")) == width);
        SendMessageW(list, 0x30, 0, 0);
        CHECK(DeleteObject(font) && SendMessageW(list, 0x1057, 0, TEXT(L"Filename")) == width);
    }
    U bar = CreateWindowExW(0, L"ToolbarWindow32", NULL, 0x40000000, 0, 0, 400, 50, owner, 10, 0, NULL);
    CHECK(bar && GetDpiForWindow(bar) == dpi);
    const U padding = ((7 * dpi + 48) / 96) | (((6 * dpi + 48) / 96) << 16);
    CHECK(SendMessageW(bar, 0x456, 0, 0) == padding);
    CHECK(SendMessageW(bar, 0x457, 0, 0x50009) == padding && SendMessageW(bar, 0x456, 0, 0) == 0x50009);
    CHECK(SendMessageW(bar, 0x41f, 0, 0x280032) && SendMessageW(bar, 0x43a, 0, 0) == 0x280032);
    CHECK(DestroyWindow(bar));
}

void start(void) {
    CHECK(SetProcessDPIAware());
    const unsigned classes[] = {8, 1 | 4};
    CHECK(InitCommonControlsEx(classes));
    Class c = {.proc = (U)window, .name = L"ListOwner"};
    CHECK(RegisterClassW(&c));
    CHECK(GetClassInfoW(0, L"SysListView32", &c) && c.proc);
    const U owner = CreateWindowExW(0, L"ListOwner", L"List", 0x10cf0000, 100, 100, 500, 400, 0, 0, 0, NULL);
    CHECK(owner);
    list = CreateWindowExW(0, L"syslistview32", NULL, 0x5000000d, 0, 0, 400, 300, owner, 7, 0, NULL); // report, one selection
    CHECK(list);
    uint16_t name[32];
    CHECK(GetClassNameW(list, name, 32) == 13 && same(name, L"SysListView32"));

    // A report control can ask its header how many columns to remove
    // before inserting the first one.
    const U empty_header = SendMessageW(list, 0x101f, 0, 0);
    CHECK(empty_header && SendMessageW(empty_header, 0x1200, 0, 0) == 0);
    CHECK(SendMessageW(list, 0x101f, 0, 0) == empty_header);

    // Columns
    CHECK(column(0, L"Name", 150) == 0 && column(1, L"Size", 80) == 1 && column(2, L"Date", 90) == 2);
    header = SendMessageW(list, 0x101f, 0, 0);
    CHECK(header == empty_header && SendMessageW(header, 0x1200, 0, 0) == 3);
    CHECK(GetClassNameW(header, name, 32) == 11 && same(name, L"SysHeader32"));
    Column got = {.mask = 7, .text = name, .capacity = 32};
    CHECK(SendMessageW(list, 0x105f, 1, (U)&got) && got.width == 80 && same(name, L"Size"));
    CHECK(SendMessageW(list, 0x101e, 1, 95) && SendMessageW(list, 0x101d, 1, 0) == 95);
    Title title = {.mask = 1};
    CHECK(SendMessageW(header, 0x120b, 1, (U)&title) && title.width == 95);
    int order[] = {2, 0, 1}, back[3] = {0};
    CHECK(SendMessageW(list, 0x103a, 3, (U)order) && SendMessageW(list, 0x103b, 3, (U)back));
    CHECK(back[0] == 2 && back[1] == 0 && back[2] == 1);
    int part[4] = {0};
    CHECK(SendMessageW(header, 0x1207, 0, (U)part) && part[0] == 90 && part[2] == 240);
    int plain[] = {0, 1, 2};
    CHECK(SendMessageW(list, 0x103a, 3, (U)plain));

    // Items and texts
    CHECK(insert(0, L"cherry", 100) == 0 && insert(99, L"apple", 101) == 1 && insert(2, CALLBACK, 102) == 2);
    CHECK(inserted == 3 && SendMessageW(list, 0x1004, 0, 0) == 3);
    check_scale(owner);
    Item size = {.sub = 1, .text = L"42"};
    CHECK(SendMessageW(list, 0x1074, 1, (U)&size));
    CHECK(same(text(1, 1), L"42") && same(text(1, 0), L"apple") && !asked);
    CHECK(same(text(0, 1), L"v0b") && asked == 1); // never set
    CHECK(same(text(2, 0), L"v2a") && asked == 2);
    char bytes[16] = {0};
    Item ansi = {.text = bytes, .capacity = 4};
    CHECK(SendMessageA(list, 0x102d, 1, (U)&ansi) == 3 && bytes[0] == 'a' && bytes[2] == 'p' && !bytes[3]);
    Item item = {.mask = 4, .index = 2};
    CHECK(SendMessageW(list, 0x104b, 0, (U)&item) && item.data == 102);
    item.index = 3;
    CHECK(!SendMessageW(list, 0x104b, 0, (U)&item));
    struct { unsigned flags; const void *text; U data; int x, y; unsigned key; } find = {.flags = 1, .data = 101};
    CHECK(SendMessageW(list, 0x1053, (U)-1, (U)&find) == 1);
    find.flags = 8, find.text = L"CHE";
    CHECK(SendMessageW(list, 0x1053, (U)-1, (U)&find) == 0);

    // Selection and focus
    set(1, 3, 3);
    CHECK(state(1, 3) == 3 && selected_on == 1 && next(-1, 2) == 1 && next(-1, 1) == 1 && next(1, 2) == -1);
    set(2, 2, 2);
    CHECK(state(1, 3) == 1 && state(2, 3) == 2 && SendMessageW(list, 0x1032, 0, 0) == 1);
    refuse = 2;
    set(0, 2, 2);
    CHECK(!state(0, 2));
    refuse = 0;
    set(2, 2, 2);

    // Sorting takes the states along
    CHECK(SendMessageW(list, 0x1030, 1, (U)by_value));
    item = (Item){.mask = 4};
    CHECK(SendMessageW(list, 0x104b, 0, (U)&item) && item.data == 102 && state(0, 2) == 2);
    CHECK(SendMessageW(list, 0x1051, list, (U)by_index) && same(text(0, 0), L"apple") && same(text(1, 0), L"cherry"));
    CHECK(state(0, 1) == 1 && state(2, 2) == 2 && same(text(0, 1), L"42"));

    // Pointer and keyboard
    CHECK(SendMessageW(list, 0x100e, 1, (U)(part[0] = 2, part)) && part[1] > 10 && part[3] > part[1]);
    Hit hit = {.x = part[0] + 6, .y = (part[1] + part[3]) / 2};
    CHECK(SendMessageW(list, 0x1012, 0, (U)&hit) == 1 && hit.flags == 4);
    Hit cell = {.x = 170, .y = hit.y};
    CHECK(SendMessageW(list, 0x1012, 0, (U)&cell) == (U)-1 && SendMessageW(list, 0x1039, 0, (U)&cell) == 1 && cell.sub == 1);
    CHECK(SendMessageW(list, 0x1036, 0x20, 0x20) == 0 && SendMessageW(list, 0x1012, 0, (U)&cell) == 1);
    activated = -1;
    click(list, hit.x, hit.y, 0);
    CHECK(state(1, 3) == 3 && !state(2, 2) && activated == -1);
    click(list, hit.x, hit.y, 1);
    CHECK(activated == 1);
    SendMessageW(list, 0x100, 40, 0);
    CHECK(state(2, 3) == 3 && !state(1, 3));
    SendMessageW(list, 0x100, 13, 0);
    CHECK(activated == 2);
    clicked = -1;
    click(header, 200, 5, 0);
    CHECK(clicked == 1);
    SendMessageW(header, 0x201, 1, 148 | 5 << 16), SendMessageW(header, 0x200, 1, 168 | 5 << 16), SendMessageW(header, 0x202, 0, 168 | 5 << 16);
    CHECK(SendMessageW(list, 0x101d, 0, 0) == 170 && clicked == 1);

    // Check boxes
    CHECK(SendMessageW(list, 0x1036, 4, 4) == 0x20 && state(0, 0xf000) == 0x1000);
    set(0, 0x2000, 0xf000);
    CHECK(state(0, 0xf000) == 0x2000);

    // Removal
    CHECK(SendMessageW(list, 0x1008, 1, 0) && deleted == 1 && last_deleted == 100 && !lost);
    CHECK(SendMessageW(list, 0x1004, 0, 0) == 2 && state(1, 3) == 3);
    CHECK(SendMessageW(list, 0x1009, 0, 0) && all_deleted == 1 && deleted == 3 && !lost && next(-1, 0) == -1);
    CHECK(SendMessageW(list, 0x101c, 0, 0) && SendMessageW(header, 0x1200, 0, 0) == 2 && SendMessageW(list, 0x101d, 0, 0) == 95);
    for (int i = 0; i < 40; ++i) CHECK(insert(i, L"row", 100 + i) == i);
    CHECK(SendMessageW(list, 0x1013, 39, 0) && SendMessageW(list, 0x1027, 0, 0) > 10 && SendMessageW(list, 0x1028, 0, 0) > 5);
    run();
    closing = 1;
    set(39, 3, 3);
    deleted = 0;
    CHECK(DestroyWindow(list) && deleted == 40 && !lost);
    closing = 0;

    // An empty icon view needs no header until it switches to report view.
    list = CreateWindowExW(0, L"SysListView32", NULL, 0x50000000, 0, 0, 400, 300, owner, 9, 0, NULL);
    CHECK(list && !SendMessageW(list, 0x101f, 0, 0));
    // The default image is 32 physical pixels. Only its gap scales.
    CHECK(insert(0, L"Icon", 100) == 0);
    int icon[4] = {1}, label[4] = {2};
    CHECK(SendMessageW(list, 0x100e, 0, (U)icon));
    CHECK(SendMessageW(list, 0x100e, 0, (U)label));
    const int boundary = 32 + (int)((5 * GetDpiForWindow(list) + 48) / 96);
    CHECK(icon[3] == boundary && label[1] == boundary);
    Hit edge = {.x = (label[0] + label[2]) / 2, .y = boundary - 1};
    CHECK(SendMessageW(list, 0x1012, 0, (U)&edge) == 0 && edge.flags == 2);
    edge.y = boundary;
    CHECK(SendMessageW(list, 0x1012, 0, (U)&edge) == 0 && edge.flags == 4);
    SendMessageW(list, 0x108e, 1, 0);
    header = SendMessageW(list, 0x101f, 0, 0);
    CHECK(header && SendMessageW(header, 0x1200, 0, 0) == 0);
    CHECK(DestroyWindow(list));

    // The program keeps the items of a virtual list
    list = 0, asked = 0;
    list = CreateWindowExW(0, L"SysListView32", NULL, 0x50001001, 0, 0, 400, 300, owner, 8, 0, NULL);
    CHECK(list && column(0, L"Name", 150) == 0 && column(1, L"Size", 80) == 1);
    CHECK(SendMessageW(list, 0x102f, 100000, 0) && SendMessageW(list, 0x1004, 0, 0) == 100000 && insert(0, L"no", 0) == -1);
    // Item text comes from the owner on demand.
    CHECK(same(text(77777, 1), L"v7b"));
    set(-1, 2, 2);
    CHECK(SendMessageW(list, 0x1032, 0, 0) == 100000 && next(500, 2) == 501);
    asked = 0;
    run();
    CHECK(asked > 10 && asked < 2000); // only what is visible
    CHECK(DestroyWindow(owner));
    ExitProcess(0);
}
