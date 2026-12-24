// SPDX-License-Identifier: MIT
// A Windows.UI.Composition tree below the child windows of a main window. It
// follows the size of the window, and transparent DirectComposition content
// of a child shows it. The window host draws the tree, so a screen picture of
// the 500x300 window decides: see EXPECT below.
#define I __declspec(dllimport)
typedef unsigned short W;
typedef unsigned long long P;
typedef unsigned u32;
I void ExitProcess(u32);
I void Sleep(u32);
typedef struct { u32 size, style; void *proc; int cls, wnd; P instance, icon, cursor, brush; const W *menu, *name; P small; } Class;
typedef struct { P h; u32 msg; P w, l; u32 time; int x, y; } Msg;
I unsigned short RegisterClassExW(const Class *);
I P CreateWindowExW(u32, const W *, const W *, u32, int, int, int, int, P, P, P, void *);
I P DefWindowProcW(P, u32, P, P);
I int PeekMessageW(Msg *, P, u32, u32, u32);
I P DispatchMessageW(const Msg *);
I int SetLayeredWindowAttributes(P, u32, unsigned char, u32);
I P GetDC(P);
I int ReleaseDC(P, P);
I int FillRect(P, const int *, P);
I P CreateSolidBrush(u32);
I int SetWindowPos(P, P, int, int, int, int, u32);
I P CreateThread(void *, P, u32 (*)(void *), void *, u32, u32 *);
I int RoInitialize(int);
I u32 RoActivateInstance(const void *, void **);
typedef struct Obj { void **fn; } Obj;
I u32 D3D11CreateDevice(void *, u32, P, u32, const u32 *, u32, u32, Obj **, u32 *, Obj **);
I u32 DCompositionCreateDevice3(Obj *, const u32 *, Obj **);
#define CALL(o, slot, ...) (((u32 (*)())(o)->fn[slot])((o), ##__VA_ARGS__))
#define CHECK(x) do { ++step; if (!(x)) ExitProcess(step); } while (0)
static u32 step;
int _fltused;
static const u32 interop_id[] = {0x29e691fa,0x4dca4567,0xf2d019b3,0x0768eb07};
static const u32 target_id[] = {0xa1bea8ba,0x4663d726,0x5e6b2981,0xa6ff2779};
static const u32 visual_id[] = {0x117e202d,0x4c89a859,0xaac23b87,0xe3886756};
static const u32 visual2_id[] = {0x3052b611,0x4c3e56c3,0xe1f6f38b,0x063f47ad};
static const u32 desktop_id[] = {0x5f4633fe,0x4cb81e08,0x24ce758c,0x02563f33};
static const u32 tex_id[] = {0x6f15aaf2,0x4e89d208,0x9548b49a,0x9c4fd335};
static const u32 brush_id[] = {0xab0d7608,0x40e930c0,0x0ab668b5,0x46fbd16b};
static P proc(P h, u32 m, P w, P l) { return DefWindowProcW(h, m, w, l); }
static void pump(int ms) {
    Msg m;
    for (; ms > 0; ms -= 10) {
        while (PeekMessageW(&m, 0, 0, 0, 1)) DispatchMessageW(&m);
        Sleep(10);
    }
}
static volatile u32 drawn;
// Browsers commit on a thread that does not own the window.
static u32 draw(void *window) {
    Obj *device = 0, *context = 0, *comp = 0, *target = 0, *visual = 0, *surface = 0, *back = 0;
    if (D3D11CreateDevice(0, 5, 0, 0x20, 0, 0, 7, &device, 0, &context) ||
        DCompositionCreateDevice3(device, desktop_id, &comp) || CALL(comp, 24, (P)window, 1, &target) ||
        CALL(comp, 6, &visual) || CALL(comp, 8, 300, 200, 87, 1, &surface)) return drawn = 2;
    int offset[2];
    // Transparent, with one opaque and one half transparent red rectangle.
    static u32 pixels[300 * 200];
    for (int y = 0; y < 200; ++y)
        for (int x = 0; x < 300; ++x)
            pixels[y * 300 + x] = y < 100 ? 0 : x < 150 ? 0xffff0000 : 0x80800000;
    if (CALL(surface, 3, (void *)0, tex_id, &back, offset)) return drawn = 3;
    u32 box[6] = {offset[0], offset[1], 0, offset[0] + 300, offset[1] + 200, 1};
    CALL(context, 48, back, 0, box, pixels, 1200, 0);
    CALL(back, 2);
    if (CALL(surface, 4) || CALL(visual, 15, surface) || CALL(target, 3, visual) || CALL(comp, 3)) return drawn = 4;
    return drawn = 1;
}
void mainCRTStartup(void) {
    static const struct { u32 flags, length, pad[2]; const W *text; } name = {1, 33, {0, 0}, L"Windows.UI.Composition.Compositor"};
    static const W cls[] = L"Backdrop";
    Class c = {.size = sizeof c, .proc = proc, .name = cls};
    CHECK(RegisterClassExW(&c));
    P window = CreateWindowExW(0, cls, cls, 0x90000000u, 40, 60, 300, 200, 0, 0, 0, 0);
    CHECK(window);
    pump(200);
    Obj *comp = 0, *interop = 0, *desktop = 0, *target = 0, *sprite = 0, *visual = 0, *size = 0, *color = 0, *brush = 0;
    CHECK(RoInitialize(0) <= 1 && !RoActivateInstance(&name, (void **)&comp));
    CHECK(!CALL(comp, 0, interop_id, &interop) && !CALL(interop, 3, window, 0, &desktop));
    CHECK(!CALL(desktop, 0, target_id, &target) && !CALL(comp, 22, &sprite));
    CHECK(!CALL(sprite, 0, visual_id, &visual) && !CALL(sprite, 0, visual2_id, &size));
    CHECK(!CALL(comp, 8, 0x40a020ffu, &color) && !CALL(color, 0, brush_id, &brush) && !CALL(sprite, 7, brush)); // A 255, R 32, G 160, B 64
    CHECK(!CALL(size, 11, 0x3f8000003f800000ull) && !CALL(target, 7, visual));
    pump(200);
    P child = CreateWindowExW(0x200000, cls, cls, 0x50000000u, 0, 0, 1, 1, window, 0, 0, 0);
    CHECK(child);
    CHECK(SetWindowPos(window, 0, 40, 60, 500, 300, 0x14) && SetWindowPos(child, 0, 50, 50, 300, 200, 0x14));
    pump(100);
    CHECK(CreateThread(0, 0, draw, (void *)child, 0, 0));
    for (int i = 0; i < 500 && !drawn; ++i) pump(20);
    CHECK(drawn == 1);
    // GDI output of a window without redirection bitmap never shows.
    P overlay = CreateWindowExW(0x280000, cls, cls, 0x50000000u, 0, 0, 500, 40, window, 0, 0, 0);
    CHECK(overlay && SetLayeredWindowAttributes(overlay, 0, 255, 2));
    P dc = GetDC(overlay);
    int all[4] = {0, 0, 500, 40};
    CHECK(dc && FillRect(dc, all, CreateSolidBrush(0x0000ff)));
    ReleaseDC(overlay, dc);
    pump(4000); // EXPECT: green everywhere, red at 100,200 and an even mix at 300,200
    ExitProcess(0);
}
