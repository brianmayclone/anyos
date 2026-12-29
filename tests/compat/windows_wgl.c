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
API int GetClassNameW(H, W *, int);
API H CreateWindowExW(U, H, const W *, U, int, int, int, int, H, H, H, H);
API H DefWindowProcW(H, U, H, H);
API H SendMessageW(H, U, H, H);
API int DestroyWindow(H);
API int ShowWindow(H, int);
API int GetClientRect(H, int *);
API int GetWindowRect(H, int *);
API int AdjustWindowRectEx(int *, U, int, U);
API int SetWindowPos(H, H, int, int, int, int, U);
API int SetWindowLongW(H, int, int);
API int GetWindowLongW(H, int);
API int GetSystemMetrics(int);
API int ClientToScreen(H, int *);
API int ScreenToClient(H, int *);
API H GetDC(H);
API int ReleaseDC(H, H);

API void Sleep(U);
API int PeekMessageW(void *, H, U, U, U);
API H DispatchMessageW(const void *);
static volatile U last_size; // of the latest WM_SIZE
static H __stdcall proc(H hwnd, U message, H w, H l) {
    if (message == 5) last_size = (U)l;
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
API void OutputDebugStringA(const char *);
int _fltused;

static void check_size(H h, int *frame, int width, int height) {
    int r[4], p[2] = {6, 9};
    if (!GetClientRect(h, r) || r[0] || r[1] || r[2] != width || r[3] != height)
        ExitProcess(15);
    if (!GetWindowRect(h, r) || r[0] != 50 || r[1] != 60 ||
        r[2] != 50 + width + frame[2] - frame[0] ||
        r[3] != 60 + height + frame[3] - frame[1])
        ExitProcess(16);
    if (!ClientToScreen(h, p) || p[0] != 56 - frame[0] || p[1] != 69 - frame[1] ||
        !ScreenToClient(h, p) || p[0] != 6 || p[1] != 9)
        ExitProcess(17);
    const U size = (U)width | (U)height << 16;
    H msg[8];
    for (int i = 0; i < 200 && last_size != size; ++i, Sleep(10))
        while (PeekMessageW(msg, 0, 0, 0, 1)) DispatchMessageW(msg);
    if (last_size != size) ExitProcess(19);
}

#ifdef TEST_CORE43
API H CreateThread(void *, H, U (__stdcall *)(void *), void *, U, U *);
API U WaitForSingleObject(H, U);
API int GetExitCodeThread(H, U *);
API int CloseHandle(H);

typedef struct {
    H hwnd, dc, context;
    int (*current)(H, H);
    void *(*lookup)(const char *);
} Worker;

static void compile_shader(void *(*lookup)(const char *)) {
    U (*create_shader)(U) = lookup("glCreateShader");
    void (*source)(U,int,const char **,const int *) = lookup("glShaderSource");
    void (*compile)(U) = lookup("glCompileShader");
    void (*get_state)(U,U,int *) = lookup("glGetShaderiv");
    void (*delete_shader)(U) = lookup("glDeleteShader");
    if (!create_shader || !source || !compile || !get_state || !delete_shader) ExitProcess(44);
    const char *shader_source = "#version 430 core\nvoid main() { gl_Position = vec4(0.0,0.0,0.0,1.0); }";
    U shader = create_shader(0x8b31);
    if (!shader) ExitProcess(45);
    source(shader, 1, &shader_source, NULL);
    compile(shader);
    int status = 0;
    get_state(shader, 0x8b81, &status);
    if (!status) ExitProcess(46);
    delete_shader(shader);
    OutputDebugStringA("WXE_SHADER_OK");
}

static U __stdcall shader_worker(void *arg) {
    Worker *w = arg;
    if (WindowFromDC(w->dc) != w->hwnd) ExitProcess(48);
    if (!w->current(w->dc, w->context)) ExitProcess(49);
    compile_shader(w->lookup);
    return w->current(0, 0) ? 1 : 0;
}
#endif

#ifdef TEST_ZINK
API int SetEnvironmentVariableW(const W *, const W *);
static int has_extension(const char *list, const char *name) {
    while (list && *list) {
        const char *token = list;
        while (*list && *list != ' ') ++list;
        const char *p = name;
        while (token < list && *p && *token == *p) { ++token; ++p; }
        if (token == list && !*p) return 1;
        if (*list) ++list;
    }
    return 0;
}
#endif

#ifdef TEST_READBACK
// Sample the current back buffer before GDI or a swap can change its size.
// A clipped read may leave the sentinel untouched without raising an error.
static void sample_back(H driver, void (*readback)(int, int, int, int, U, U, void *),
                        int sw, int sh, U rgb) {
    U (*error)(void) = GetProcAddress(driver, "glGetError");
    if (!error || error() || sw < 640 || sh < 400) ExitProcess(52);
    U near_pixel = 0, far_pixel = 0x12345678;
    readback(8, 8, 1, 1, 0x1908, 0x1401, &near_pixel);
    readback(sw * 3 / 4, sh / 2, 1, 1, 0x1908, 0x1401, &far_pixel);
    if (error() || (near_pixel & 0xffffff) != rgb) ExitProcess(53);
    if (far_pixel == 0x12345678) OutputDebugStringA("WGLBack near=ok far=untouched");
    else if ((far_pixel & 0xffffff) == rgb) OutputDebugStringA("WGLBack near=ok far=ok");
    else OutputDebugStringA("WGLBack near=ok far=other");
}
#endif

void mainCRTStartup(void) {
#ifdef TEST_ZINK
    if (!SetEnvironmentVariableW(L"VK_DRIVER_FILES", L"C:\\game\\venus.json")) ExitProcess(30);
#endif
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
    const U style = 0x10cf0000;
    int frame[4] = {0, 0, 0, 0};
    if (!AdjustWindowRectEx(frame, style, 0, 0)) ExitProcess(14);
    int w = 320 + frame[2] - frame[0], height = 200 + frame[3] - frame[1];
    H h = CreateWindowExW(0, atom, L"WXE OpenGL", style, 50, 60, w + 40, height + 40, 0, 0, module, 0);
    check_size(h, frame, 360, 240);
    if (!SetWindowPos(h, 0, 0, 0, w, height, 6)) ExitProcess(20);
    check_size(h, frame, 320, 200);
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
    const char *(*get_string)(U) = GetProcAddress(driver, "glGetString");
    const char *renderer = get_string ? get_string(0x1f01) : NULL;
    if (!renderer || !*renderer) ExitProcess(26);
    OutputDebugStringA(renderer);
#ifdef TEST_ZINK
    const char *extensions = get_string(0x1f03);
    if (!has_extension(extensions, "GL_EXT_memory_object") ||
        !has_extension(extensions, "GL_EXT_memory_object_win32") ||
        !has_extension(extensions, "GL_EXT_semaphore") ||
        !has_extension(extensions, "GL_EXT_semaphore_win32")) ExitProcess(31);
#endif
#ifdef TEST_CORE43
    // Bootstrap extension lookup on the legacy context, then verify the
    // requested profile before exercising readback and fullscreen.
    void *(*lookup)(const char *) = GetProcAddress(driver, "wglGetProcAddress");
    void (*query)(U, int *) = GetProcAddress(driver, "glGetIntegerv");
    if (!lookup || !query) ExitProcess(32);
    H (*create_attribs)(H, H, const int *) = lookup("wglCreateContextAttribsARB");
    if (!create_attribs) ExitProcess(33);
    const int attributes[] = {
        0x2091, 4, 0x2092, 3, // WGL_CONTEXT_MAJOR_VERSION_ARB, MINOR_VERSION
        0x9126, 1, 0          // WGL_CONTEXT_CORE_PROFILE_BIT_ARB
    };
    H core = create_attribs(dc, 0, attributes);
    if (!core || !current(dc, core) || !release(rc)) ExitProcess(34);
    rc = core;
    int major = 0, minor = 0, profile = 0;
    query(0x821b, &major);
    query(0x821c, &minor);
    query(0x9126, &profile);
    if (major < 4 || (major == 4 && minor < 3) || !(profile & 1)) ExitProcess(35);
    OutputDebugStringA(get_string(0x1f02));
    // A nonzero cube face and mip must survive a GPU readback without
    // substituting the pixels at level zero or from the first face.
    void (*gen)(int, U *) = GetProcAddress(driver, "glGenTextures");
    void (*bind)(U, U) = GetProcAddress(driver, "glBindTexture");
    void (*image)(U, int, int, int, int, int, U, U, const void *) =
        GetProcAddress(driver, "glTexImage2D");
    void (*get_image)(U, int, U, U, void *) = GetProcAddress(driver, "glGetTexImage");
    void (*drop)(int, const U *) = GetProcAddress(driver, "glDeleteTextures");
    if (!gen || !bind || !image || !get_image || !drop) ExitProcess(36);
    U texture = 0, pixels[4] = {0xff010203, 0xff405060, 0xff008090, 0xff906040};
    gen(1, &texture);
    bind(0x8513, texture); // GL_TEXTURE_CUBE_MAP
    for (U face = 0x8515; face <= 0x851a; ++face) {
        image(face, 0, 0x8058, 2, 2, 0, 0x1908, 0x1401, pixels);
        U value = 0xff112200 + face;
        image(face, 1, 0x8058, 1, 1, 0, 0x1908, 0x1401, &value);
    }
    void (*gen_fbos)(int, U *) = lookup("glGenFramebuffers");
    void (*bind_fbo)(U, U) = lookup("glBindFramebuffer");
    void (*attach)(U, U, U, U, int) = lookup("glFramebufferTexture2D");
    void (*drop_fbos)(int, const U *) = lookup("glDeleteFramebuffers");
    if (!gen_fbos || !bind_fbo || !attach || !drop_fbos) ExitProcess(37);
    U fbo = 0, actual = 0;
    gen_fbos(1, &fbo);
    bind_fbo(0x8d40, fbo);
    attach(0x8d40, 0x8ce0, 0x8517, texture, 1);
    color(1.0f, 0.0f, 0.0f, 1.0f);
    clear(0x4000);
    bind_fbo(0x8d40, 0);
    drop_fbos(1, &fbo);
    get_image(0x8517, 1, 0x1908, 0x1401, &actual);
    if (actual != 0xff0000ff) ExitProcess(38);
    drop(1, &texture);
    // Floating point depth textures are used during viewport setup.
    gen(1, &texture);
    bind(0x0de1, texture); // GL_TEXTURE_2D
    const float depths[] = {0.0f, 0.25f, 0.5f, 1.0f};
    float result[4] = {0};
    image(0x0de1, 0, 0x8cac, 2, 2, 0, 0x1902, 0x1406, depths); // GL_DEPTH_COMPONENT32F
    get_image(0x0de1, 0, 0x1902, 0x1406, result);
    for (U i = 0; i < 4; ++i)
        if (result[i] != depths[i]) ExitProcess(50);
    drop(1, &texture);
    // Offscreen contexts often belong to a hidden system window.
    H hidden = CreateWindowExW(0, (H)L"STATIC", L"Offscreen", 0x06cf0000,
                               0, 0, 128, 128, 0, 0, module, 0);
    if (!hidden) ExitProcess(39);
    W system_class[16];
    if (GetClassNameW(hidden, system_class, 16) != 6) ExitProcess(43);
    for (U i = 0; i <= 6; ++i)
        if (system_class[i] != L"Static"[i]) ExitProcess(43);
    H aux = GetDC(hidden);
    if (!aux || WindowFromDC(aux) != hidden || !SetPixelFormat(aux, format, pfd))
        ExitProcess(40);
    H shared = create_attribs(aux, rc, attributes);
    if (!shared || !current(aux, shared) || !current(dc, rc))
        ExitProcess(41);
    Worker worker = {hidden, aux, shared, current, lookup};
    H thread = CreateThread(NULL, 0, shader_worker, &worker, 0, NULL);
    U status = 0;
    if (!thread || WaitForSingleObject(thread, 10000) || !GetExitCodeThread(thread, &status) ||
        status != 1 || !CloseHandle(thread) || !release(shared)) ExitProcess(47);
    compile_shader(lookup);
    if (!ReleaseDC(hidden, aux) || !DestroyWindow(hidden)) ExitProcess(42);
#endif
    color(0.0f, 0.5f, 1.0f, 1.0f);
    clear(0x4000);
    unsigned char rgba[4] = {0};
    readback(8, 8, 1, 1, 0x1908, 0x1401, rgba);
    if (rgba[0] || rgba[1] < 127 || rgba[1] > 128 || rgba[2] != 255) ExitProcess(10);
    if (!SwapBuffers(dc)) ExitProcess(11);
    U pixel = GetPixel(dc, 8, 8);
    if (pixel != 0xff8000 && pixel != 0xff7f00) ExitProcess(13);
#ifdef TEST_SCANOUT
    OutputDebugStringA("WGLScan blue");
#endif
    Sleep(4000);

    // SDL enters desktop fullscreen by replacing its top-level frame,
    // then placing the popup at the complete monitor rectangle.
    int sw = GetSystemMetrics(0), sh = GetSystemMetrics(1);
    const U popup = 0x90000000;
    if ((U)SetWindowLongW(h, -16, popup) != style || (U)GetWindowLongW(h, -16) != popup ||
        !SetWindowPos(h, 0, 0, 0, sw, sh, 0x114))
        ExitProcess(21);
    int r[4], p[2] = {0, 0};
    if (!GetClientRect(h, r) || r[2] != sw || r[3] != sh ||
        !GetWindowRect(h, r) || r[0] || r[1] || r[2] != sw || r[3] != sh ||
        !ClientToScreen(h, p) || p[0] || p[1])
        ExitProcess(22);
#ifdef TEST_DELAY
    Sleep(5000);
#else
    Sleep(500);
#endif
    // Change one operation before the first fullscreen clear, keeping the
    // original DC and GL context. The default probe keeps them current.
#ifdef TEST_VIEWPORT
    void (*viewport)(int, int, int, int) = GetProcAddress(driver, "glViewport");
    if (!viewport) ExitProcess(54);
    viewport(0, 0, sw, sh);
    OutputDebugStringA("WGLResize viewport");
#elif defined(TEST_CURRENT)
    if (!current(dc, rc)) ExitProcess(55);
    OutputDebugStringA("WGLResize current");
#elif defined(TEST_REBIND)
    if (!current(0, 0) || !current(dc, rc)) ExitProcess(56);
    OutputDebugStringA("WGLResize rebind");
#endif
    // A window can resize without a BeginPaint call between swaps.
    color(1.0f, 0.0f, 0.0f, 1.0f);
    clear(0x4000);
#ifdef TEST_READBACK
    sample_back(driver, readback, sw, sh, 0xff);
#endif
    if (!SwapBuffers(dc) || GetPixel(dc, 8, 8) != 0xff)
        ExitProcess(27);
#ifdef TEST_SCANOUT
    OutputDebugStringA("WGLScan red");
    Sleep(4000);
    // Compare the first swap after resizing with another at the same size.
    color(1.0f, 0.0f, 1.0f, 1.0f);
    clear(0x4000);
#ifdef TEST_READBACK
    sample_back(driver, readback, sw, sh, 0xff00ff);
#endif
    if (!SwapBuffers(dc) || GetPixel(dc, 8, 8) != 0xff00ff)
        ExitProcess(51);
    OutputDebugStringA("WGLScan magenta");
    Sleep(4000);
#endif
    if ((U)SetWindowLongW(h, -16, style) != popup ||
        !SetWindowPos(h, 0, 50, 60, w, height, 0x114))
        ExitProcess(23);
    Sleep(500);
    if (!GetClientRect(h, r) || r[2] != 320 || r[3] != 200 ||
        !ClientToScreen(h, p) || p[0] != 50 - frame[0] || p[1] != 60 - frame[1])
        ExitProcess(24);
    color(0.0f, 1.0f, 0.0f, 1.0f);
    clear(0x4000);
    if (!SwapBuffers(dc) || GetPixel(dc, 8, 8) != 0xff00)
        ExitProcess(28);
#ifdef TEST_SCANOUT
    OutputDebugStringA("WGLScan green");
    Sleep(4000);
#endif
    // A clipped popup can also request monitor coverage by maximizing.
    const U clipped = popup | 0x06000000;
    if ((U)SetWindowLongW(h, -16, clipped) != style ||
        !SetWindowPos(h, 0, 0, 0, 0, 0, 0x27) || !ShowWindow(h, 3) ||
        ((U)GetWindowLongW(h, -16) & 0x81000000) != 0x81000000 ||
        !GetClientRect(h, r) || r[2] != sw || r[3] != sh)
        ExitProcess(29);
    Sleep(500);
    if (!ShowWindow(h, 9) || (U)SetWindowLongW(h, -16, style) != clipped ||
        !SetWindowPos(h, 0, 0, 0, 0, 0, 0x27) ||
        !GetClientRect(h, r) || r[2] != 320 || r[3] != 200)
        ExitProcess(30);
    if (!current(0, 0) || !release(rc) || !ReleaseDC(h, dc))
        ExitProcess(12);
    if (!DestroyWindow(h)) ExitProcess(25);
    ExitProcess(0);
}
