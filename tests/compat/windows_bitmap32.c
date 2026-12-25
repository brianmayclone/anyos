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
API int DestroyIcon(U);
API U GetSysColor(int);
API U CreateCompatibleDC(U);
API U SelectObject(U, U);
API U GetPixel(U, int, int);
API int DeleteDC(U);
static U icon;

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
    U status = GetDlgItem(dialog, 1001);
    if (!status || SendMessageW(status, 0x170, icon, 0) || SendMessageW(status, 0x173, 1, 0) != icon ||
        SendMessageW(status, 0x171, 0, 0) != icon)
        ExitProcess(10);
    Sleep(800);
    if (SendMessageW(status, 0x172, 1, 0) != icon || SendMessageW(status, 0x171, 0, 0) ||
        !DestroyIcon(icon)) ExitProcess(11);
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
    // Two palette pixels, red and blue. LR_LOADTRANSPARENT replaces the
    // colour of the first one by the window colour.
    static const uint8_t indexed[66] = {
        'B','M',66,[10]=62,[14]=40,[18]=2,[22]=1,[26]=1,[28]=8,[34]=4,[46]=2,
        [54]=0,0,255,0, 255,0,0,0, 0,1
    };
    file = CreateFileW(path, 0x40000000, 0, 0, 1, 0, 0);
    if (file == UINT32_MAX || !WriteFile(file, indexed, sizeof(indexed), &done, 0) ||
        done != sizeof(indexed) || !CloseHandle(file)) ExitProcess(20);
    for (U i = 0; i < 2; ++i) {
        U loaded = LoadImageW(0, path, 0, 0, 0, 0x10 | i << 5), dc = CreateCompatibleDC(0);
        if (!loaded || !dc) ExitProcess(21 + i);
        U old = SelectObject(dc, loaded);
        if (GetPixel(dc, 0, 0) != (i ? GetSysColor(5) : 0xff) || GetPixel(dc, 1, 0) != 0xff0000) ExitProcess(23 + i);
        if (!SelectObject(dc, old) || !DeleteDC(dc) || !DeleteObject(loaded)) ExitProcess(25);
    }
    if (!DeleteFileW(path)) ExitProcess(26);
    // One 32-bit green pixel and a padded AND mask.
    static uint8_t ico[70] = {
        [2]=1,[4]=1,[6]=1,1,[10]=1,[12]=32,[14]=48,[18]=22,
        [22]=40,[26]=1,[30]=2,[34]=1,[36]=32,[42]=4,[62]=0,255,0,255
    };
    path = L"C:\\status32.ico";
    for (U i = 0; i < 2; ++i) {
        ico[18] = i ? 22 : 23; // First directory entry extends past the file.
        file = CreateFileW(path, 0x40000000, 0, 0, 1, 0, 0);
        if (file == UINT32_MAX || !WriteFile(file, ico, sizeof(ico), &done, 0) ||
            done != sizeof(ico) || !CloseHandle(file)) ExitProcess(8);
        icon = LoadImageW(0, path, 1, 32, 32, 0x10);
        if (!DeleteFileW(path) || !!icon != i) ExitProcess(9);
    }
    if (DialogBoxParamW(GetModuleHandleA(0), (const uint16_t *)101, 0, callback, image) != 42 || !DeleteObject(image))
        ExitProcess(3);
    ExitProcess(0);
}
