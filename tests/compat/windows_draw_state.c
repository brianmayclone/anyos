// SPDX-License-Identifier: MIT
// DrawState paints a text, an icon, a bitmap and what the program paints itself.
// LdrUnloadDll and the other loader services of ntdll are there and work.
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
typedef uintptr_t H;
#define API __declspec(dllimport)
typedef struct { U size; int width, height; W planes, bits; U rest[6]; } Header;
typedef struct { W bytes, room; void *text; } Name;
typedef struct { int icon; U x, y; H mask, color; } IconParts;
API __declspec(noreturn) void __stdcall ExitProcess(U);
API H __stdcall GetModuleHandleA(const char *);
API void *__stdcall GetProcAddress(H, const char *);
API U __stdcall GetLastError(void);
API H __stdcall CreateCompatibleDC(H);
API H __stdcall CreateDIBSection(H, const void *, U, void **, H, U);
API H __stdcall CreateBitmap(int, int, U, U, const void *);
API H __stdcall CreateSolidBrush(U);
API H __stdcall SelectObject(H, H);
API U __stdcall GetSysColor(int);
API H __stdcall CreateWindowExA(U, const char *, const char *, U, int, int, int, int, H, H, H, void *);
API H __stdcall CreateIconIndirect(IconParts *);
API int __stdcall DrawStateW(H, H, void *, intptr_t, uintptr_t, int, int, int, int, U);
API int __stdcall DrawStateA(H, H, void *, intptr_t, uintptr_t, int, int, int, int, U);
API U __stdcall LdrLoadDll(const W *, const U *, const Name *, H *);
API U __stdcall LdrGetDllHandle(const W *, const U *, const Name *, H *);
API U __stdcall LdrUnloadDll(H);
API U __stdcall LdrGetProcedureAddress(H, const Name *, U, void **);
API int __stdcall SetPixelV(H, int, int, U);

enum { SIDE = 64, TEXT = 1, ICON = 3, BITMAP = 4, DISABLED = 0x20, MONO = 0x80 };
static U *pixels;
static H dc;
static void clear(U color) { for (int i = 0; i < SIDE * SIDE; ++i) pixels[i] = color; }
static U at(int x, int y) { return pixels[y * SIDE + x] & 0xffffff; }
static U swapped(U c) { return (c & 255) << 16 | (c & 0xff00) | (c >> 16 & 255); }
static int changed(U from) {
    int n = 0;
    for (int i = 0; i < SIDE * SIDE; ++i) n += (pixels[i] & 0xffffff) != from;
    return n;
}
#define CHECK(code, what) do { if (!(what)) ExitProcess(code); } while (0)
static int seen;
static int __stdcall painter(H target, intptr_t data, uintptr_t extra, int w, int h) {
    seen = data == 11 && extra == 22 && w == 8 && h == 6;
    return SetPixelV(target, 0, 0, 0x0000ff);
}
static H section(int w, int h, U **out) {
    Header header = {40, w, -h, 1, 32, {0}};
    return CreateDIBSection(0, &header, 0, (void **)out, 0, 0);
}

void start(void) {
    static const W text[] = u"Hello", module[] = u"kernel32.dll", missing[] = u"no-such-file-here.dll";
    U *source;
    CHECK(1, CreateWindowExA(0, "STATIC", "", 0, 0, 0, 80, 80, 0, 0, 0, 0)); // text needs a window in PE32
    dc = CreateCompatibleDC(0);
    CHECK(1, dc && SelectObject(dc, section(SIDE, SIDE, &pixels)));
    H bitmap = section(8, 6, &source);
    CHECK(2, bitmap);
    for (int i = 0; i < 48; ++i) source[i] = i % 8 < 4 ? 0x102030 : 0xffffff;
    // What the program paints itself: its origin is the given place.
    clear(0x336699);
    CHECK(3, DrawStateW(dc, 0, painter, 11, 22, 20, 30, 8, 6, 0) && seen && at(20, 30) == 0xff0000 && at(0, 0) == 0x336699);
    // A bitmap keeps its colours. Its size is known without the caller.
    clear(0x336699);
    CHECK(4, DrawStateW(dc, 0, 0, (intptr_t)bitmap, 0, 5, 7, 0, 0, BITMAP) && at(5, 7) == 0x102030 && at(12, 12) == 0xffffff &&
                 changed(0x336699) == 48);
    // Disabled: the dark part gives a grey shape with a light edge.
    clear(0x336699);
    CHECK(5, DrawStateW(dc, 0, 0, (intptr_t)bitmap, 0, 5, 7, 8, 6, BITMAP | DISABLED) && at(5, 7) == swapped(GetSysColor(16)) &&
                 at(9, 8) == swapped(GetSysColor(20)) && at(12, 12) == 0x336699);
    // Of one colour: the brush paints the shape only.
    clear(0x336699);
    CHECK(6, DrawStateW(dc, CreateSolidBrush(0x00ff00), 0, (intptr_t)bitmap, 0, 5, 7, 8, 6, BITMAP | MONO) && at(5, 7) == 0x00ff00 &&
                 at(9, 7) == 0x336699 && changed(0x336699) == 24);
    static const unsigned char mask[8] = {0};
    IconParts parts = {1, 0, 0, CreateBitmap(8, 6, 1, 1, mask), bitmap};
    H icon = CreateIconIndirect(&parts);
    clear(0x336699);
    CHECK(7, icon && DrawStateW(dc, 0, 0, (intptr_t)icon, 0, 40, 40, 8, 6, ICON) && at(40, 40) == 0x102030 && at(0, 0) == 0x336699);
    clear(0xffffff);
    CHECK(8, DrawStateW(dc, 0, 0, (intptr_t)text, 0, 4, 4, 0, 0, TEXT));
    const int normal = changed(0xffffff);
    clear(0xffffff);
    CHECK(9, DrawStateA(dc, 0, 0, (intptr_t)"Hello, cut", 5, 4, 4, 0, 0, TEXT) && normal > 20 && changed(0xffffff) == normal);
    clear(0xffffff);
    CHECK(10, DrawStateW(dc, 0, 0, (intptr_t)text, 0, 4, 4, 0, 0, TEXT | DISABLED) && changed(0xffffff) > 20);
    CHECK(11, !DrawStateW(dc, 0, 0, 0, 0, 0, 0, 8, 8, TEXT) && !DrawStateW(dc, 0, 0, 0, 0, 0, 0, 8, 8, 0));

    // Programs that also ran on Windows 98 look for LdrUnloadDll.
    H ntdll = GetModuleHandleA("ntdll.dll"), found = 0, loaded = 0;
    void *address = 0;
    CHECK(20, ntdll && GetProcAddress(ntdll, "LdrUnloadDll"));
    Name known = {sizeof module - 2, sizeof module, (void *)module}, unknown = {sizeof missing - 2, sizeof missing, (void *)missing};
    CHECK(21, !LdrGetDllHandle(0, 0, &known, &found) && found == GetModuleHandleA("kernel32.dll"));
    CHECK(22, !LdrLoadDll(0, 0, &known, &loaded) && loaded == found && !LdrUnloadDll(loaded));
    CHECK(23, LdrLoadDll(0, 0, &unknown, &loaded) == 0xc0000135 && LdrGetDllHandle(0, 0, &unknown, &loaded) == 0xc0000135);
    // The name is counted, what follows does not belong to it.
    Name function = {11, 11, "ExitProcess and more"}, wrong = {4, 4, "Exit"};
    CHECK(24, !LdrGetProcedureAddress(found, &function, 0, &address) && address == GetProcAddress(found, "ExitProcess"));
    CHECK(25, LdrGetProcedureAddress(found, &wrong, 0, &address) == 0xc0000139 && LdrUnloadDll(0) == 0xc0000135);
    ExitProcess(0);
}
