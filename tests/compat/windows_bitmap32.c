// SPDX-License-Identifier: MIT
#include <stdint.h>
typedef uint32_t U;
#define API __declspec(dllimport) __stdcall
API U CreateFileW(const uint16_t *, U, U, void *, U, U, U);
API int WriteFile(U, const void *, U, U *, void *);
API int CloseHandle(U);
API int DeleteFileW(const uint16_t *);
API void Sleep(U);
API U GetModuleHandleA(const char *);
API __declspec(noreturn) void ExitProcess(U);
API int DialogBoxParamW(U, const uint16_t *, U, int(__stdcall *)(U, U, U, U), U);
API int EndDialog(U, int);
API U GetDlgItem(U, int);
API U SendMessageW(U, U, U, U);
API U LoadImageW(U, const uint16_t *, U, int, int, U);
API int GetObjectW(U, int, void *);
API int DeleteObject(U);

static int __stdcall callback(U dialog, U msg, U w, U image) {
    (void)w;
    if (msg != 0x110)
        return 0;
    U child = GetDlgItem(dialog, 1000);
    U resource = SendMessageW(child, 0x173, 0, 0);
    int info[6];
    if (!child || !resource || GetObjectW(resource, sizeof(info), info) != 24 || info[1] != 1 || info[2] != 1)
        ExitProcess(4);
    if (SendMessageW(child, 0x172, 0, image) != resource || !DeleteObject(resource) ||
        SendMessageW(child, 0x173, 0, 0) != image || DeleteObject(resource))
        ExitProcess(5);
    Sleep(800);
    if (SendMessageW(child, 0x172, 0, 0) != image || SendMessageW(child, 0x173, 0, 0))
        ExitProcess(6);
    return EndDialog(dialog, 42);
}

void mainCRTStartup(void) {
    // Two 24-bit pixels, red and blue, with DWORD row padding.
    static const uint8_t bmp[62] = {
        'B','M',62,[10]=54,[14]=40,[18]=2,[22]=1,[26]=1,[28]=24,[34]=8,[56]=255,255
    };
    const uint16_t *path = L"C:\\bitmap32.bmp";
    U file = CreateFileW(path, 0x40000000, 0, 0, 1, 0, 0), done;
    if (file == UINT32_MAX || !WriteFile(file, bmp, sizeof(bmp), &done, 0) || done != sizeof(bmp) || !CloseHandle(file))
        ExitProcess(1);
    U image = LoadImageW(0, path, 0, 120, 48, 0x10);
    int info[6];
    if (!DeleteFileW(path) || !image || GetObjectW(image, sizeof(info), info) != 24 || info[1] != 120 || info[2] != 48)
        ExitProcess(2);
    if (DialogBoxParamW(GetModuleHandleA(0), (const uint16_t *)101, 0, callback, image) != 42 || !DeleteObject(image))
        ExitProcess(3);
    ExitProcess(0);
}
