// SPDX-License-Identifier: MIT
// Classes that programs derive from the native controls, wide and ANSI: extra
// bytes, own procedure, messages from creation to the end, subclassing. The exit
// code is 0, or ten times the number of the line plus the number of the control.
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
typedef uintptr_t H;
#define API __declspec(dllimport)
#define C __stdcall
typedef H(C *Proc)(H, U, H, H);
typedef struct {
    U style;
    Proc proc;
    int cls, wnd;
    H inst, icon, cursor, brush;
    const void *menu, *name;
} WC;
typedef struct {
    U size, style;
    Proc proc;
    int cls, wnd;
    H inst, icon, cursor, brush;
    const void *menu, *name;
    H small;
} WX;
API void C ExitProcess(U);
API H C GetModuleHandleW(const W *);
API int C GetClassInfoW(H, const void *, WC *);
API int C GetClassInfoA(H, const void *, WC *);
API int C GetClassInfoExW(H, const void *, WX *);
API W C RegisterClassW(const WC *);
API W C RegisterClassA(const WC *);
API H C CreateWindowExW(U, const void *, const void *, U, int, int, int, int, H, H, H, void *);
API H C CreateWindowExA(U, const void *, const void *, U, int, int, int, int, H, H, H, void *);
API H C SendMessageW(H, U, H, H);
API H C SendMessageA(H, U, H, H);
API H C CallWindowProcW(Proc, H, U, H, H);
API H C CallWindowProcA(Proc, H, U, H, H);
API H C DefWindowProcW(H, U, H, H);
#ifdef _M_IX86
API H C GetDlgItem(H, int);
#endif
API int C GetClassNameW(H, W *, int);
API int C DestroyWindow(H);
API int C IsWindow(H);
API int C UpdateWindow(H);
API int C InvalidateRect(H, const void *, int);
API int C ValidateRect(H, const void *);
API int C SetWindowPos(H, H, int, int, int, int, U);
#ifdef _WIN64
API H C SetWindowLongPtrW(H, int, H);
API H C GetWindowLongPtrW(H, int);
#else
#define SetWindowLongPtrW SetWindowLongW
#define GetWindowLongPtrW GetWindowLongW
API H C SetWindowLongW(H, int, H);
API H C GetWindowLongW(H, int);
#endif
#define K(x)                                                                                                                     \
    if (!(x)) ExitProcess(__LINE__ * 10 + (kind))
static int kind;
static Proc base[2];
static int depth, create, nc, gone, ncgone, sized, placed, own;
static H seen;
static H C mine(H h, U m, H w, H l) {
    if (m == 0x81) nc++;
    if (m == 1) create++;
    if (m == 2) gone++;
    if (m == 0x82) ncgone++;
    if (m == 5) sized++;
    if (m == 0x47) placed++;
    if (m == 0x8001) {
        own++;
        return w + l;
    }
    seen = h;
    K(++depth < 20);
    H result = CallWindowProcW(base[0], h, m, w, l);
    --depth;
    return result;
}
#ifdef _WIN64
static int drawn;
static H own_dc;
static H C label(H h, U m, H w, H l) {
    if (m == 15) return drawn++, own_dc = w, ValidateRect(h, 0), 0;
    K(++depth < 20);
    H result = CallWindowProcW(base[0], h, m, w, l);
    --depth;
    return result;
}
#endif
static H C minea(H h, U m, H w, H l) { return CallWindowProcA(base[1], h, m, w, l); }
static Proc before;
static int front;
static H C sub(H h, U m, H w, H l) {
    front++;
    return CallWindowProcW(before, h, m, w, l);
}
void mainCRTStartup(void) {
    static const W *n[] = {L"BUTTON", L"Edit", L"STATIC", L"ListBox", L"ComboBox"};
    static const char *na[] = {"BUTTON", "Edit", "STATIC", "ListBox", "ComboBox"};
    static const W *own_n[] = {L"TB", L"TE", L"TS", L"TL", L"TC"};
    static const char *own_a[] = {"AB", "AE", "AS", "AL", "AC"};
    static const U st[] = {2, 0, 0, 1, 3};
    H me = GetModuleHandleW(0);
    WC p = {0};
    p.proc = DefWindowProcW;
    p.inst = me;
    p.name = L"Par";
    RegisterClassW(&p);
    for (kind = 0; kind < 5; kind++) {
        H par = CreateWindowExW(0, L"Par", L"", 0x80000000, 0, 0, 300, 300, 0, 0, me, 0);
        K(par);
        WC c = {0}, a = {0};
        WX x = {sizeof(WX)};
        K(GetClassInfoW(me, n[kind], &c) && c.proc && c.wnd >= (int)sizeof(H));
        K(GetClassInfoExW(0, n[kind], &x) && x.proc == c.proc && x.wnd == c.wnd);
        K(GetClassInfoA(0, na[kind], &a) && a.proc);
        K(GetClassInfoW(0, n[kind], &c));
        base[0] = c.proc;
        c.proc = mine;
        c.inst = me;
        c.name = own_n[kind];
        c.wnd += sizeof(H);
        c.style &= ~0x4000u;
        K(RegisterClassW(&c));
        create = nc = gone = ncgone = sized = placed = own = 0;
        H h = CreateWindowExW(0, own_n[kind], L"Hallo", 0x40000000 | st[kind], 5, 6, 70, 80, par, 7, me, 0);
        K(h);
        K(nc == 1 && create == 1);
        K(sized);
        W t[40];
        K(GetClassNameW(h, t, 40) == 2 && t[0] == 'T');
        K(GetWindowLongPtrW(h, -4) == (H)mine);
        K(GetWindowLongPtrW(h, -12) == 7);
        K(SendMessageW(h, 0x8001, 3, 4) == 7 && own == 1);
        SetWindowLongPtrW(h, c.wnd - sizeof(H), (H)0x1234567);
        K(GetWindowLongPtrW(h, c.wnd - sizeof(H)) == 0x1234567);
        if (kind == 0) {
            SendMessageW(h, 0xf1, 1, 0);
            K(SendMessageW(h, 0xf0, 0, 0) == 1);
        }
        if (kind < 3) {
            K(SendMessageW(h, 0xd, 40, (H)t) == 5 && t[4] == 'o');
        }
        if (kind == 3) {
            K((int)SendMessageW(h, 0x180, 0, (H)L"x") == 0 && SendMessageW(h, 0x18b, 0, 0) == 1);
        }
        if (kind == 4) {
            K((int)SendMessageW(h, 0x143, 0, (H)L"x") == 0 && SendMessageW(h, 0x146, 0, 0) == 1);
        }
        int s0 = sized;
        K(SetWindowPos(h, 0, 9, 9, 50, 60, 0x14));
        K(placed && sized == s0 + 1);
        before = (Proc)SetWindowLongPtrW(h, -4, (H)sub);
        K(before == mine);
        front = 0;
        K(SendMessageW(h, 0x8001, 1, 1) == 2 && front == 1);
        K(SetWindowLongPtrW(h, -4, (H)before) == (H)sub);
        K(DestroyWindow(h));
        K(gone == 1 && ncgone == 1 && !IsWindow(h));
        h = CreateWindowExW(0, own_n[kind], L"", 0x40000000 | st[kind], 5, 6, 70, 80, par, 7, me, 0);
        K(h && nc == 2 && create == 2);
        H plain = CreateWindowExW(0, n[kind], L"Text", 0x40000000 | st[kind], 5, 6, 70, 80, par, 8, me, 0);
        K(plain);
        {
            before = (Proc)SetWindowLongPtrW(plain, -4, (H)sub);
            K(before);
            front = 0;
            if (kind < 3) K(SendMessageW(plain, 0xd, 40, (H)t) == 4 && front == 1);
            SetWindowLongPtrW(plain, -4, (H)before);
        }
        // Delphi uses the handle as the identifier.
        K(SetWindowLongPtrW(plain, -12, plain) == 8 && GetWindowLongPtrW(plain, -12) == plain);
#ifdef _M_IX86
        K(GetDlgItem(par, (int)plain) == plain && !GetDlgItem(par, 8) && GetDlgItem(par, 7) == h);
#endif
        base[1] = a.proc;
        a.proc = minea;
        a.inst = me;
        a.name = own_a[kind];
        a.style &= ~0x4000u;
        K(RegisterClassA(&a));
        H ha = CreateWindowExA(0, own_a[kind], "Hallo", 0x40000000 | st[kind], 5, 6, 70, 80, par, 9, me, 0);
        K(ha);
        if (kind < 3) {
            char q[20];
            K(SendMessageA(ha, 0xd, 20, (H)q) == 5 && q[4] == 'o');
        }
        if (kind == 3) {
            char q[20];
            K((int)SendMessageA(ha, 0x180, 0, (H) "abc") == 0 && SendMessageA(ha, 0x189, 0, (H)q) == 3 && q[2] == 'c');
        }
        if (kind == 4) {
            char q[20];
            K((int)SendMessageA(ha, 0x143, 0, (H) "abc") == 0 && SendMessageA(ha, 0x148, 0, (H)q) == 3 && q[2] == 'c');
        }
        K(DestroyWindow(par));
        K(gone == 2 && ncgone == 2 && !IsWindow(h) && !IsWindow(ha));
    }
    // A field may start with a long text, such as the details of an error.
    static unsigned short text[6001];
    for (int i = 0; i < 6000; ++i) text[i] = i % 60 == 59 ? ' ' : 'a' + i % 26;
    H page = CreateWindowExW(0, L"Par", L"", 0x80000000, 0, 0, 300, 300, 0, 0, me, 0);
    H field = CreateWindowExW(0x200, L"EDIT", text, 0x40200044, 0, 0, 200, 100, page, 5, me, 0);
    K(page && field && SendMessageW(field, 0xe, 0, 0) == 6000); // WM_GETTEXTLENGTH
    K(DestroyWindow(page));
#ifdef _WIN64 // PE32 still shows these controls itself, #3202
    // Windows Forms draws its labels itself.
    WC own_label = {0};
    K(GetClassInfoW(0, L"STATIC", &own_label));
    base[0] = own_label.proc;
    own_label.proc = label;
    own_label.inst = me;
    own_label.name = L"TD";
    K(RegisterClassW(&own_label));
    page = CreateWindowExW(0, L"Par", L"", 0x90000000, 0, 0, 300, 300, 0, 0, me, 0);
    field = CreateWindowExW(0, L"TD", L"Name", 0x5000000d, 0, 0, 200, 30, page, 5, me, 0); // SS_OWNERDRAW
    K(page && field && UpdateWindow(field) && drawn);
    W name[8];
    K(SendMessageW(field, 0xd, 8, (H)name) == 4 && name[3] == 'e');
    // It also draws its buttons, when the parent leaves WM_DRAWITEM alone.
    K(GetClassInfoW(0, L"BUTTON", &own_label));
    base[0] = own_label.proc;
    own_label.proc = label;
    own_label.inst = me;
    own_label.name = L"TO";
    K(RegisterClassW(&own_label));
    H check = CreateWindowExW(0, L"TO", L"Check", 0x5000000b, 0, 40, 100, 30, page, 6, me, 0); // BS_OWNERDRAW
    drawn = 0;
    K(check && UpdateWindow(page) && drawn && own_dc);
    drawn = 0;
    K(InvalidateRect(check, 0, 0) && UpdateWindow(page) && drawn);
    K(DestroyWindow(page) && !IsWindow(field) && !IsWindow(check));
#endif
#ifdef _WIN64 // GetClassInfo of PE32 does not know them yet, #3202
    // Windows Forms derives its tooltips, which are owned popups and no children.
    kind = 5;
    H top = CreateWindowExW(0, L"Par", L"", 0x80000000, 0, 0, 300, 300, 0, 0, me, 0);
    WC tip = {0};
    K(top && GetClassInfoW(0, L"tooltips_class32", &tip) && tip.proc);
    base[0] = tip.proc;
    tip.proc = mine;
    tip.inst = me;
    tip.name = L"TT";
    K(RegisterClassW(&tip));
    for (int i = 0; i < 2; ++i) {
        create = nc = depth = 0;
        H h = CreateWindowExW(8, L"TT", 0, 0x80000003, 0, 0, 0, 0, top, 0, me, 0);
        K(h && nc >= 1 && create == 1);
        SendMessageW(h, 0x418, 0, 300); // TTM_SETMAXTIPWIDTH
        K(!depth && !SendMessageW(h, 0x40d, 0, 0)); // TTM_GETTOOLCOUNT
        K(DestroyWindow(h) && !IsWindow(h));
    }
#endif
    ExitProcess(0);
}
