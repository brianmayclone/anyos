// SPDX-License-Identifier: MIT
#include <stddef.h>
#include <stdint.h>
typedef uint32_t U;
typedef uintptr_t H;
typedef uint16_t W;
#define API __declspec(dllimport) __stdcall
API __declspec(noreturn) void ExitProcess(U);
API H GetModuleHandleA(const char *);
API W RegisterClassExW(const void *);
API H CreateWindowExW(U, H, const W *, U, int, int, int, int, H, H, H, H);
API H DefWindowProcW(H, U, H, H);
API int DestroyWindow(H);
#ifdef TEST_LAYER
API int SetLayeredWindowAttributes(H, U, unsigned char, U);
API int GetLayeredWindowAttributes(H, U *, unsigned char *, U *);
#endif
typedef int (*Enumerator)(H, H);
API int EnumChildWindows(H, Enumerator, H);
API H ChildWindowFromPoint(H, uint64_t);
API H WindowFromPoint(uint64_t);
API int ClientToScreen(H, int *);
API H SetParent(H, H);
API H GetParent(H);
API H GetFocus(void);
API H SetFocus(H);
API H ChildWindowFromPointEx(H, uint64_t, U);
API int EnumWindows(Enumerator, H);
API int EnumThreadWindows(U, Enumerator, H);
API U GetCurrentThreadId(void);
API U GetLastError(void);
API void Sleep(U);
API H GetActiveWindow(void);
API H SetActiveWindow(H);
API H CreateThread(void *, H, U (*)(void *), void *, U, U *);
API U WaitForSingleObject(H, U);
API int GetExitCodeThread(H, U *);
API int CloseHandle(H);
API int AttachThreadInput(U, U, int);
API int MoveWindow(H, int, int, int, int, int);
API int SetWindowPos(H, H, int, int, int, int, U);
API int ShowWindow(H, int);
API int IsWindowVisible(H);
API H GetWindowLongPtrW(H, int);
API int GetClientRect(H, int *);
API int GetWindowRect(H, int *);
API H GetDC(H);
API int GetScrollRange(H, U, int *, int *);
API int SetScrollRange(H, U, int, int, int);
API int GetScrollPos(H, U);
API int SetScrollPos(H, U, int, int);
API int GetScrollInfo(H, U, void *);
API int SetScrollInfo(H, U, const void *, int);
API int ReleaseDC(H, H);
API U GetObjectType(H);
API int GetDeviceCaps(H, int);
API int InvalidateRect(H, const int *, int);
API int PeekMessageW(void *, H, U, U, U);
API H DispatchMessageW(const void *);
#ifdef TEST_KEYBOARD
API int TranslateMessage(const void *);
API short GetKeyState(int);
API int GetKeyboardState(unsigned char *);
API int PostMessageW(H, U, H, H);
static int key_is_down(U vk, int down) {
    unsigned char keys[256];
    return GetKeyboardState(keys) && keys[vk] == (down ? 0x80 : 0) &&
           (GetKeyState(vk) < 0) == down;
}
#ifdef TEST_CAPS_LOCK
// Toggle Caps Lock twice before sending the two normal A keystrokes.
static void wait_caps(int expected) {
    for (U i = 0; i < 400; ++i) {
        unsigned char keys[256];
        if (GetKeyboardState(keys) && keys[0x14] == expected &&
            (GetKeyState(0x14) & 1) == expected) return;
        Sleep(20);
    }
    ExitProcess(36 + expected);
}
#endif
#ifdef TEST_UNICODE
API int TextOutW(H, int, int, const W *, int);
// On the German layout, send ä, ö, ü, ß, AltGr+E, then the two A keys.
static void unicode_probe(H expected) {
    static const unsigned short chars[] = {0xe4, 0xf6, 0xfc, 0xdf, 0x20ac};
    U seen = 0, released = 0;
    W received[5];
    for (U attempts = 0; attempts < 1200 && (seen < 5 || released < 5); ++attempts) {
        H message[6];
        if (!PeekMessageW(message, 0, 0x100, 0x102, 1)) {
            Sleep(10);
            continue;
        }
        if (message[0] != expected) ExitProcess(42);
        if (message[1] == 0x100) TranslateMessage(message);
        if (message[1] == 0x101 && message[2] == 0xe7) ++released;
        if (message[1] == 0x102) {
            if (seen >= 5 || message[2] != chars[seen]) ExitProcess(50 + seen);
            received[seen++] = message[2];
        }
    }
    if (seen != 5) ExitProcess(60 + seen);
    if (released != 5 || GetKeyState(0xe7) < 0) ExitProcess(70 + released);
    H dc = GetDC(expected);
    if (!dc || !TextOutW(dc, 2, 4, received, 5) || !ReleaseDC(expected, dc)) ExitProcess(43);
}
#endif
// For --comma send a comma, for --ctrl send Ctrl+S to the initial window. For other probes,
// send A after the green child appears and send A again
// after it is destroyed to verify routing returns to the root.
static void key_probe(H expected) {
#ifdef TEST_COMMA
    const U vk = 0xbc, ch = ','; // VK_OEM_COMMA
#elif defined(TEST_CTRL)
    const U vk = 'S', ch = 19; // Ctrl+S must never insert a literal 's'.
#else
    const U vk = 'A', ch = 'a';
#endif
    H posted[6];
    if (!PostMessageW(expected, 0x100, vk, 1) ||
        !PeekMessageW(posted, expected, 0x100, 0x100, 1) || !key_is_down(vk, 0)) ExitProcess(32);
    U seen = 0;
    for (U attempts = 0; attempts < 800 && seen != 7; ++attempts) {
        H message[6];
        if (!PeekMessageW(message, 0, 0x100, 0x102, 0)) {
            Sleep(10);
            continue;
        }
        if (!key_is_down(vk, (seen & 3) == 1) ||
            !PeekMessageW(message, 0, 0x100, 0x102, 1)) ExitProcess(33);
        if (message[0] != expected) ExitProcess(29);
        if (message[1] == 0x100 && message[2] == vk) {
            if (!key_is_down(vk, 1)) ExitProcess(34);
#ifdef TEST_CTRL
            if (!key_is_down(0x11, 1)) ExitProcess(97);
#endif
            seen |= 1;
            if (!TranslateMessage(message)) ExitProcess(30);
        }
        if (message[1] == 0x101 && message[2] == vk) {
            if (!key_is_down(vk, 0)) ExitProcess(35);
            seen |= 2;
        }
#ifdef TEST_CTRL
        if (message[1] == 0x102 && message[2] != ch) ExitProcess(98);
#endif
        if (message[1] == 0x102 && message[2] == ch) seen |= 4;
    }
    if (seen != 7) ExitProcess(31);
}
#endif
API H BeginPaint(H, void *);
API int EndPaint(H, const void *);
API H CreateSolidBrush(U);
API int DeleteObject(H);
API int FillRect(H, const int *, H);

static U caller_tid;
static U attach_probe(void *owner) {
    U tid = GetCurrentThreadId();
    H msg[6];
    PeekMessageW(msg, 0, 0, 0, 0);
    if (GetActiveWindow() || AttachThreadInput(tid, tid, 1) || AttachThreadInput(0, tid, 1) ||
        !AttachThreadInput(tid, caller_tid, 1) || GetActiveWindow() != (H)owner ||
        !AttachThreadInput(caller_tid, tid, 0) || GetActiveWindow())
        return 1;
    return 0;
}
static H child, host;
static int changes, sizes, moves;
static int suppress;
static int paints;
static H seen, replacement;
static U class_atom;
static int enumerate(H h, H mode) {
    ++seen;
    if (mode == 0) return 0;
    if (mode == 1) return h == host || h == child;
    if (mode == 2) {
        if (h != host || !DestroyWindow(child)) return 0;
        replacement = CreateWindowExW(0, class_atom, NULL, 0x50000000, 0, 0, 20, 20,
                                      host, 100, GetModuleHandleA(NULL), 0);
        return replacement != 0;
    }
    return h == mode;
}
static H __stdcall proc(H hwnd, U message, H w, H l) {
    if (hwnd == host) {
        if (message == 0x46) ++changes;
        if (message == 0x47 && suppress) return 0;
        if (message == 3) ++moves;
        if (message == 5) {
            ++sizes;
            if (!MoveWindow(child, 0, 0, l & 65535, (l >> 16) & 65535, 1))
                ExitProcess(8);
        }
    }
    if (hwnd == child && message == 15) {
        H ps[9];
        H dc = BeginPaint(hwnd, ps);
        H red = CreateSolidBrush(255);
        if (GetObjectType(dc) != 3 || GetObjectType(red) != 2)
            ExitProcess(12);
        int rect[4] = {0, 0, 200, 80};
        if (!dc || !red || !FillRect(dc, rect, red) || !DeleteObject(red) || !EndPaint(hwnd, ps))
            ExitProcess(6);
        if (GetObjectType(red))
            ExitProcess(13);
        ++paints;
        return 0;
    }
    return message == 0x81 ? 1 : DefWindowProcW(hwnd, message, w, l);
}
#ifdef TEST_MOUSE
typedef struct { U size, flags; H h; U timeout; } MouseRequest;
API int TrackMouseEvent(MouseRequest *);
API int GetCursorPos(int *);
static void check_tracking(H root) {
    H msg[8];
    int p[2];
    // The guest runner moves a real pointer into and then out of the root.
    for (U j=0; !PeekMessageW(msg,root,0x200,0x200,1); ++j) {
        if (j == 500) ExitProcess(71);
        Sleep(10);
    }
    if (!GetCursorPos(p)) ExitProcess(72);
    MouseRequest track = {sizeof(track),3,root,70};
    MouseRequest query = {sizeof(query),0x40000000,0,0};
    if (!TrackMouseEvent(&track) || !TrackMouseEvent(&query) || query.h != root ||
        query.flags != 3 || query.timeout != 70) ExitProcess(73);
    track.flags = 0x80000001;
    if (!TrackMouseEvent(&track)) ExitProcess(74);
    Sleep(90);
    if (PeekMessageW(msg,root,0x2a1,0x2a1,1)) ExitProcess(75);
    track.flags = 1;
    if (!TrackMouseEvent(&track)) ExitProcess(76);
    Sleep(90);
    if (!PeekMessageW(msg,root,0x2a1,0x2a1,1) || PeekMessageW(msg,root,0x2a1,0x2a1,1))
        ExitProcess(77);
    for (U j=0; !PeekMessageW(msg,root,0x2a3,0x2a3,1); ++j) {
        if (j == 500) ExitProcess(78);
        Sleep(10);
    }
    if (PeekMessageW(msg,root,0x2a3,0x2a3,1)) ExitProcess(79);
    query.flags = 0x40000000;
    if (!TrackMouseEvent(&query) || query.h || query.flags) ExitProcess(80);
    DestroyWindow(root);
    ExitProcess(0);
}
#endif

#ifdef TEST_PRINT
API H SendMessageW(H,U,H,H);
API H CreateCompatibleDC(H);
API H CreateDIBSection(H,const U *,U,U **,H,U);
API H SelectObject(H,H);
API U SetTextColor(H,U);
API U GetTextColor(H);
API int IntersectClipRect(H,int,int,int,int);
API int DeleteDC(H);

static void check_print(H root, H module, const W *name) {
    H edit = CreateWindowExW(0,(H)name,L"Grüße €",0x40000000,0,0,120,24,root,12,module,0);
    H dc = CreateCompatibleDC(0);
    U header[10] = {40,120,(U)-24,0x200001};
    U *bits = NULL;
    H bmp = CreateDIBSection(dc,header,0,&bits,0,0);
    if (!edit || !dc || !bmp || !bits || !SelectObject(dc,bmp) ||
        IntersectClipRect(dc,0,0,108,24) != 2) ExitProcess(81);
    SetTextColor(dc,0x123456);
    for (U i=0;i<120*24;i++) bits[i]=0x123456;
    SendMessageW(edit,0x317,dc,5);
    if (bits[0]!=0x123456) ExitProcess(82);
    for (U m=0x317; m<=0x318; ++m) {
        for (U i=0;i<120*24;i++) bits[i]=0x123456;
        SendMessageW(edit,m,dc,m==0x317 ? 12 : 0);
        U ink=0;
        for (U i=0;i<120*24;i++) {
            U rgb=bits[i]&0xffffff;
            if (i%120>=108) {
                if (rgb!=0x123456) ExitProcess(83);
            } else if (rgb==0x123456) ExitProcess(84);
            else if (rgb!=0xffffff) ink++;
        }
        if (ink<8 || ink>=108*24 || GetTextColor(dc)!=0x123456) ExitProcess(85);
    }
    if (!DeleteDC(dc) || !DeleteObject(bmp)) ExitProcess(86);
    DestroyWindow(edit);
}
#endif

#ifdef TEST_COMPOSITION
int _fltused = 0;
API H LoadLibraryA(const char *);
API void *GetProcAddress(H,const char *);
API U RoInitialize(U);
API void RoUninitialize(void);
API U RoActivateInstance(const void *, void **);
static void test_composition(H hwnd) {
    struct { U flags, length, opaque[2]; const W *name; } comp =
        {1, 33, {0, 0}, L"Windows.UI.Composition.Compositor"};
    static const U bridge_id[] = {0x29e691fa, 0x4dca4567, 0xf2d019b3, 0x0768eb07};
    static const U target_id[] = {0xa1bea8ba, 0x4663d726, 0x5e6b2981, 0xa6ff2779};
    static const U unknown[] = {0, 0, 0xc0, 0x46000000};
    typedef U (*Query)(void *, const void *, void **);
    typedef U (*Release)(void *);
    typedef U (*Create)(void *, H, int, void **);
    typedef U (*Thread)(void *, U);
    typedef U (*Top)(void *, unsigned char *);
    typedef U (*Root)(void *, void **);
    void *owner, *link, *target, *base, *same, *root;
    unsigned char top = 0;
    if (RoInitialize(0) > 1 || RoActivateInstance(&comp, &owner) ||
        (*(Query **)owner)[0](owner, bridge_id, &link)) ExitProcess(70);
    if ((*(Thread **)link)[4](link, GetCurrentThreadId()) ||
        (*(Thread **)link)[4](link, GetCurrentThreadId() + 1) != 0x8001010e ||
        (*(Create **)link)[3](link, 0, 1, &target) != 0x80070578 || target ||
        (*(Create **)link)[3](link, hwnd, 1, &target) || !target ||
        (*(Top **)target)[6](target, &top) || top != 1) ExitProcess(71);
    if ((*(Query **)target)[0](target, target_id, &base) ||
        (*(Query **)base)[0](base, unknown, &same) || same != target ||
        (*(Root **)base)[6](base, &root) || root) ExitProcess(72);
    static const U visual_id[] = {0x117e202d, 0x4c89a859, 0xaac23b87, 0xe3886756};
    typedef U (*Set)(void *, void *);
    typedef U (*Count)(void *, U *);
    typedef struct { float x, y; } Size;
    typedef U (*PutSize)(void *, Size);
    typedef U (*GetSize)(void *, Size *);
    void *box, *sprite, *list, *v, *leaf, *again;
    U count;
    Size size;
    if ((*(Root **)owner)[9](owner, &box) || (*(Root **)owner)[22](owner, &sprite) ||
        (*(Query **)box)[0](box, visual_id, &v) || (*(Query **)sprite)[0](sprite, visual_id, &leaf) ||
        (*(Root **)box)[6](box, &list) || (*(Set **)list)[9](list, leaf) ||
        (*(Count **)list)[6](list, &count) || count != 1 ||
        !(*(Set **)list)[9](list, v) || !(*(Set **)list)[9](list, leaf) ||
        (*(PutSize **)leaf)[36](leaf, (Size){28, 17}) ||
        (*(GetSize **)leaf)[35](leaf, &size) || size.x != 28 || size.y != 17 ||
        (*(Set **)base)[7](base, v) || (*(Root **)base)[6](base, &again) || again != v) ExitProcess(73);
    (*(Release **)again)[2](again);
    static const U visual2_id[] = {0x3052b611, 0x4c3e56c3, 0xe1f6f38b, 0x063f47ad};
    typedef struct { float x, y, z; } Offset;
    typedef U (*PutOffset)(void *, Offset);
    typedef U (*GetOffset)(void *, Offset *);
    Offset offset;
    void *layout;
    if ((*(Query **)v)[0](v, visual2_id, &layout) ||
        (*(GetSize **)layout)[10](layout, &size) || size.x || size.y ||
        (*(PutSize **)layout)[11](layout, (Size){1.0f, 0.5f}) ||
        (*(GetSize **)layout)[10](layout, &size) || size.x != 1.0f || size.y != 0.5f ||
        (*(PutOffset **)layout)[9](layout, (Offset){0, 0.25f, -1.0f}) ||
        (*(GetOffset **)layout)[8](layout, &offset) || offset.x || offset.y != 0.25f || offset.z != -1.0f ||
        (*(Query **)layout)[0](layout, unknown, &again) || again != box)
        ExitProcess(75);
    (*(Release **)again)[2](again);
    (*(Release **)layout)[2](layout);
    static const U object_id[] = {0xbcb4ad45, 0x45507609, 0x00164f93, 0xedfd682a};
    void *composition_object;
    if ((*(Query **)v)[0](v, object_id, &composition_object) ||
        (*(Root **)composition_object)[6](composition_object, &again) || again != owner)
        ExitProcess(76);
    (*(Release **)again)[2](again);
    (*(Release **)composition_object)[2](composition_object);
#ifdef TEST_SPRITES
    static const U brush_id[] = {0xab0d7608, 0x40e930c0, 0x0ab668b5, 0x46fbd16b};
    typedef U (*Brush)(void *, U, void **);
    typedef U (*Color)(void *, U);
    typedef U (*Opacity)(void *, float);
    void *brush, *base_brush;
    if ((*(Brush **)owner)[8](owner, 0x00ff00ff, &brush) ||
        (*(Query **)brush)[0](brush, brush_id, &base_brush) ||
        (*(Set **)sprite)[7](sprite, base_brush)) ExitProcess(77);
    Sleep(1800); // 28 x 17 green, one quarter down the child.
    if ((*(Opacity **)leaf)[23](leaf, 0.5f)) ExitProcess(78);
    Sleep(1800); // Blend green over red.
    if ((*(Color **)brush)[7](brush, 0xff0000ff)) ExitProcess(79);
    Sleep(1800); // A retained brush change blends blue over red.
    static const U comp2_id[] = {0x735081dc, 0x45da5e24, 0x2ce38fa3, 0xa0a949c3};
    static const U mask_id[] = {0x522cf09e, 0x4f41be6b, 0x22f949be, 0x4a1b476d};
    void *comp2, *masked, *overlay, *alpha, *mask;
    if ((*(Query **)owner)[0](owner, comp2_id, &comp2) ||
        (*(Root **)comp2)[13](comp2, &masked) || (*(Release **)comp2)[2](comp2) ||
        (*(Query **)masked)[0](masked, brush_id, &overlay) ||
        (*(Query **)overlay)[0](overlay, mask_id, &again) || again != masked ||
        !(*(Set **)masked)[7](masked, overlay)) ExitProcess(80);
    (*(Release **)again)[2](again);
    if ((*(Brush **)owner)[8](owner, 0xff00ff80, &alpha) ||
        (*(Query **)alpha)[0](alpha, brush_id, &mask) ||
        (*(Set **)masked)[7](masked, mask) || (*(Set **)masked)[9](masked, base_brush) ||
        (*(Root **)masked)[8](masked, &again) || again != base_brush ||
        (*(Set **)sprite)[7](sprite, overlay)) ExitProcess(81);
    (*(Release **)again)[2](again);
    (*(Release **)mask)[2](mask);
    (*(Release **)overlay)[2](overlay);
    Sleep(1800); // Half mask times half opacity yields quarter blue over red.
    if ((*(Color **)alpha)[7](alpha, 0xff00ff00)) ExitProcess(82);
    Sleep(1800); // Zero mask alpha reveals red, without repainting the child.
    static const U bridge[] = {0x25297d5c,0x4c9c3ad4,0x6ae3cfb5,0x30235138};
    static const U factory1[] = {0xbb12d362,0x4b9adaee,0xba141daa,0x1ffa1c40};
    static const U dxgi[] = {0x54ec77fa,0x44e61377,0xfd88328c,0x4cc8445f};
    static const U surface_id[] = {0x1527540d,0x47a642c7,0x8f6608a4,0xfb0da979};
    static const U draw_id[] = {0xfd04e6e3,0x4c3cfe0c,0x76a019ab,0xee76a501};
    static const U context_id[] = {0xe8f7fe7a,0x466d191c,0x569795ad,0x98a9bd78};
    typedef U (*CreateDevice)(void *,void *,void **);
    typedef U (*CreateSurface)(void *,Size,U,U,void **);
    typedef U (*Begin)(void *,void *,const U *,void **,U *);
    typedef void (*Clear)(void *,const float *);
    U (*d3d)(void *,U,H,U,const U *,U,U,void **,U *,void **) =
        GetProcAddress(LoadLibraryA("d3d11.dll"),"D3D11CreateDevice");
    U (*d2d)(U,const U *,const void *,void **) =
        GetProcAddress(LoadLibraryA("d2d1.dll"),"D2D1CreateFactory");
    void *dev, *factory, *dx, *device, *interop, *graphics, *drawing, *surface, *draw;
    if (!d3d || !d2d || d3d(NULL,5,0,0x20,NULL,0,7,&dev,NULL,NULL) ||
        d2d(0,factory1,NULL,&factory) || (*(Query **)dev)[0](dev,dxgi,&dx) ||
        (*(CreateDevice **)factory)[17](factory,dx,&device) ||
        (*(Query **)owner)[0](owner,bridge,&interop) ||
        (*(CreateDevice **)interop)[5](interop,device,&graphics) ||
        (*(CreateSurface **)graphics)[6](graphics,(Size){28,17},87,1,&drawing) ||
        (*(Query **)drawing)[0](drawing,surface_id,&surface) ||
        (*(Query **)drawing)[0](drawing,draw_id,&draw)) ExitProcess(83);
    void *image, *image_brush;
    if ((*(CreateDevice **)owner)[24](owner,surface,&image) ||
        (*(Root **)image)[12](image,&again) || again != surface ||
        (*(Query **)image)[0](image,brush_id,&image_brush) ||
        (*(Set **)masked)[7](masked,image_brush)) ExitProcess(84);
    (*(Release **)again)[2](again);
    (*(Release **)image_brush)[2](image_brush);
    (*(Release **)image)[2](image);
    for (U i = 0; i < 2; ++i) {
        U point[2];
        void *ctx;
        if ((*(Begin **)draw)[3](draw,NULL,context_id,&ctx,point)) ExitProcess(85);
        (*(Clear **)ctx)[47](ctx,(const float[]){0,1,0,i ? 1.0f : 0.5f});
        (*(Release **)ctx)[2](ctx);
        if ((*(Release **)draw)[4](draw)) ExitProcess(86);
        Sleep(1800); // The same surface masks blue first at half, then at full alpha.
    }
    void *objects[] = {draw,surface,drawing,graphics,interop,device,dx,factory,dev};
    for (U i = 0; i < sizeof objects/sizeof objects[0]; ++i) (*(Release **)objects[i])[2](objects[i]);
    (*(Release **)masked)[2](masked);
    (*(Release **)alpha)[2](alpha);
    (*(Release **)base_brush)[2](base_brush);
    (*(Release **)brush)[2](brush);
#endif
    if ((*(Set **)base)[7](base, NULL) || (*(Set **)list)[11](list, leaf) ||
        (*(Count **)list)[6](list, &count) || count) ExitProcess(74);
    (*(Release **)list)[2](list);
    (*(Release **)leaf)[2](leaf);
    (*(Release **)v)[2](v);
    (*(Release **)sprite)[2](sprite);
    (*(Release **)box)[2](box);
    if ((*(Release **)same)[2](same) != 2 || (*(Release **)base)[2](base) ||
        (*(Release **)target)[2](target) || (*(Release **)link)[2](link) ||
        (*(Release **)owner)[2](owner)) ExitProcess(72);
    RoUninitialize();
}
#endif

void mainCRTStartup(void) {
    H module = GetModuleHandleA(NULL);
    H wc[10] = {80, (H)proc, 0, module, 0, 0, 0, 0, (H)L"PaintTest", 0};
    U atom = RegisterClassExW(wc);
    H root = CreateWindowExW(0, atom, L"Paint", 0x90000000, 160, 160, 320, 100, 0, 0, module, 0);
    if (!atom || !root)
        ExitProcess(1);
#if defined(TEST_COMMA) || defined(TEST_CTRL)
#ifdef TEST_CTRL
    // A newer hidden top-level window must not override the focused queue.
    H helper = CreateWindowExW(0, atom, L"Helper", 0x80000000, 0, 0, 16, 16, 0, 0, module, 0);
    if (!helper) ExitProcess(96);
#endif
    key_probe(root);
#ifdef TEST_CTRL
    DestroyWindow(helper);
#endif
    DestroyWindow(root);
    ExitProcess(0);
#endif
#ifdef TEST_ALIGNED
    API H SendMessageW(H,U,H,H);
    static const W body[] = L"Select text across a wrapped line. Grüße, Straße, € und Öl.";
    H caption = CreateWindowExW(0, (H)L"EDIT", L"Überschrift", 0x50000845,
        10, 4, 300, 11, root, 21, module, 0);
    H body_edit = CreateWindowExW(0, (H)L"EDIT", body, 0x50000845,
        10, 22, 300, 76, root, 22, module, 0);
    if (!caption || !body_edit) ExitProcess(90);
    SendMessageW(body_edit, 0xb1, 7, 29);
    for (U i = 0; i < 2; ++i) {
        if (i && !MoveWindow(body_edit, 10, 22, 202, 76, 1)) ExitProcess(91);
        H message[6];
        for (U t = 0; t < 300; ++t) {
            if (PeekMessageW(message, 0, 0, 0, 1)) DispatchMessageW(message);
            Sleep(10);
        }
        W copy[128];
        if (SendMessageW(body_edit, 0xb0, 0, 0) != (7 | (29 << 16)) ||
            SendMessageW(body_edit, 13, 128, (H)copy) != sizeof(body)/sizeof(W) - 1)
            ExitProcess(92);
        for (U n = 0; n < sizeof(body)/sizeof(W); ++n)
            if (copy[n] != body[n]) ExitProcess(93);
    }
    DestroyWindow(root);
    ExitProcess(0);
#endif
#ifdef TEST_PRINT
    check_print(root,module,L"EDIT");
    check_print(root,module,L"RichEdit20W");
    check_print(root,module,L"RICHEDIT50W");
    DestroyWindow(root);
    ExitProcess(0);
#endif
#ifdef TEST_MOUSE
    check_tracking(root);
#endif
    // CW_USEDEFAULT resets child position and size pairs, including nonzero
    // values in the ignored y/height slots. The child remains resizable.
    host = CreateWindowExW(0, atom, NULL, 0x50000000, (int)0x80000000u, 42,
                           (int)0x80000000u, 73, root, 98, module, 0);
    if (!host) ExitProcess(9);
    int top_left[2] = {0, 0}, initial[4];
    if (!ClientToScreen(root, top_left) || !GetWindowRect(host, initial) ||
        initial[0] != top_left[0] || initial[1] != top_left[1] ||
        initial[2] != initial[0] || initial[3] != initial[1]) ExitProcess(99);
    U child_ex = 0;
#ifdef TEST_LAYER
    child_ex = 0x00280000;
#endif
    child = CreateWindowExW(child_ex, atom, NULL, 0x50000000, 0, 0, 0, 0, host, 99, module, 0);
    if (!child)
        ExitProcess(2);
#if defined(TEST_COMPOSITION) && !defined(TEST_SPRITES)
    test_composition(child);
    DestroyWindow(root);
    ExitProcess(0);
#endif
    int bounds[4];
    suppress = 1;
    if (!MoveWindow(host, 0, 0, 150, 70, 1) || changes != 1 || sizes || moves)
        ExitProcess(10);
    suppress = 0;
    if (!SetWindowPos(host, 0, 10, 10, 200, 80, 0x414) ||
        changes != 1 || sizes != 1 || moves != 1 ||
        !GetClientRect(child, bounds) || bounds[0] || bounds[1] || bounds[2] != 200 || bounds[3] != 80)
        ExitProcess(11);
    if (!MoveWindow(host, 10, 10, 200, 80, 1) || changes != 2 || sizes != 1 || moves != 1 ||
        !MoveWindow(host, 11, 10, 200, 80, 1) || sizes != 1 || moves != 2 ||
        !MoveWindow(host, 11, 10, 199, 80, 1) || sizes != 2 || moves != 2 ||
        !MoveWindow(host, 10, 10, 200, 80, 1) || sizes != 3 || moves != 3)
        ExitProcess(14);
    if (ChildWindowFromPoint(root, 0) != root ||
        ChildWindowFromPoint(root, (10ull << 32) | 10) != host ||
        ChildWindowFromPointEx(host, (79ull << 32) | 199, 7) != child ||
        ChildWindowFromPointEx(host, (79ull << 32) | 200, 7))
        ExitProcess(18);
    int pt[2] = {10, 10};
    if (!ClientToScreen(root, pt) ||
        WindowFromPoint(((uint64_t)(U)pt[1] << 32) | (U)pt[0]) != child ||
        WindowFromPoint(0x8000000080000000ull)) ExitProcess(23);
    int scroll[7] = {28, 6, 0, 0, 10, 47, 0}, lo, hi;
    if (!SetScrollRange(child, 1, -8, 41, 0) || SetScrollRange(child, 1, 42, 41, 0) ||
        SetScrollRange(child, 3, 0, 10, 0) || !GetScrollRange(child, 1, &lo, &hi) ||
        lo != -8 || hi != 41 || SetScrollInfo(child, 1, scroll, 0) != 32 ||
        SetScrollPos(child, 1, -20, 0) != 32 || GetScrollPos(child, 1) != -8 ||
        GetScrollPos(host, 1) || GetScrollPos(child, 0))
        ExitProcess(19);
    scroll[1] = 23;
    if (!GetScrollInfo(child, 1, scroll) || scroll[2] != -8 || scroll[3] != 41 ||
        scroll[4] != 10 || scroll[5] != -8 || scroll[6] != -8)
        ExitProcess(20);
    H dc = GetDC(child);
    if (!dc || !GetDeviceCaps(dc, 88) || !ReleaseDC(child, dc))
        ExitProcess(3);
    H msg[6];
    for (int i = 1; i <= 2; ++i) {
        if (!InvalidateRect(child, NULL, 0))
            ExitProcess(4);
        int attempts = 0;
        while (!PeekMessageW(msg, child, 15, 15, 1)) {
            if (++attempts == 32)
                ExitProcess(5);
        }
        DispatchMessageW(msg);
        if (paints != i)
            ExitProcess(7);
    }
    // Paint the parent for the first time after the red child. Its blue
    // frame should surround the child, never obscure the child pixels.
    if (!MoveWindow(child, 5, 6, 160, 54, 1)) ExitProcess(24);
    H blue = CreateSolidBrush(0xff0000);
    int parent_rect[4] = {0, 0, 200, 80};
    dc = GetDC(host);
    if (!dc || !blue || !FillRect(dc, parent_rect, blue) ||
        !DeleteObject(blue) || !ReleaseDC(host, dc)) ExitProcess(25);
    Sleep(2000);
#ifdef TEST_SPRITES
    test_composition(child);
    Sleep(1800); // Back to the original red GDI content.
    DestroyWindow(root);
    ExitProcess(0);
#endif
#ifdef TEST_LAYER
    U key, flags;
    unsigned char alpha;
    if (SetLayeredWindowAttributes(host, 0, 100, 2) || GetLastError() != 87 ||
        SetLayeredWindowAttributes(child, 0, 100, 0) || GetLastError() != 87 ||
        !SetLayeredWindowAttributes(child, 0, 128, 2) ||
        !GetLayeredWindowAttributes(child, &key, &alpha, &flags) ||
        alpha != 128 || flags != 2 || key) ExitProcess(60);
    Sleep(2000);  // Half red over blue.
    if (!SetLayeredWindowAttributes(child, 255, 0, 1)) ExitProcess(61);
    Sleep(2000);  // COLORREF red keyed out.
    if (!SetLayeredWindowAttributes(child, 0, 255, 2)) ExitProcess(62);
    Sleep(2000);  // Restore without drawing the source again.
    DestroyWindow(root);
    ExitProcess(0);
#endif
    for (U i = 0; i < 100 && GetActiveWindow() != root; ++i) Sleep(10);
    if (GetActiveWindow() != root || SetActiveWindow(root) != root ||
        SetActiveWindow(child) || GetLastError() != 1400 ||
        SetActiveWindow((H)-2) || GetLastError() != 1400 || GetActiveWindow() != root)
        ExitProcess(16);
    caller_tid = GetCurrentThreadId();
    U result = 1;
    H worker = CreateThread(NULL, 0, attach_probe, (void *)root, 0, NULL);
    if (!worker || WaitForSingleObject(worker, 5000) || !GetExitCodeThread(worker, &result) ||
        result || !CloseHandle(worker))
        ExitProcess(17);
    class_atom = atom;
    if (!EnumWindows(enumerate, root) || seen != 1 ||
        !EnumThreadWindows(GetCurrentThreadId(), enumerate, root) || seen != 2 ||
        !EnumChildWindows(root, enumerate, 1) || seen != 4 ||
        EnumChildWindows(root, enumerate, 0) || seen != 5 ||
        !EnumChildWindows(root, enumerate, 2) || seen != 6 ||
        !EnumChildWindows(host, enumerate, replacement) || seen != 7)
        ExitProcess(15);
    // Transfer an older child to a newer sibling. Its original parent
    // must no longer own it, including after destruction.
    H panel = CreateWindowExW(0, atom, NULL, 0x50000000, 220, 10, 90, 75,
                             root, 101, module, 0);
    int from[2] = {0, 0}, to[2] = {0, 0};
    if (!IsWindowVisible(replacement)) ExitProcess(38);
    ShowWindow(replacement, 0);
    if (IsWindowVisible(replacement) || (GetWindowLongPtrW(replacement, -16) & 0x10000000) ||
        !SetWindowPos(replacement, 0, 0, 0, 0, 0, 0x57) || !IsWindowVisible(replacement) ||
        !(GetWindowLongPtrW(replacement, -16) & 0x10000000) ||
        !SetWindowPos(replacement, 0, 0, 0, 0, 0, 0x97) || IsWindowVisible(replacement) ||
        (GetWindowLongPtrW(replacement, -16) & 0x10000000))
        ExitProcess(39);
    ShowWindow(replacement, 5);
    if (!IsWindowVisible(replacement)) ExitProcess(40);
    SetFocus(replacement);
    if (!panel || GetFocus() != replacement || !ClientToScreen(replacement, from) ||
        SetParent(replacement, panel) != host || GetParent(replacement) != panel ||
        !ClientToScreen(replacement, to) || from[0] != to[0] || from[1] != to[1] ||
        SetParent(panel, replacement) || GetParent(panel) != root ||
        !DestroyWindow(host) || GetFocus() != replacement ||
        !MoveWindow(replacement, 4, 5, 70, 32, 1)) ExitProcess(26);
    // Moving an ancestor must change the root-relative position of a
    // reparented child, even when the child receives no direct resize.
    int origin[2] = {0, 0};
    if (!ClientToScreen(root, origin) || !GetWindowRect(replacement, bounds) ||
        bounds[0] != origin[0]+224 || bounds[1] != origin[1]+15 ||
        bounds[2]-bounds[0] != 70 || bounds[3]-bounds[1] != 32 ||
        !MoveWindow(panel, 210, 8, 90, 75, 1)) ExitProcess(41);
    for (int i = 0; i < 32; ++i) {
        int p[2] = {1, 2};
        if (!ClientToScreen(replacement, p) || !GetWindowRect(replacement, bounds) ||
            bounds[0] != origin[0]+214 || bounds[1] != origin[1]+13 ||
            p[0] != bounds[0]+1 || p[1] != bounds[1]+2) ExitProcess(42);
    }
    if (!MoveWindow(panel, 220, 10, 90, 75, 1)) ExitProcess(43);
    dc = GetDC(replacement);
    H green = CreateSolidBrush(0xff00);
    if (!dc || !green || !FillRect(dc, parent_rect, green) || !DeleteObject(green) ||
        !ReleaseDC(replacement, dc)) ExitProcess(27);
#ifdef TEST_KEYBOARD
#ifdef TEST_CAPS_LOCK
    wait_caps(1);
    wait_caps(0);
#endif
#ifdef TEST_UNICODE
    unicode_probe(replacement);
#endif
    key_probe(replacement);
#else
    Sleep(2000);
#endif
    if (!DestroyWindow(panel) || GetParent(replacement) || GetFocus() == replacement ||
        GetDC(replacement) || IsWindowVisible(replacement)) ExitProcess(28);
#ifdef TEST_KEYBOARD
    key_probe(root);
#endif
    DestroyWindow(root);
    ExitProcess(0);
}
