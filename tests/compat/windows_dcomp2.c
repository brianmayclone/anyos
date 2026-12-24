// SPDX-License-Identifier: MIT
// The second generation of DirectComposition: surfaces, property objects,
// rounded clips and opacity. Every check reads the window back through GDI.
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
I u32 D3D11CreateDevice(void *, u32, P, u32, const u32 *, u32, u32, Obj **, u32 *, Obj **);
I u32 DCompositionCreateDevice3(Obj *, const u32 *, Obj **);
#define CALL(o, slot, ...) (((u32 (*)())(o)->fn[slot])((o), ##__VA_ARGS__))
#define CHECK(x) do { ++step; if (!(x)) ExitProcess(step); } while (0)
static u32 step;
int _fltused;
typedef struct { void *data; u32 pitch, depth; } Mapped;
static const u32 dxgi_id[] = {0x54ec77fa,0x44e61377,0xfd88328c,0x4cc8445f};
static const u32 desktop_id[] = {0x5f4633fe,0x4cb81e08,0x24ce758c,0x02563f33};
static const u32 device3_id[] = {0x0987cb06,0x48bff916,0x76ce358d,0xd91b7841};
static const u32 visual3_id[] = {0x2775f462,0x4015b6c1,0xe7b3beb0,0x6d97a4d6};
static const u32 virtual_id[] = {0xae471c51,0x4a245f53,0xc3d03e8d,0xf0b3309c};
static const u32 tex_id[] = {0x6f15aaf2,0x4e89d208,0x9548b49a,0x9c4fd335};
static const u32 unknown_id[] = {0,0,0xc0,0x46000000};
enum { W0 = 80, H0 = 60, GREY = 0x202020 };
#define BAD_ARG 0x80070057u
#define PUT(o, slot, x) CHECK(!((u32 (*)(Obj *, float))(o)->fn[slot])((o), (x)))
#define COMMIT() CHECK(!CALL(comp, 3))
static Obj *device, *context, *staging, *comp;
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
static int near(u32 a, u32 b) {
    for (int i = 0; i < 24; i += 8) {
        int d = (int)(a >> i & 255) - (int)(b >> i & 255);
        if (d < -2 || d > 2) return 0;
    }
    return 1;
}
// Draw a rectangle of a surface in one color.
static void draw(Obj *surface, int l, int t, int r, int b, u32 argb) {
    Mapped m = {0};
    int rect[4] = {l, t, r, b}, offset[2] = {-1, -1};
    Obj *texture = 0;
    CHECK(!CALL(surface, 3, rect, tex_id, &texture, offset) && texture && offset[0] >= 0 && offset[1] >= 0);
    CHECK(!CALL(context, 14, staging, 0, 3, 0, &m) && m.data);
    for (int y = 0; y < b - t; ++y)
        for (int x = 0; x < r - l; ++x) ((u32 *)((char *)m.data + (P)y * m.pitch))[x] = argb;
    CALL(context, 15, staging, 0);
    u32 from[6] = {0, 0, 0, r - l, b - t, 1};
    CALL(context, 46, texture, 0, offset[0], offset[1], 0, staging, 0, from);
    CALL(texture, 2);
    CHECK(!CALL(surface, 4));
}
static Obj *visual(Obj *content, float x, float y) {
    Obj *v = 0;
    CHECK(!CALL(comp, 6, &v) && v);
    PUT(v, 4, x);
    PUT(v, 6, y);
    CHECK(!content || !CALL(v, 15, content));
    return v;
}
static Obj *make(int slot) {
    Obj *o = 0;
    CHECK(!CALL(comp, slot, &o) && o);
    return o;
}
void mainCRTStartup(void) {
    static const W name[] = L"WxeComposition2";
    Class c = {.size = sizeof c, .proc = proc, .name = name};
    CHECK(RegisterClassExW(&c));
    window = CreateWindowExW(0, name, name, 0x90000000u, 40, 40, 200, 150, 0, 0, 0, 0);
    CHECK(window);
    Msg m;
    for (int i = 0; i < 20; ++i) {
        while (PeekMessageW(&m, 0, 0, 0, 1)) DispatchMessageW(&m);
        Sleep(10);
    }
    CHECK(!D3D11CreateDevice(0, 5, 0, 1, 0, 0, 7, &device, 0, &context));
    u32 texture[11] = {200, 150, 1, 1, 87, 1, 0, 3, 0, 0x30000, 0};
    CHECK(!CALL(device, 5, texture, 0, &staging));

    // One device with two method tables and one identity.
    Obj *dxgi = 0, *third = 0, *a = 0, *b = 0;
    CHECK(!CALL(device, 0, dxgi_id, &dxgi) && !DCompositionCreateDevice3(dxgi, desktop_id, &comp) && comp);
    CALL(dxgi, 2);
    CHECK(!CALL(comp, 0, device3_id, &third) && third != comp);
    CHECK(!CALL(comp, 0, unknown_id, &a) && !CALL(third, 0, unknown_id, &b) && a == b);
    CALL(a, 2);
    CALL(b, 2);
    Obj *target = 0;
    CHECK(!CALL(comp, 24, window, 1, &target) && target);
    box(0, 0, 200, 150, GREY);

    // The first drawing covers the whole surface. It shows after a commit.
    Obj *surface = 0, *got = 0;
    int part[4] = {0, 0, 10, 10}, offset[2];
    CHECK(CALL(comp, 8, 0, H0, 87, 1, &surface) == BAD_ARG && !CALL(third, 8, W0, H0, 87, 1, &surface) && surface);
    CHECK(CALL(surface, 3, part, tex_id, &got, offset) == BAD_ARG && !got && CALL(surface, 4) == 0x88980802);
    CHECK(CALL(surface, 0, virtual_id, &got) == 0x80004002);
    draw(surface, 0, 0, W0, H0, 0xffff0000);
    Obj *root = visual(0, 0, 0), *leaf = visual(surface, 10, 20);
    CHECK(!CALL(root, 16, leaf, 1, 0) && !CALL(target, 3, root) && at(15, 25) == GREY);
    COMMIT();
    CHECK(at(15, 25) == 0x0000ff && at(9, 25) == GREY && at(89, 79) == 0x0000ff && at(90, 30) == GREY);
    draw(surface, 20, 10, 30, 20, 0xff00ff00);
    CHECK(at(35, 35) == 0x0000ff);
    CHECK(!CALL(surface, 3, 0, tex_id, &got, offset) && got);
    CHECK(CALL(surface, 3, 0, tex_id, &a, offset) == 0x88980801 && !CALL(surface, 5) && !CALL(surface, 6));
    COMMIT(); // leaves a surface alone that is being drawn
    CHECK(at(35, 35) == 0x0000ff);
    CALL(got, 2);
    CHECK(!CALL(surface, 4));
    COMMIT();
    CHECK(at(35, 35) == 0x00ff00 && at(29, 35) == 0x0000ff && at(40, 35) == 0x0000ff && at(35, 40) == 0x0000ff);

    // Property objects count at the commit, also when only they changed.
    Obj *scale = make(11), *move = make(10), *both = 0;
    PUT(scale, 4, .5f);
    PUT(scale, 6, .5f);
    PUT(move, 4, 100);
    CHECK(!CALL(leaf, 7, scale));
    COMMIT();
    CHECK(at(49, 49) == 0x0000ff && at(50, 30) == GREY && at(30, 50) == GREY && at(22, 27) == 0x00ff00);
    Obj *list[2] = {scale, move};
    CHECK(!CALL(comp, 15, list, 2, &both) && both && !CALL(leaf, 7, both));
    CALL(scale, 2);
    COMMIT();
    CHECK(at(30, 30) == GREY && at(110, 20) == 0x0000ff && at(149, 49) == 0x0000ff && at(150, 30) == GREY);
    PUT(move, 4, 50);
    CHECK(at(110, 20) == 0x0000ff);
    COMMIT();
    CHECK(at(60, 20) == 0x0000ff && at(110, 20) == GREY);
    Obj *turn = make(12);
    PUT(turn, 4, 90); // clockwise around the origin
    CHECK(!CALL(leaf, 7, turn));
    PUT(leaf, 4, 100);
    COMMIT();
    CHECK(at(99, 21) == 0x0000ff && at(41, 98) == 0x0000ff && at(39, 50) == GREY && at(100, 21) == GREY && at(85, 45) == 0x00ff00);
    CHECK(!CALL(leaf, 7, (Obj *)0));
    PUT(leaf, 4, 10);
    CALL(turn, 2);
    CALL(both, 2);
    CALL(move, 2);

    // Rounded corners.
    Obj *clip = make(22);
    PUT(clip, 8, W0);
    PUT(clip, 10, H0);
    for (int i = 12; i < 27; i += 2) PUT(clip, i, 20);
    CHECK(!CALL(leaf, 13, clip) && CALL(leaf, 13, surface) == BAD_ARG);
    COMMIT();
    CHECK(at(11, 21) == GREY && at(88, 21) == GREY && at(11, 78) == GREY && at(88, 78) == GREY);
    CHECK(at(50, 20) == 0x0000ff && at(10, 50) == 0x0000ff && at(17, 27) == 0x0000ff && at(89, 50) == 0x0000ff);
    PUT(clip, 4, 40);
    COMMIT();
    CHECK(at(49, 50) == GREY && at(75, 50) == 0x0000ff);
    CHECK(!CALL(leaf, 13, (Obj *)0));
    CALL(clip, 2);

    // Children that overlap fade as one picture.
    Obj *above = visual(surface, 5, 0), *group = make(21), *extended = 0;
    CHECK(!CALL(leaf, 16, above, 1, 0));
    PUT(group, 4, .5f);
    CHECK(!CALL(leaf, 10, group) && CALL(leaf, 10, surface) == BAD_ARG);
    COMMIT();
    CHECK(near(at(12, 25), 0x101090) && near(at(20, 25), 0x101090));
    CHECK(!CALL(leaf, 10, (Obj *)0) && !CALL(above, 0, visual3_id, &extended) && extended);
    PUT(extended, 30, .5f);
    CHECK(!CALL(surface, 3, 0, tex_id, &got, offset) && !CALL(surface, 4));
    CALL(got, 2);
    COMMIT();
    CHECK(at(12, 25) == 0x0000ff && at(20, 25) == 0x0000ff && near(at(92, 25), 0x101090));
    CHECK(!CALL(extended, 33, 0));
    COMMIT();
    CHECK(at(92, 25) == GREY);
    float shift[16] = {1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 40, 7, 1};
    CHECK(!CALL(extended, 33, 1) && !CALL(extended, 32, shift));
    PUT(extended, 30, 1);
    PUT(extended, 28, 3);
    COMMIT();
    CHECK(at(92, 110) == 0x0000ff && at(92, 25) == GREY);
    CALL(extended, 2);
    CALL(group, 2);
    CHECK(!CALL(leaf, 17, above));
    CALL(above, 2);

    // A virtual surface is drawn in pieces and keeps them when it grows.
    Obj *factory = 0, *large = 0;
    CHECK(CALL(comp, 7, (Obj *)0, &factory) == BAD_ARG && !CALL(comp, 7, device, &factory) && factory);
    CHECK(!CALL(factory, 4, 40, 40, 87, 1, &large) && large && !CALL(factory, 2));
    draw(large, 0, 0, 10, 10, 0xff0000ff);
    CHECK(!CALL(leaf, 15, large));
    COMMIT();
    CHECK(at(15, 25) == 0xff0000 && at(25, 25) == GREY);
    CHECK(!CALL(large, 8, 100, 90));
    draw(large, 90, 80, 100, 90, 0xffffffff);
    COMMIT();
    CHECK(at(15, 25) == 0xff0000 && at(105, 105) == 0xffffff && at(60, 60) == GREY);

    // The tree keeps its surfaces alive.
    CALL(large, 2);
    CALL(surface, 2);
    CALL(leaf, 2);
    CALL(root, 2);
    CHECK(at(15, 25) == 0xff0000);
    CHECK(!CALL(target, 2) && at(15, 25) == GREY);
    CHECK(CALL(third, 2) == 1 && !CALL(comp, 2));
    CALL(staging, 2);
    CALL(context, 2);
    CALL(device, 2);
    CHECK(DestroyWindow(window));
    ExitProcess(0);
}
