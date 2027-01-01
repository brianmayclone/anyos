// SPDX-License-Identifier: MIT
// Test the public MSAA PE32 and Win64 ABIs without using WXE implementation headers.
#include <stddef.h>
#include <stdint.h>
typedef uint32_t U;
typedef uintptr_t H;
typedef uint16_t W;
typedef struct { U a; W b, c; unsigned char d[8]; } Guid;
typedef struct {
    W type, reserved[3];
    union { uint64_t bits; int number; W *text; struct { void *value, *info; } record; };
} Variant;
typedef struct { const void *const *vt; } Object;
#define API __declspec(dllimport) __stdcall
API __declspec(noreturn) void ExitProcess(U);
API U CoInitializeEx(void *, U);
API void CoUninitialize(void);
API U CoCreateInstance(const Guid *, void *, U, const Guid *, Object **);
API void CoTaskMemFree(void *);
API W *SysAllocStringLen(const W *, U);
API U SysStringLen(const W *);
API void SysFreeString(W *);
API H GetModuleHandleA(const char *);
API void *GetProcAddress(H, const char *);
API H LoadLibraryW(const W *);
API W RegisterClassExW(const void *);
API H CreateWindowExW(U, H, const W *, U, int, int, int, int, H, H, H, H);
API H DefWindowProcW(H, U, H, H);
API int DestroyWindow(H);
API U AccessibleObjectFromWindow(H, U, const Guid *, Object **);
API U CreateStdAccessibleObject(H, U, const Guid *, Object **);
API intptr_t LresultFromObject(const Guid *, H, Object *);
API U ObjectFromLresult(intptr_t, const Guid *, H, Object **);
API U WindowFromAccessibleObject(Object *, H *);

#define SLOT(o,i,...) ((U(__stdcall *)(Object *, ##__VA_ARGS__))((o)->vt[(i)]))
static U release(Object *o) { return SLOT(o, 2)(o); }
static H __stdcall proc(H hwnd, U message, H w, H l) {
    return message == 0x81 ? 1 : DefWindowProcW(hwnd, message, w, l);
}
static const Guid cls = {0xb5f8350b, 0x0548, 0x48b1, {0xa6,0xee,0x88,0xbd,0x00,0xb4,0xa5,0xe7}};
static const Guid props = {0x6e26e776, 0x04f0, 0x495d, {0x80,0xe4,0x33,0x30,0x35,0x2e,0x31,0x69}};
static const Guid accessible = {0x618736e0, 0x3c3d, 0x11cf, {0x81,0x0c,0x00,0xaa,0x00,0x38,0x9b,0x71}};
static const Guid unknown = {0, 0, 0, {0xc0, [7] = 0x46}};
static const Guid name = {0x608d3df8, 0x8128, 0x4aa7, {0xa4,0x28,0xf5,0x5e,0x49,0x26,0x72,0x91}};
static const Guid role = {0xcb905ff2, 0x7bd1, 0x4c05, {0xb3,0xc8,0xe6,0xc2,0x41,0x36,0x4d,0x70}};
static const U CLIENT = (U)-4, INVALID = 0x80070057u;

// A WM_GETOBJECT reply is good for one retrieval. Even if its slot is
// reused, the old reply must not consume the next window's reference.
static int replies(Object *parent, H hwnd, Object *child, H link) {
    H window = 0;
    Object *view = NULL;
    intptr_t first = LresultFromObject(&accessible, 0, parent);
    if (first <= 0 || ObjectFromLresult(first, &accessible, 0, &view) || !view ||
        WindowFromAccessibleObject(view, &window) || window != hwnd)
        return 21;
    release(view);
    intptr_t next = LresultFromObject(&accessible, 0, child);
    if (next <= 0) return 22;
    view = parent;
    if ((int32_t)ObjectFromLresult(first, &accessible, 0, &view) >= 0 || view)
        return 23;
    if (ObjectFromLresult(next, &accessible, 0, &view) || !view ||
        WindowFromAccessibleObject(view, &window) || window != link)
        return 24;
    release(view);
    view = child;
    if ((int32_t)ObjectFromLresult(next, &accessible, 0, &view) >= 0 || view)
        return 25;
    return 0;
}

static int run(void) {
    Object *s = NULL, *a = NULL;
    if (CoCreateInstance(&cls, NULL, 3, &props, &s) != 0x800401f0 || s || CoInitializeEx(NULL, 2))
        return 1;
    if (CoCreateInstance(&cls, NULL, 3, &accessible, &s) != 0x80004002 || s ||
        CoCreateInstance(&cls, (void *)1, 3, &props, &s) != 0x80040110 || s ||
        CoCreateInstance(&cls, NULL, 3, &props, &s) || !s)
        return 2;
    Object *identity = NULL;
    if (SLOT(s,0,const Guid *,Object **)(s, &unknown, &identity) || identity != s ||
        release(identity) != 1 || SLOT(s,0,const Guid *,Object **)(s, &accessible, &identity) != 0x80004002 ||
        identity)
        return 16;
    H module = GetModuleHandleA(NULL);
#ifdef _WIN64
    H wc[10] = {80, (H)proc, 0, module, 0, 0, 0, 0, (H)L"MsaaTest", 0};
#else
    U wc[12] = {48, 0, (U)proc, 0, 0, module, 0, 0, 0, 0, (U)L"MsaaTest", 0};
#endif
    U atom = RegisterClassExW(wc);
    H h = CreateWindowExW(0, atom, L"test", 0x90000000, 0, 0, 240, 100, 0, 0, module, 0);
    if (!atom || !h)
        return 3;
    H oleacc = LoadLibraryW(L"oleacc.dll");
    if (!oleacc || !GetProcAddress(oleacc, "AccessibleObjectFromWindow") ||
        AccessibleObjectFromWindow(h, CLIENT, &accessible, &a) || !a)
        return 4;
#ifdef _WIN64
    H uia = LoadLibraryW(L"UIAutomationCore.DLL");
    int (*listening)(void) = uia ? GetProcAddress(uia, "UiaClientsAreListening") : NULL;
    if (!listening || listening())
        return 30;
#endif
    void *bytes = NULL;
    U size, oo, oc;
    H oh = UINTPTR_MAX;
#ifdef _WIN64
    if (SLOT(s,10,H,U,U,void **,U *)(s, h | (1ull << 32), CLIENT, 9, &bytes, &size) != INVALID || bytes)
        return 18;
#endif
    if (SLOT(s,10,H,U,U,void **,U *)(s, h, CLIENT, 9, &bytes, &size) || !bytes || !size ||
        SLOT(s,11,void *,U,H *,U *,U *)(s, bytes, size, &oh, &oo, &oc) || oh != h || oo != CLIENT || oc != 9 ||
        SLOT(s,11,void *,U,H *,U *,U *)(s, bytes, size - 1, &oh, &oo, &oc) != INVALID)
        return 5;
    Variant me = {.type = 3}, child = {.type = 3, .number = 9};
    W input[] = L"Label", *out;
    if (SLOT(s,7,H,U,U,Guid,W *)(s, h, CLIENT, 0, name, input))
        return 6;
    // Unsupported property servers must reject the call and balance the stack.
    if (SLOT(s,8,H,U,U,const Guid *,int,void *,U)(s, h, CLIENT, 0, &name, 1, NULL, 0) != 0x80004001)
        return 17;
    input[0] = 'Z';
    if (SLOT(a,10,Variant,W **)(a, me, &out) || SysStringLen(out) != 5 || out[0] != 'L')
        return 7;
    SysFreeString(out);
    if (SLOT(a,10,Variant,W **)(a, child, &out) != 1 || out)
        return 8;
    Variant text = {.type = 8, .text = SysAllocStringLen(L"x\0y", 3)};
    if (!text.text || SLOT(s,3,void *,U,Guid,Variant)(s, bytes, size, name, text))
        return 9;
    SysFreeString(text.text);
    Variant value = {.type = 3, .number = 43}, result;
    if (SLOT(s,6,H,U,U,Guid,Variant)(s, h, CLIENT, 9, role, value) ||
        SLOT(s,6,H,U,U,Guid,Variant)(s, h, CLIENT, 9, name, value) != INVALID ||
        SLOT(s,6,H,U,U,Guid,Variant)(s, h, CLIENT, 9, cls, value) != INVALID ||
        SLOT(s,6,H,U,U,Guid,Variant)(s, 0, CLIENT, 9, role, value) != INVALID ||
        SLOT(a,13,Variant,Variant *)(a, child, &result) || result.type != 3 || result.number != 43)
        return 10;
    if (release(s) || CoCreateInstance(&cls, NULL, 3, &props, &s) || !s)
        return 11;
    Guid mixed[2] = {name, cls};
    if (SLOT(s,9,H,U,U,Guid *,int)(s, h, CLIENT, 9, mixed, 2) != INVALID ||
        SLOT(a,10,Variant,W **)(a, child, &out) || SysStringLen(out) != 3 || out[1] || out[2] != 'y')
        return 12;
    SysFreeString(out);
    if (SLOT(s,5,void *,U,const Guid *,int)(s, bytes, size, &name, 1) ||
        SLOT(s,9,H,U,U,const Guid *,int)(s, h, CLIENT, 9, &name, 1) ||
        SLOT(a,10,Variant,W **)(a, child, &out) != 1 || out ||
        SLOT(a,10,Variant,W **)(a, me, &out) || SysStringLen(out) != 5)
        return 13;
    SysFreeString(out);
    H link = CreateWindowExW(0, (H)L"SysLink", L"Accessible text", 0x50010001,
                             8, 8, 180, 34, h, 99, module, 0);
    Object *child_view = NULL;
    if (!link || AccessibleObjectFromWindow(link, CLIENT, &accessible, &child_view) ||
        SLOT(s,7,H,U,U,Guid,W *)(s, link, CLIENT, 0, name, L"Link") ||
        SLOT(child_view,10,Variant,W **)(child_view, me, &out) || SysStringLen(out) != 4)
        return 19;
    SysFreeString(out);
    int status = replies(a, h, child_view, link);
    if (status) return status;
    if (!DestroyWindow(link) || SLOT(child_view,10,Variant,W **)(child_view, me, &out) != INVALID || out)
        return 20;
    oh = UINTPTR_MAX;
    if ((int32_t)WindowFromAccessibleObject(child_view, &oh) >= 0 || oh)
        return 26;
    H replacement = CreateWindowExW(0, (H)L"SysLink", L"New link", 0x50010001,
                                    8, 8, 180, 34, h, 99, module, 0);
    Object *fresh = NULL;
    if (!replacement || CreateStdAccessibleObject(replacement, CLIENT, &accessible, &fresh) || !fresh ||
        WindowFromAccessibleObject(fresh, &oh) || oh != replacement)
        return 27;
    if ((int32_t)WindowFromAccessibleObject(child_view, &oh) >= 0 || oh ||
        SLOT(child_view,10,Variant,W **)(child_view, me, &out) != INVALID || out)
        return 28;
    if (release(fresh) || release(child_view) || !DestroyWindow(replacement))
        return 29;
    if (!DestroyWindow(h) || SLOT(a,10,Variant,W **)(a, me, &out) != INVALID || out ||
        SLOT(s,11,void *,U,H *,U *,U *)(s, bytes, size, &oh, &oo, &oc) != INVALID)
        return 14;
    CoTaskMemFree(bytes);
    if (release(a) || release(s))
        return 15;
    CoUninitialize();
    return 0;
}

void mainCRTStartup(void) { ExitProcess(run()); }
