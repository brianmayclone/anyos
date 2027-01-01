// SPDX-License-Identifier: MIT
// Use the same context and pixel checks for PE32 and PE32+. Resolve the
// driver entry points at run time, preserving WINAPI on x86. Reading the
// window DC after each swap checks the GDI surface, not physical scanout.
#include <windows.h>
#include <GL/gl.h>
#include <stdio.h>
#include <string.h>

static void fail(unsigned code, const char *what) {
    DWORD error = GetLastError();
    char line[256];
    snprintf(line, sizeof line, "WGLPIXEL failed=%u step=%s last_error=%lu\n", code, what, error);
    OutputDebugStringA(line);
    ExitProcess(code);
}

#define NEED(code, check) do { if (!(check)) fail(code, #check); } while (0)
#define LOAD(module, name) \
    __typeof__(name) *p_##name = (void *)GetProcAddress(module, #name); \
    NEED(3, p_##name)

static LRESULT CALLBACK procedure(HWND window, UINT msg, WPARAM w, LPARAM l) {
    return msg == WM_NCCREATE ? TRUE : DefWindowProcW(window, msg, w, l);
}

int main(int argc, char **argv) {
    if (argc > 2 || (argc == 2 && strcmp(argv[1], "direct") && strcmp(argv[1], "zink")))
        fail(23, "usage: wglpixel [direct|zink]");
    HMODULE gdi = LoadLibraryW(L"gdi32.dll");
    NEED(1, gdi);
    HMODULE gl = LoadLibraryW(L"opengl32.dll");
    NEED(2, gl);
    LOAD(gdi, ChoosePixelFormat);
    LOAD(gdi, DescribePixelFormat);
    LOAD(gdi, SetPixelFormat);
    LOAD(gdi, GetPixelFormat);
    LOAD(gdi, SwapBuffers);
    LOAD(gl, wglCreateContext);
    LOAD(gl, wglMakeCurrent);
    LOAD(gl, wglGetCurrentContext);
    LOAD(gl, wglDeleteContext);
    LOAD(gl, glGetString);
    LOAD(gl, glGetError);
    LOAD(gl, glClearColor);
    LOAD(gl, glClear);
    LOAD(gl, glReadPixels);
    OutputDebugStringA("WGLPIXEL imports OK\n");

    WNDCLASSEXW wc = { .cbSize = sizeof wc, .style = CS_OWNDC,
        .lpfnWndProc = procedure, .hInstance = GetModuleHandleW(NULL),
        .lpszClassName = L"WglPixelTest" };
    NEED(4, RegisterClassExW(&wc));
    HWND window = CreateWindowExW(0, wc.lpszClassName, L"WGL pixel test",
        WS_OVERLAPPEDWINDOW | WS_VISIBLE, 50, 60, 320, 240, NULL, NULL, wc.hInstance, NULL);
    NEED(5, window);
    HDC dc = GetDC(window);
    NEED(6, dc && WindowFromDC(dc) == window);
    const DWORD flags = PFD_DRAW_TO_WINDOW | PFD_SUPPORT_OPENGL | PFD_DOUBLEBUFFER;
    PIXELFORMATDESCRIPTOR request = { .nSize = sizeof request, .nVersion = 1,
        .dwFlags = flags, .iPixelType = PFD_TYPE_RGBA, .cColorBits = 24 };
    int format = p_ChoosePixelFormat(dc, &request);
    NEED(7, format > 0);
    PIXELFORMATDESCRIPTOR chosen = {0};
    NEED(8, p_DescribePixelFormat(dc, format, sizeof chosen, &chosen) >= format);
    NEED(9, (chosen.dwFlags & flags) == flags && chosen.iPixelType == PFD_TYPE_RGBA);
    NEED(10, p_SetPixelFormat(dc, format, &chosen));
    NEED(11, p_GetPixelFormat(dc) == format);
    OutputDebugStringA("WGLPIXEL format OK\n");
    HGLRC rc = p_wglCreateContext(dc);
    NEED(12, rc);
    NEED(13, p_wglMakeCurrent(dc, rc) && p_wglGetCurrentContext() == rc);
    const char *renderer = (const char *)p_glGetString(GL_RENDERER);
    NEED(14, renderer && *renderer);
    // Zink can include the underlying driver name in parentheses.
    const char *backend = !strncmp(renderer, "zink", 4) ? "zink" :
        (!strncmp(renderer, "virgl", 5) || !strcmp(renderer, "softpipe")) ? "direct" : "unknown";
    char line[512];
    snprintf(line, sizeof line, "WGLPIXEL class=%s expected=%s renderer=%.400s\n",
        backend, argc == 2 ? argv[1] : "any", renderer);
    OutputDebugStringA(line);
    if (argc == 2 && strcmp(argv[1], backend))
        fail(24, "GL_RENDERER mismatch");

    // Invert red and blue on the second frame so a stale surface fails.
    for (unsigned frame = 0; frame < 2; ++frame) {
        GLubyte red = frame ? 255 : 0, blue = frame ? 0 : 255;
        GLubyte rgba[4] = {17, 17, 17, 17};
        p_glClearColor(frame ? 1.f : 0.f, 0.f, frame ? 0.f : 1.f, 1.f);
        p_glClear(GL_COLOR_BUFFER_BIT);
        p_glReadPixels(8, 8, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, rgba);
        NEED(15, p_glGetError() == GL_NO_ERROR);
        NEED(16, rgba[0] == red && rgba[1] == 0 && rgba[2] == blue);
        NEED(17, p_SwapBuffers(dc));
        NEED(18, GetPixel(dc, 8, 8) == RGB(red, 0, blue));
        OutputDebugStringA(frame ? "WGLPIXEL red OK\n" : "WGLPIXEL blue OK\n");
    }
    NEED(19, p_wglMakeCurrent(NULL, NULL) && !p_wglGetCurrentContext());
    NEED(20, p_wglDeleteContext(rc));
    NEED(21, ReleaseDC(window, dc));
    NEED(22, DestroyWindow(window));
    FreeLibrary(gl);
    FreeLibrary(gdi);
    OutputDebugStringA("WGLPIXEL PASS\n");
    return 0;
}
