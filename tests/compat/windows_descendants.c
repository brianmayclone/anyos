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
API int IsChild(H, H);

#ifdef _WIN64
API U OleInitialize(void *);
API void OleUninitialize(void);
API U RegisterDragDrop(H, void *);
API U RevokeDragDrop(H);
static U refs = 1;
static U retain(void *self) { (void)self; return ++refs; }
static U release(void *self) { (void)self; return --refs; }
static void check_drop_targets(H parent, H child) {
    static const void *methods[] = { NULL, retain, release };
    const void **target = methods;
    if (RegisterDragDrop(parent, &target) != 0x8007000e || OleInitialize(NULL) ||
        RegisterDragDrop(0, &target) != 0x80040102 || RegisterDragDrop(parent, &target) ||
        refs != 2 || RegisterDragDrop(parent, &target) != 0x80040101 || refs != 2 ||
        RegisterDragDrop(child, &target) || refs != 3 || RevokeDragDrop(parent) || refs != 2 ||
        RevokeDragDrop(parent) != 0x80040100 || RevokeDragDrop(0) != 0x80040102 ||
        OleInitialize(NULL) != 1) ExitProcess(61);
    OleUninitialize();
    if (refs != 2) ExitProcess(62);
    OleUninitialize();
    if (refs != 1) ExitProcess(63);
}
#endif

static H __stdcall proc(H hwnd, U message, H w, H l) {
    return message == 0x81 ? 1 : DefWindowProcW(hwnd, message, w, l);
}
void mainCRTStartup(void) {
    H module = GetModuleHandleA(NULL);
#ifdef _WIN64
    H wc[10] = {80, (H)proc, 0, module, 0, 0, 0, 0, (H)L"Descendants", 0};
#else
    U wc[12] = {48, 0, (U)proc, 0, 0, module, 0, 0, 0, 0, (U)L"Descendants", 0};
#endif
    U atom = RegisterClassExW(wc);
    H root = CreateWindowExW(0, atom, L"Root", 0x90000000, 0, 0, 320, 100, 0, 0, module, 0);
    if (!atom || !root)
        ExitProcess(1);
    H first = CreateWindowExW(0, atom, NULL, 0x50000000, 0, 0, 200, 80, root, 1, module, 0);
    H second = CreateWindowExW(0, atom, NULL, 0x50000000, 10, 10, 200, 80, root, 2, module, 0);
    H leaf = CreateWindowExW(0, atom, NULL, 0x50000000, 0, 0, 40, 20, first, 3, module, 0);
    if (!first || !second || !leaf)
        ExitProcess(2);
#ifdef _WIN64
    check_drop_targets(root, first);
#endif
    if (!IsChild(root, first) || !IsChild(first, leaf) || !IsChild(root, leaf))
        ExitProcess(3);
    if (IsChild(first, first) || IsChild(first, second) || IsChild(second, leaf) ||
        IsChild(first, root) || IsChild(0, leaf) || IsChild(root, UINT32_MAX))
        ExitProcess(4);
#ifdef _WIN64
    H popup = CreateWindowExW(0, atom, L"Popup", 0x80000000, 0, 0, 80, 60, root, 0, module, 0);
    if (!popup || IsChild(root, popup))
        ExitProcess(5);
    DestroyWindow(popup);
#endif
    if (!DestroyWindow(first) || IsChild(root, first) || IsChild(root, leaf) || !IsChild(root, second))
        ExitProcess(6);
    DestroyWindow(root);
    ExitProcess(0);
}
