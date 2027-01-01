// SPDX-License-Identifier: MIT
// Reentrant child teardown while its parent handles WM_DESTROY.
#include <stdint.h>
#include <stddef.h>
typedef uint32_t U;
typedef uint16_t W;
typedef uintptr_t H;
#define API __declspec(dllimport) __stdcall
typedef intptr_t (__stdcall *Proc)(H, U, uintptr_t, intptr_t);
typedef struct { U size, style; Proc proc; int extra, window_extra; H instance, icon, cursor, brush; const W *menu, *name; H small; } Class;
API void ExitProcess(U);
API H GetModuleHandleW(const W *);
API uint16_t RegisterClassExW(const Class *);
API H CreateWindowExW(U, const W *, const W *, U, int, int, int, int, H, H, H, void *);
API int DestroyWindow(H);
API int IsWindow(H);
API H SetParent(H,H);
API H GetParent(H);
API U GetLastError(void);
API intptr_t DefWindowProcW(H, U, uintptr_t, intptr_t);
API void Sleep(U);
API H SetTimer(H, H, U, H);
typedef struct { H hwnd; U message; H wParam; intptr_t lParam; U time; int x,y; U private_data; } MSG;
API int PeekMessageW(MSG *, H, U, U, U);
enum { WM_DESTROY=2, WM_NCDESTROY=130, WM_TIMER=275, PM_REMOVE=1, WS_CHILD=0x40000000, WS_POPUP=0x80000000u };
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
static H parent, child;
static int destroyed, released;
static intptr_t __stdcall proc(H h, U m, H w, intptr_t l) {
    if (m == WM_DESTROY && h == parent) {
        CHECK(DestroyWindow(child));
        CHECK(destroyed == 1 && released == 1 && !IsWindow(child));
    }
    if (h == child && m == WM_DESTROY) ++destroyed;
    if (h == child && m == WM_NCDESTROY) ++released;
    return DefWindowProcW(h,m,w,l);
}
void mainCRTStartup(void) {
    H self = GetModuleHandleW(NULL);
    Class c = {.size = sizeof(Class), .proc = proc, .instance = self, .name = L"ChildTimer"};
    CHECK(RegisterClassExW(&c));
    for (int whole = 0; whole <= 1; whole++) {
        H root = CreateWindowExW(0,c.name,L"",WS_POPUP,10,10,150,100,0,0,self,NULL);
        CHECK(root);
        parent = CreateWindowExW(0,c.name,L"",WS_CHILD,0,0,60,30,root,0,self,NULL);
        CHECK(parent);
        child = CreateWindowExW(0,c.name,L"",WS_CHILD,0,0,0,0,parent,0,self,NULL);
        CHECK(child);
        destroyed = released = 0;
        H old = SetParent(child,0);
        U error = GetLastError();
        if (!old) CHECK(error==50 && GetParent(child)==parent);
        else CHECK(old==parent && !GetParent(child));
        CHECK(SetTimer(child, 431, 30, 0));
        CHECK(DestroyWindow(whole ? root : parent));
        CHECK(destroyed == 1 && released == 1);
        Sleep(100);
        MSG msg;
        while (PeekMessageW(&msg,0,WM_TIMER,WM_TIMER,PM_REMOVE))
            CHECK(msg.hwnd != child || msg.wParam != 431);
        if (!whole) CHECK(DestroyWindow(root));
    }
    ExitProcess(0);
}
