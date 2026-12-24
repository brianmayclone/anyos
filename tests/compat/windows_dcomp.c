// SPDX-License-Identifier: MIT
// IDXGIFactory2, flip model swap chains and DirectComposition. Every check
// reads the window back through GDI.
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
I int DestroyWindow(P);
I P GetDesktopWindow(void);
I P GetDC(P);
I int ReleaseDC(P, P);
I int FillRect(P, const int *, P);
I u32 GetPixel(P, int, int);
I P CreateSolidBrush(u32);
typedef struct Obj { void **fn; } Obj;
I u32 CreateDXGIFactory1(const u32 *, Obj **);
I u32 D3D11CreateDevice(void *, u32, P, u32, const u32 *, u32, u32, Obj **, u32 *, Obj **);
I u32 DCompositionCreateDevice(Obj *, const u32 *, Obj **);
#define CALL(o, slot, ...) (((u32 (*)())(o)->fn[slot])((o), ##__VA_ARGS__))
#define CHECK(x) do { ++step; if (!(x)) ExitProcess(step); } while (0)
static u32 step;
int _fltused;
typedef struct { u32 w, h, format, stereo, samples, quality, usage, buffers, scaling, effect, alpha, flags; } Desc;
typedef struct { u32 count; const int *rects; void *scroll, *offset; } Present;
typedef struct { void *data; u32 pitch, depth; } Mapped;
static const u32 factory1[] = {0x770aae78,0x4dbaf26f,0x3c2529a8,0x87b3d183};
static const u32 factory5[] = {0x7632e1f5,0x4dcaee65,0xcd84fd87,0x8d83f875};
static const u32 swap3[] = {0x94d99bdb,0x4ab0f1f8,0xa07d36b2,0xb1da0e17};
static const u32 factory2[] = {0x50c83a1c,0x4c48e072,0x3036b087,0xd0a636fa};
static const u32 comp_id[] = {0xc37ea93a,0x450de7aa,0x46976fb1,0xf30704cb};
static const u32 tex_id[] = {0x6f15aaf2,0x4e89d208,0x9548b49a,0x9c4fd335};
static const u32 swap1[] = {0x790a45f7,0x48760d42,0x550a3a98,0xaaf4e6cf};
enum { W0 = 80, H0 = 60 };
#define BAD_CALL 0x887a0001u
#define BAD_ARG 0x80070057u
static Obj *device, *context, *staging, *factory, *comp;
static P window;

static P proc(P h, u32 m, P w, P l) { return DefWindowProcW(h, m, w, l); }
static u32 at(int x, int y) {
    P dc = GetDC(window);
    u32 c = GetPixel(dc, x, y);
    ReleaseDC(window, dc);
    return c;
}
static void box(int l, int t, int r, int b, u32 color) {
    P dc = GetDC(window), brush = CreateSolidBrush(color);
    int rect[4] = {l, t, r, b};
    FillRect(dc, rect, brush);
    ReleaseDC(window, dc);
}
// Paint one rectangle of the back buffer like a software renderer does.
static void paint(Obj *swap, int l, int t, int r, int b, u32 argb) {
    Mapped m = {0};
    CHECK(!CALL(context, 14, staging, 0, 3, 0, &m) && m.data);
    for (int y = t; y < b; ++y)
        for (int x = l; x < r; ++x) ((u32 *)((char *)m.data + (P)y * m.pitch))[x] = argb;
    CALL(context, 15, staging, 0);
    Obj *back = 0;
    CHECK(!CALL(swap, 9, 0, tex_id, &back) && back);
    u32 from[6] = {l, t, 0, r, b, 1};
    CALL(context, 46, back, 0, l, t, 0, staging, 0, from);
    CALL(back, 2);
}
static u32 show(Obj *swap, int l, int t, int r, int b) {
    int rect[4] = {l, t, r, b};
    Present p = {1, rect, 0, 0};
    return CALL(swap, 22, 0, 0, &p);
}
static Obj *visual(Obj *content, float x, float y) {
    Obj *v = 0;
    CHECK(!CALL(comp, 7, &v) && v);
    CHECK(!((u32 (*)(Obj *, float))v->fn[4])(v, x) && !((u32 (*)(Obj *, float))v->fn[6])(v, y));
    CHECK(!content || !CALL(v, 15, content));
    return v;
}
static u32 sample(Obj *texture) {
    Mapped m = {0};
    CALL(context, 46, staging, 0, 0, 0, 0, texture, 0, (void *)0);
    CHECK(!CALL(context, 14, staging, 0, 1, 0, &m) && m.data);
    u32 pixel = ((u32 *)m.data)[5];
    CALL(context, 15, staging, 0);
    return pixel;
}
// Buffer 0 is the one to draw, the last one holds the frame just shown.
static void rotation(const Desc *d) {
    Obj *swap = 0, *first = 0, *second = 0, *none = 0;
    CHECK(!CALL(factory, 24, device, d, (void *)0, &swap) && swap);
    paint(swap, 0, 0, W0, H0, 0xffff0000u);
    CHECK(!show(swap, 0, 0, W0, H0));
    CHECK(!CALL(swap, 9, 1, tex_id, &second) && second && sample(second) == 0xffff0000u);
    CHECK(CALL(swap, 9, 2, tex_id, &none) == BAD_CALL && !none);
    paint(swap, 0, 0, W0, H0, 0xff0000ffu);
    CHECK(!show(swap, 0, 0, W0, H0) && sample(second) == 0xff0000ffu);
    CHECK(!CALL(swap, 9, 0, tex_id, &first) && first != second && sample(first) == 0xffff0000u);
    CALL(first, 2);
    CHECK(CALL(swap, 13, 0, 0, 0, 0, 0) == BAD_CALL);
    CALL(second, 2);
    CHECK(!CALL(swap, 13, 0, 0, 0, 0, 0) && !CALL(swap, 2));
}
void mainCRTStartup(void) {
    static const W name[] = L"WxeComposition";
    Class c = {.size = sizeof c, .proc = proc, .name = name};
    CHECK(RegisterClassExW(&c));
    window = CreateWindowExW(0, name, name, 0x90000000u, 40, 40, 200, 150, 0, 0, 0, 0);
    CHECK(window);
    Msg m;
    for (int i = 0; i < 20; ++i) {
        while (PeekMessageW(&m, 0, 0, 0, 1)) DispatchMessageW(&m);
        Sleep(10);
    }
    CHECK(!CreateDXGIFactory1(factory2, &factory) && factory);
    Obj *same = 0;
    CHECK(!CALL(factory, 0, factory1, &same) && same == factory && !CALL(factory, 14));
    CALL(same, 2);
    CHECK(!D3D11CreateDevice(0, 5, 0, 1, 0, 0, 7, &device, 0, &context));
    u32 texture[11] = {W0, H0, 1, 1, 87, 1, 0, 3, 0, 0x30000, 0};
    CHECK(!CALL(device, 5, texture, 0, &staging));

    Desc d = {W0, H0, 87, 0, 1, 0, 0, 2, 0, 3, 1, 0}, got;
    Obj *swap = 0, *other = 0;
    CHECK(CALL(factory, 24, 0, &d, 0, &swap) == BAD_CALL);
    d.w = 0;
    CHECK(CALL(factory, 24, device, &d, 0, &swap) == BAD_CALL);
    d.w = W0; d.buffers = 1;
    CHECK(CALL(factory, 24, device, &d, 0, &swap) == BAD_CALL);
    d.buffers = 2;
    rotation(&d);
    CHECK(!CALL(factory, 24, device, &d, 0, &swap) && swap);
    CHECK(!CALL(swap, 0, swap1, &other) && other == swap);
    CALL(other, 2);
    // DXGI 1.4 and 1.5: buffer index, color space, tearing, adapter by LUID.
    int tearing = 7;
    CHECK(!CALL(factory, 0, factory5, &same) && same == factory && !CALL(same, 28, 0, &tearing, 4) && !tearing);
    CHECK(CALL(same, 28, 0, &tearing, 8) == BAD_CALL && !CALL(same, 25));
    CALL(same, 2);
    u32 space = 0, high = 9, extent[2];
    CHECK(!CALL(swap, 0, swap3, &other) && other == swap && !CALL(swap, 36));
    CHECK(!CALL(swap, 37, 0, &space) && space == 1 && !CALL(swap, 37, 12, &high) && !high);
    CHECK(!CALL(swap, 38, 0) && CALL(swap, 38, 12) == BAD_CALL);
    CHECK(!CALL(swap, 30, &extent[0], &extent[1]) && extent[0] == W0 && extent[1] == H0 && CALL(swap, 31, 1) == BAD_CALL);
    CALL(other, 2);
    CHECK(!CALL(swap, 18, &got) && got.w == W0 && got.h == H0 && got.buffers == 2 && got.effect == 3 && got.alpha == 1);
    P owner = 1;
    CHECK(CALL(swap, 20, &owner) == BAD_CALL && !owner);

    // The first frame is only visible after the commit.
    CHECK(!DCompositionCreateDevice(0, comp_id, &comp) && comp);
    int valid = 0;
    CHECK(!CALL(comp, 26, &valid) && valid);
    Obj *target = 0, *second = 0;
    CHECK(CALL(comp, 6, (P)0, 1, &target) == BAD_ARG);
    CHECK(!CALL(comp, 6, window, 1, &target) && target);
    CHECK(CALL(comp, 6, window, 1, &second) == 0x88980800 && !second);
    box(0, 0, 200, 150, 0x202020);
    CHECK(at(5, 5) == 0x202020 && at(60, 40) == 0x202020);
    paint(swap, 0, 0, W0, H0, 0xffff0000);
    CHECK(!show(swap, 0, 0, W0, H0));
    Obj *root = visual(0, 0, 0), *leaf = visual(swap, 10, 20);
    CHECK(!CALL(root, 16, leaf, 1, 0) && CALL(root, 16, leaf, 1, 0) == BAD_ARG && CALL(leaf, 16, root, 1, 0) == BAD_ARG);
    CHECK(!CALL(target, 3, root) && at(15, 25) == 0x202020);
    CHECK(!CALL(comp, 3) && !CALL(comp, 4));
    CHECK(at(15, 25) == 0x0000ff && at(9, 25) == 0x202020 && at(10 + W0 - 1, 20 + H0 - 1) == 0x0000ff && at(10 + W0, 30) == 0x202020);

    // Later frames appear without a commit. The rest of the picture comes
    // from the previous frame, although the buffers alternate.
    paint(swap, 0, 0, 20, 10, 0xff00ff00);
    CHECK(!show(swap, 0, 0, 20, 10) && at(15, 25) == 0x00ff00 && at(40, 40) == 0x0000ff);
    paint(swap, 40, 20, 60, 40, 0xff0000ff);
    CHECK(!show(swap, 40, 20, 60, 40) && at(15, 25) == 0x00ff00 && at(55, 45) == 0xff0000 && at(80, 70) == 0x0000ff);
    int outside[4] = {0, 0, W0 + 1, 5};
    Present wrong = {1, outside, 0, 0};
    CHECK(CALL(swap, 22, 0, 0, &wrong) == BAD_CALL);
    u32 frames = 0;
    CHECK(!CALL(swap, 17, &frames) && frames == 3);

    // Premultiplied alpha blends with the window below, once per frame.
    for (int i = 0; i < 3; ++i) {
        paint(swap, 0, 0, W0, H0, 0x80800000);
        CHECK(!show(swap, 0, 0, W0, H0));
        CHECK(at(15, 25) == 0x101090);
    }
    paint(swap, 0, 0, W0, H0, 0);
    CHECK(!show(swap, 0, 0, W0, H0) && at(15, 25) == 0x202020);

    // Moving, clipping and scaling restore what was covered.
    paint(swap, 0, 0, W0, H0, 0xffffffff);
    CHECK(!show(swap, 0, 0, W0, H0) && at(15, 25) == 0xffffff);
    CHECK(!((u32 (*)(Obj *, float))leaf->fn[4])(leaf, 100) && at(15, 25) == 0xffffff && !CALL(comp, 3));
    CHECK(at(15, 25) == 0x202020 && at(105, 25) == 0xffffff);
    float clip[4] = {0, 0, 10, 10}, twice[6] = {2, 0, 0, 2, 0, 0};
    CHECK(!CALL(leaf, 14, clip) && !CALL(leaf, 8, twice) && !CALL(comp, 3));
    CHECK(at(119, 39) == 0xffffff && at(120, 25) == 0x202020 && at(105, 40) == 0x202020);

    // Sizes and buffers.
    Obj *back = 0;
    CHECK(!CALL(swap, 9, 0, tex_id, &back) && CALL(swap, 13, 2, 40, 30, 87, 0) == BAD_CALL);
    CALL(back, 2);
    CHECK(!CALL(swap, 13, 3, 40, 30, 0, 0) && !CALL(swap, 18, &got) && got.w == 40 && got.h == 30 && got.buffers == 3);
    CHECK(at(105, 25) == 0xffffff); // the old frame stays until the next one

    // The target keeps its tree alive. Releasing it uncovers the window.
    CALL(leaf, 2);
    CALL(root, 2);
    CALL(swap, 2);
    CHECK(at(105, 25) == 0xffffff);
    CHECK(!CALL(target, 2) && at(105, 25) == 0x202020);
    CHECK(!CALL(comp, 2));

    // A flip model chain that presents to the window itself.
    d = (Desc){100, 75, 87, 0, 1, 0, 0x20, 2, 0, 4, 0, 0};
    CHECK(CALL(factory, 15, device, (P)0, &d, (P)0, (P)0, &swap) == BAD_CALL);
    CHECK(!CALL(factory, 15, device, window, &d, (P)0, (P)0, &swap) && !CALL(swap, 20, &owner) && owner == window);
    paint(swap, 0, 0, 80, 60, 0xff0000ff);
    CHECK(!CALL(swap, 8, 1, 0) && at(5, 5) == 0xff0000);
    CHECK(!CALL(swap, 2));
    CALL(staging, 2);
    CALL(context, 2);
    CALL(device, 2);
    CHECK(!CALL(factory, 2) && DestroyWindow(window));
    ExitProcess(0);
}
