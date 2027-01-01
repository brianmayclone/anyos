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
#ifdef _WIN64
API H LoadBitmapA(H, const char *);
API H LoadBitmapW(H, const uint16_t *);
API int GetObjectW(H, int, void *);
API int DeleteObject(H);
static void check_icon_info(H module) {
    struct Info { unsigned icon, x, y; H mask, color; } info;
    int (*query)(H, struct Info *) = GetProcAddress(LoadLibraryA("user32.dll"), "GetIconInfo");
    H icon = LoadImageW(module, L"APPICON", 1, 2, 2, 0);
    int bitmap[8];
    if (!query || !icon || query(0, &info) || query(icon, 0) || !query(icon, &info) ||
        !info.icon || info.x != 1 || info.y != 1 || info.mask == info.color || !DestroyIcon(icon) ||
        GetObjectW(info.mask, sizeof(bitmap), bitmap) != sizeof(bitmap) ||
        bitmap[1] != 2 || bitmap[2] != 2 || (bitmap[4] >> 16) != 1 ||
        GetObjectW(info.color, sizeof(bitmap), bitmap) != sizeof(bitmap) ||
        bitmap[1] != 2 || bitmap[2] != 2 || (bitmap[4] >> 16) != 32 ||
        !DeleteObject(info.mask) || !DeleteObject(info.color))
        ExitProcess(26);
    H user = LoadLibraryA("user32.dll");
    H (*indirect)(const struct Info *) = GetProcAddress(user, "CreateIconIndirect");
    H (*resize)(H, unsigned, int, int, unsigned) = GetProcAddress(user, "CopyImage");
    int (*destroy)(H) = GetProcAddress(user, "DestroyCursor");
    icon = LoadImageW(module, L"APPICON", 1, 2, 2, 0);
    if (!indirect || !resize || !destroy || !query(icon, &info) || !DestroyIcon(icon))
        ExitProcess(27);
    info.icon = 0;
    info.x = 2;
    if (indirect(&info))
        ExitProcess(28);
    info.x = 0;
    H cursor = indirect(&info);
    H copy = resize(cursor, 2, 4, 4, 0);
    if (!cursor || !copy || !DeleteObject(info.mask) || !DeleteObject(info.color) ||
        !destroy(cursor) || destroy(cursor) || !query(copy, &info) ||
        info.icon || info.x || info.y != 2 || !DeleteObject(info.mask) ||
        !DeleteObject(info.color) || !destroy(copy))
        ExitProcess(29);
}
static void check_fonts(void) {
    H gdi = LoadLibraryA("gdi32.dll");
    H (*wide)(void *) = GetProcAddress(gdi, "CreateFontIndirectW");
    H (*ansi)(void *) = GetProcAddress(gdi, "CreateFontIndirectA");
    H (*create_dc)(H) = GetProcAddress(gdi, "CreateCompatibleDC");
    int (*delete_dc)(H) = GetProcAddress(gdi, "DeleteDC");
    H (*select)(H, H) = GetProcAddress(gdi, "SelectObject");
    int (*metrics)(H, int *) = GetProcAddress(gdi, "GetTextMetricsW");
    int (*charset)(H, unsigned *, unsigned) = GetProcAddress(gdi, "GetTextCharsetInfo");
    unsigned signature[7] = {0, 0, 0, 0, 0, 0, 42};
    int font[23] = {-18, 8, 0, 0, 400, 0, 0, 0x74736554};
    int tm[15];
    if (!wide || !ansi || !create_dc || !delete_dc || !select || !metrics ||
        wide(0) || ansi(0)) ExitProcess(28);
    H user = LoadLibraryA("user32.dll");
    unsigned (*resources)(H,unsigned) = GetProcAddress(user, "GetGuiResources");
    H (*menu)(void) = GetProcAddress(user, "CreateMenu");
    int (*destroy)(H) = GetProcAddress(user, "DestroyMenu");
    if (!resources || !menu || !destroy || resources(0,0) || resources(UINTPTR_MAX,99))
        ExitProcess(42);
    unsigned ngdi = resources(UINTPTR_MAX,0), nuser = resources(UINTPTR_MAX,1);
    H h = menu();
    if (!h || resources(UINTPTR_MAX,1) != nuser + 1 || !destroy(h) ||
        resources(UINTPTR_MAX,1) != nuser) ExitProcess(43);
    H dc = create_dc(0), a = ansi(font);
    if (resources(UINTPTR_MAX,0) != ngdi + 2) ExitProcess(44);
    if (!dc || !a || GetObjectW(a, sizeof font, font) != sizeof font ||
        font[7] != 0x00650054 || font[8] != 0x00740073)
        ExitProcess(29);
    unsigned (*alignment)(H) = GetProcAddress(gdi, "GetTextAlign");
    unsigned (*set_alignment)(H, unsigned) = GetProcAddress(gdi, "SetTextAlign");
    if (!alignment || !set_alignment || alignment(0) != UINT32_MAX || alignment(dc) ||
        set_alignment(dc, 0x1e) || alignment(dc) != 0x1e ||
        set_alignment(dc, 0) != 0x1e || alignment(dc))
        ExitProcess(32);
    unsigned (*layout)(H) = GetProcAddress(gdi, "GetLayout");
    int (*save)(H) = GetProcAddress(gdi, "SaveDC");
    int (*restore)(H, int) = GetProcAddress(gdi, "RestoreDC");
    if (!layout || !save || !restore || layout(dc) || layout(0) != UINT32_MAX ||
        save(dc) != 1 || set_alignment(dc, 6) || save(dc) != 2 || set_alignment(dc, 2) != 6 ||
        !restore(dc, -1) || alignment(dc) != 6 || !restore(dc, 1) || alignment(dc))
        ExitProcess(33);
    H b = wide(font), old = select(dc, b);
    if (save(dc) != 1 || select(dc, a) != b || DeleteObject(b) || !restore(dc, 1))
        ExitProcess(34);
    if (!charset || charset(dc, signature, 0) || charset(dc, 0, 0) || charset(0, 0, 0) != 1 ||
        !(signature[0] & 1) || !(signature[4] & 1) || signature[6] != 42)
        ExitProcess(31);
    if (!b || !old || !metrics(dc, tm) || tm[0] - tm[3] != 18 || tm[5] != 8 ||
        select(dc, old) != b || !DeleteObject(a) || !DeleteObject(b) || !delete_dc(dc) ||
        resources(UINTPTR_MAX,0) != ngdi)
        ExitProcess(30);
}
static void check_bitmaps(void) {
    check_fonts();
    check_icon_info(GetModuleHandleA(0));
    H module = GetModuleHandleA(0);
    H named = LoadBitmapW(module, L"LAYOUT"), copy = LoadBitmapA(module, "LAYOUT");
    H numeric = LoadBitmapW(module, (const uint16_t *)303);
    int info[8];
    H sheet = LoadBitmapW(0, (const uint16_t *)32759);
    if (!sheet || GetObjectW(sheet, sizeof(info), info) != sizeof(info) ||
        info[1] != 52 || info[2] != 39 || !DeleteObject(sheet) ||
        LoadBitmapA(module, (const char *)32759))
        ExitProcess(25);
    if (!named || !copy || named == copy || !numeric ||
        GetObjectW(named, sizeof(info), info) != sizeof(info) || info[1] != 2 || info[2] != 1 ||
        GetObjectW(numeric, sizeof(info), info) != sizeof(info) || info[1] != 1 || info[2] != 1 ||
        LoadBitmapA(module, "NOTTHERE") || !DeleteObject(named) || !DeleteObject(copy) || !DeleteObject(numeric))
        ExitProcess(24);
}
#endif
static void check_cursor(void) {
    H user = LoadLibraryA("user32.dll");
    int (__stdcall *show)(int) = GetProcAddress(user, "ShowCursor");
    H (__stdcall *get)(void) = GetProcAddress(user, "GetCursor");
    H (__stdcall *set)(H) = GetProcAddress(user, "SetCursor");
    H (__stdcall *copy_cursor)(H) = GetProcAddress(user, "CopyIcon");
    int (__stdcall *destroy_cursor)(H) = GetProcAddress(user, "DestroyCursor");
    H arrow = get ? get() : 0;
    if (!arrow || !show || !set || show(0) != -1 || show(0) != -2 ||
        set(0) != arrow || show(1) != -1 || get() || set(arrow) ||
        get() != arrow || show(1) != 0 || get() != arrow)
        ExitProcess(27);
    H first = copy_cursor ? copy_cursor(arrow) : 0;
    H second = first ? copy_cursor(first) : 0;
    if (!first || !second || first == second || first == arrow || !destroy_cursor ||
        !destroy_cursor(first) || destroy_cursor(first) || copy_cursor(first) ||
        show(0) != -1 || set(second) != arrow || destroy_cursor(second) ||
        set(arrow) != second || !destroy_cursor(second) || show(1) != 0 || get() != arrow)
        ExitProcess(28);
}

void mainCRTStartup(void) {
    check_cursor();
#ifdef _WIN64
    check_bitmaps();
#endif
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
