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
API H SendMessageW(H, U, H, H);
API int DestroyWindow(H);
API int GetClientRect(H, int *);
API H GetDC(H);
API int ReleaseDC(H, H);

static H __stdcall proc(H hwnd, U message, H w, H l) {
    return message == 0x81 ? 1 : DefWindowProcW(hwnd, message, w, l);
}
API H LoadLibraryA(const char *);
API void *GetProcAddress(H, const char *);
API H WindowFromDC(H);
API int ChoosePixelFormat(H, const void *);
API int DescribePixelFormat(H, int, U, void *);
API int SetPixelFormat(H, int, const void *);
API int GetPixelFormat(H);
API int SwapBuffers(H);
API U GetPixel(H, int, int);
API void Sleep(U);
int _fltused;

void mainCRTStartup(void) {
    H module = GetModuleHandleA(NULL);
    H driver = LoadLibraryA("opengl32.dll");
    if (!driver)
        ExitProcess(1);
    H (*create)(H) = GetProcAddress(driver, "wglCreateContext");
    int (*current)(H, H) = GetProcAddress(driver, "wglMakeCurrent");
    int (*release)(H) = GetProcAddress(driver, "wglDeleteContext");
    void (*color)(float, float, float, float) = GetProcAddress(driver, "glClearColor");
    void (*clear)(U) = GetProcAddress(driver, "glClear");
    void (*readback)(int, int, int, int, U, U, void *) = GetProcAddress(driver, "glReadPixels");
    if (!create || !current || !release || !color || !clear || !readback)
        ExitProcess(2);
    H wc[10] = {80 | ((H)0x20 << 32), (H)proc, 0, module, 0, 0, 0, 0, (H)L"WXEGL", 0};
    W atom = RegisterClassExW(wc);
    H h = CreateWindowExW(0, atom, L"WXE OpenGL", 0x90000000, 50, 60, 320, 200, 0, 0, module, 0);
    H dc = GetDC(h);
    if (!atom || !h || !dc || WindowFromDC(dc) != h)
        ExitProcess(3);
    static unsigned char pfd[40] = {40, 0, 1, 0, 0x25, 0, 0, 0, 0, 24};
    int format = ChoosePixelFormat(dc, pfd);
    if (format <= 0) ExitProcess(4);
    if (DescribePixelFormat(dc, format, sizeof pfd, pfd) < format)
        ExitProcess(5);
    if (!SetPixelFormat(dc, format, pfd)) ExitProcess(6);
    if (GetPixelFormat(dc) != format) ExitProcess(7);
    H rc = create(dc);
    if (!rc) ExitProcess(8);
    if (!current(dc, rc)) ExitProcess(9);
    color(0.0f, 0.5f, 1.0f, 1.0f);
    clear(0x4000);
    unsigned char rgba[4] = {0};
    readback(8, 8, 1, 1, 0x1908, 0x1401, rgba);
    if (rgba[0] || rgba[1] < 127 || rgba[1] > 128 || rgba[2] != 255) ExitProcess(10);
    if (!SwapBuffers(dc)) ExitProcess(11);
    U pixel = GetPixel(dc, 8, 8);
    if (pixel != 0xff8000 && pixel != 0xff7f00) ExitProcess(13);
    Sleep(4000);
    if (!current(0, 0) || !release(rc) || !ReleaseDC(h, dc) || !DestroyWindow(h))
        ExitProcess(12);
    ExitProcess(0);
}
