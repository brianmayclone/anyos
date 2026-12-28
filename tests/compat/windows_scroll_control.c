// SPDX-License-Identifier: MIT
// A scroll bar that is a window of its own: created by name and by number, with
// its messages, what it tells the parent, and a class derived from it.
#include <stddef.h>
#include <stdint.h>
typedef uint16_t u16; typedef uint32_t u32; typedef uintptr_t H;
#define API __declspec(dllimport)
typedef struct { u32 size, mask; int min, max; u32 page; int pos, track; } Info;
typedef struct { u32 size, style; H proc; int class_extra, window_extra; H instance, icon, cursor, brush, menu, name, small; } Class;
API __declspec(noreturn) void __stdcall ExitProcess(u32);
API H __stdcall GetModuleHandleW(const u16 *);
API u16 __stdcall RegisterClassExW(const Class *);
API int __stdcall GetClassInfoExW(H, const u16 *, Class *);
API H __stdcall CreateWindowExW(u32, const u16 *, const u16 *, u32, int, int, int, int, H, H, H, void *);
API H __stdcall CreateWindowExA(u32, const char *, const char *, u32, int, int, int, int, H, H, H, void *);
API H __stdcall DefWindowProcW(H, u32, H, H);
API H __stdcall CallWindowProcW(H, H, u32, H, H);
API H __stdcall SendMessageW(H, u32, H, H);
API int __stdcall DestroyWindow(H);
API int __stdcall IsWindow(H);
API int __stdcall GetClassNameW(H, u16 *, int);
API int __stdcall SetScrollInfo(H, u32, const Info *, int);
API int __stdcall GetScrollInfo(H, u32, Info *);
API int __stdcall GetScrollPos(H, u32);
API H __stdcall GetCapture(void);
API int __stdcall GetSystemMetrics(int);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
static int codes[32], positions[32], heard, tracked, end_it;
static H speaker;
static H __stdcall parent_proc(H h, u32 m, H w, H l) {
    if (m == 0x114 || m == 0x115) {
        if (heard < 32) codes[heard] = (int)(w & 0xffff) | (m == 0x115 ? 0x100 : 0), positions[heard++] = (int)(w >> 16 & 0xffff);
        speaker = l;
        Info i = {.size = sizeof i, .mask = 16};
        if ((w & 0xffff) == 5 && GetScrollInfo(l, 2, &i)) tracked = i.track;
        if (end_it) DestroyWindow(l);
        return 0;
    }
    return DefWindowProcW(h, m, w, l);
}
static H original;
static int seen;
static H __stdcall own_proc(H h, u32 m, H w, H l) { ++seen; return CallWindowProcW(original, h, m, w, l); }
static H at(int x, int y) { return (H)(u32)((x & 0xffff) | y << 16); }

void start(void) {
    const H module = GetModuleHandleW(NULL);
    Class c = {.size = sizeof c, .proc = (H)parent_proc, .instance = module, .name = (H)L"Holder"};
    CHECK(RegisterClassExW(&c));
    const H top = CreateWindowExW(0, L"Holder", L"Bars", 0x10cf0000, 50, 50, 500, 400, 0, 0, module, NULL);
    CHECK(top);
    const H down = CreateWindowExW(0, L"SCROLLBAR", NULL, 0x50000001, 10, 10, 20, 240, top, 7, module, NULL);
    CHECK(down);
    u16 name[32];
    CHECK(GetClassNameW(down, name, 32) == 9 && name[0] == 'S' && name[6] == 'B');
    const H across = CreateWindowExW(0, (const u16 *)(H)0x84, NULL, 0x50000000, 50, 300, 300, 20, top, 8, module, NULL);
    CHECK(across && CreateWindowExA(0, "ScrollBar", NULL, 0x50000000, 50, 330, 300, 20, top, 9, module, NULL));

    Info i = {.size = sizeof i, .mask = 7, .max = 99, .page = 10, .pos = 20};
    CHECK(SetScrollInfo(down, 2, &i, 1) == 20 && GetScrollPos(down, 2) == 20);
    CHECK(SendMessageW(down, 0xe1, 0, 0) == 20 && SendMessageW(down, 0xe0, 30, 1) == 20 && GetScrollPos(down, 2) == 30);
    CHECK(SendMessageW(across, 0xe2, 5, 50) == 0);
    int low = 0, high = 0;
    SendMessageW(across, 0xe3, (H)&low, (H)&high);
    CHECK(low == 5 && high == 50);
    i = (Info){.size = sizeof i, .mask = 7};
    CHECK(SendMessageW(down, 0xea, 0, (H)&i) && i.max == 99 && i.page == 10 && i.pos == 30);

    // The arrow at the end, then above the thumb. The bar itself stays.
    const int arrow = GetSystemMetrics(20);
    SendMessageW(down, 0x201, 1, at(10, 239)), SendMessageW(down, 0x202, 0, at(10, 239));
    CHECK(heard == 2 && codes[0] == 0x101 && codes[1] == 0x108 && speaker == down && GetScrollPos(down, 2) == 30);
    heard = 0;
    SendMessageW(down, 0x201, 1, at(10, arrow + 2)), SendMessageW(down, 0x202, 0, at(10, arrow + 2));
    CHECK(heard == 2 && codes[0] == 0x102 && codes[1] == 0x108);

    // Dragging the thumb to the end of its way.
    heard = 0;
    const int thumb = arrow + (240 - 2 * arrow) * 30 / 100 + 6;
    SendMessageW(down, 0x201, 1, at(10, thumb));
    CHECK(GetCapture() == down);
    SendMessageW(down, 0x200, 1, at(10, 400));
    CHECK(heard == 2 && codes[1] == 0x105 && positions[1] == 90 && tracked == 90 && GetScrollPos(down, 2) == 30);
    SendMessageW(down, 0x202, 0, at(10, 400));
    CHECK(heard == 4 && codes[2] == 0x104 && positions[2] == 90 && codes[3] == 0x108 && !GetCapture());
    i = (Info){.size = sizeof i, .mask = 16};
    CHECK(GetScrollInfo(down, 2, &i) && i.track == 30);

    // Keys: only those along the bar.
    heard = 0;
    SendMessageW(across, 0x100, 0x27, 0), SendMessageW(across, 0x100, 0x28, 0);
    CHECK(heard == 2 && codes[0] == 1 && codes[1] == 8);

    // A class of the program with the procedure of the control in front.
    Class own = {.size = sizeof own};
    CHECK(GetClassInfoExW(0, L"SCROLLBAR", &own) && own.proc);
    original = own.proc, own.proc = (H)own_proc, own.name = (H)L"MyBar", own.instance = module, own.size = sizeof own;
    CHECK(RegisterClassExW(&own));
    const H mine = CreateWindowExW(0, L"MyBar", NULL, 0x50000001, 400, 10, 20, 240, top, 10, module, NULL);
    CHECK(mine && seen);
    SendMessageW(mine, 0xe2, 0, 40);
    SendMessageW(mine, 0xe0, 9, 0);
    CHECK(SendMessageW(mine, 0xe1, 0, 0) == 9);

    // The parent may end the control while it hears from it.
    end_it = 1;
    SendMessageW(down, 0x201, 1, at(10, 239));
    CHECK(!IsWindow(down));
    end_it = 0;
    DestroyWindow(top);
    ExitProcess(0);
}
