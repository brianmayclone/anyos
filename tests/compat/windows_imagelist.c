// SPDX-License-Identifier: MIT
#include <stdint.h>
typedef uintptr_t H;
#define API __declspec(dllimport) __stdcall
API __declspec(noreturn) void ExitProcess(unsigned);
API H GetModuleHandleA(const char *);
API H LoadLibraryA(const char *);
API void *GetProcAddress(H, const char *);
API int LoadIconWithScaleDown(H, const uint16_t *, int, int, H *);
API H LoadImageW(H, const uint16_t *, unsigned, int, int, unsigned);
API int DestroyIcon(H);
API H ImageList_Create(int, int, unsigned, int, int);
API int ImageList_GetIconSize(H, int *, int *);
API int ImageList_GetImageCount(H);
API int ImageList_ReplaceIcon(H, int, H);
API H ImageList_GetIcon(H, int, unsigned);
API int ImageList_Remove(H, int);
API int ImageList_SetIconSize(H, int, int);
API int ImageList_Destroy(H);
void mainCRTStartup(void) {
    H lib = LoadLibraryA("comctl32.dll"), scaled = 0;
    int (__stdcall *load)(H, const uint16_t *, int, int, H *) = GetProcAddress(lib, (const char *)381);
    if (!lib || !load || load != GetProcAddress(lib, "LoadIconWithScaleDown") ||
        LoadIconWithScaleDown(GetModuleHandleA(0), L"PNGICON", 1, 1, &scaled) || !scaled || !DestroyIcon(scaled) ||
        load(GetModuleHandleA(0), L"ABSENT", 8, 8, &scaled) >= 0 || scaled)
        ExitProcess(5);
    if (load(GetModuleHandleA(0), L"MONOICON", 2, 1, &scaled) || !scaled || !DestroyIcon(scaled) ||
        load(GetModuleHandleA(0), L"BADINDEX", 2, 1, &scaled) >= 0 || scaled)
        ExitProcess(6);
    H list = ImageList_Create(16, 20, 0x21, 0, 4);
    H icon = LoadImageW(GetModuleHandleA(0), L"APPICON", 1, 2, 2, 0);
    int w, h;
    if (!list || !icon || !ImageList_GetIconSize(list, &w, &h) || w != 16 || h != 20)
        ExitProcess(1);
    if (ImageList_ReplaceIcon(list, -1, icon) != 0 || ImageList_ReplaceIcon(list, -1, icon) != 1 ||
        ImageList_ReplaceIcon(list, 0, icon) != 0 || ImageList_ReplaceIcon(list, 2, icon) != -1 ||
        !DestroyIcon(icon) || ImageList_GetImageCount(list) != 2)
        ExitProcess(2);
    H copy = ImageList_GetIcon(list, 1, 1);
    if (!copy || ImageList_GetIcon(list, 2, 0) || !ImageList_Remove(list, 0) ||
        ImageList_GetImageCount(list) != 1 || !ImageList_SetIconSize(list, 8, 8) ||
        ImageList_GetImageCount(list) != 0 || !ImageList_GetIconSize(list, &w, &h) || w != 8 || h != 8)
        ExitProcess(3);
    if (ImageList_ReplaceIcon(list, -1, copy) || !ImageList_Remove(list, -1) ||
        ImageList_GetImageCount(list) || !ImageList_Destroy(list) || ImageList_Destroy(list) ||
        ImageList_ReplaceIcon(list, -1, copy) != -1 || !DestroyIcon(copy))
        ExitProcess(4);
    ExitProcess(0);
}
