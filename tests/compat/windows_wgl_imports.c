// SPDX-License-Identifier: MIT
// Check symbol lookup before attempting the separate WGL rendering test.
#include <windows.h>
#include <stdio.h>

static int entry(HMODULE module, const char *name) {
    if (!module) return 0;
    SetLastError(0);
    FARPROC address = GetProcAddress(module, name);
    DWORD error = address ? 0 : GetLastError();
    char line[128];
    sprintf(line, "WGLImport %s found=%d error=%lu\n", name, address != NULL, error);
    OutputDebugStringA(line);
    return address != NULL;
}

int main(void) {
    HMODULE gdi = LoadLibraryW(L"gdi32.dll");
    if (!entry(gdi, "CreateCompatibleDC")) return 1;
    int failures = 0;
    if (!entry(gdi, "ChoosePixelFormat")) failures |= 2;
    if (!entry(gdi, "DescribePixelFormat")) failures |= 4;
    if (!entry(gdi, "SetPixelFormat")) failures |= 8;
    if (!entry(gdi, "GetPixelFormat")) failures |= 16;
    if (!entry(gdi, "SwapBuffers")) failures |= 32;
    SetLastError(0);
    HMODULE gl = LoadLibraryW(L"opengl32.dll");
    DWORD error = gl ? 0 : GetLastError();
    char line[96];
    sprintf(line, "WGLImport opengl32.dll loaded=%d error=%lu\n", gl != NULL, error);
    OutputDebugStringA(line);
    if (!gl) {
        failures |= 64;
    } else {
        int ok = entry(gl, "wglCreateContext");
        ok &= entry(gl, "wglMakeCurrent");
        ok &= entry(gl, "wglGetProcAddress");
        ok &= entry(gl, "wglDeleteContext");
        ok &= entry(gl, "glGetString");
        if (!ok) failures |= 128;
        FreeLibrary(gl);
    }
    FreeLibrary(gdi);
    return failures;
}
