// SPDX-License-Identifier: MIT
// Small functions that setup programs load: themes without visual styles,
// stock icons, flat scroll bars, reasons against the end of the session, and
// folders that are about to be written to.
#include <stddef.h>
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
typedef uintptr_t H;
#define API __declspec(dllimport)
#define CALL __stdcall
typedef struct { int left, top, right, bottom; } Rect;

API void CALL ExitProcess(U);
API U CALL GetLastError(void);
API U CALL GetFileAttributesW(const W *);
API int CALL RemoveDirectoryW(const W *);
API int CALL lstrcmpiW(const W *, const W *);
API H CALL CreateWindowExW(U, const W *, const W *, U, int, int, int, int, H, H, H, void *);
API int CALL DestroyWindow(H);
API int CALL GetSystemMetrics(int);
API U CALL GetSysColor(int);
API int CALL SystemParametersInfoW(U, U, void *, U);
API H CALL GetDC(H);
API int CALL ReleaseDC(H, H);
API int CALL DestroyIcon(H);
API int CALL SetScrollPos(H, int, int, int);
API int CALL ShutdownBlockReasonCreate(H, const W *);
API int CALL ShutdownBlockReasonDestroy(H);
API void CALL DisableProcessWindowsGhosting(void);
API int CALL SetViewportOrgEx(H, int, int, void *);
API int CALL GetViewportOrgEx(H, int *);
API int CALL DeleteObject(H);
API int CALL InitializeFlatSB(H);
API int CALL FlatSB_SetScrollRange(H, int, int, int, int);
API int CALL FlatSB_SetScrollPos(H, int, int, int);
API int CALL FlatSB_GetScrollPos(H, int);
API U CALL SHGetStockIconInfo(U, U, void *);
API U CALL SHGetImageList(int, const void *, void *);
API int CALL ImageList_GetImageCount(H);
API H CALL ImageList_GetIcon(H, int, U);
API H CALL ImageList_Create(int, int, U, int, int);
API int CALL ImageList_Destroy(H);
API U CALL IsWow64GuestMachineSupported(W, int *);
API U CALL SHPathPrepareForWriteW(H, void *, const W *, U);
API U CALL HitTestThemeBackground(H, H, int, int, U, const Rect *, H, uint64_t, W *);
API U CALL GetThemeInt(H, int, int, int, int *);
API U CALL GetThemeMargins(H, H, int, int, int, const Rect *, void *);
API U CALL GetThemeTextExtent(H, H, int, int, const W *, int, U, const Rect *, Rect *);
API U CALL GetThemeSysFont(H, int, void *);
API int CALL GetThemeSysSize(H, int);
API U CALL GetThemeSysColor(H, int);
API H CALL GetThemeSysColorBrush(H, int);
API U CALL DrawThemeParentBackground(H, H, const Rect *);
API int CALL IsThemeDialogTextureEnabled(H);
API U CALL EnableTheming(int);

typedef struct {
    U size;
    H icon;
    int list, index;
    W path[260];
} StockIcon;
#define HANDLE 0x80070006u
#define POINTER 0x80004003u
#define CHECK(condition) do { if (!(condition)) ExitProcess(__LINE__); } while (0)

void mainCRTStartup(void) {
    Rect box = {0, 0, 10, 10}, out;
    int value;
    W hit;
    // Nobody has a theme.
    CHECK(GetThemeInt(0, 1, 1, 1, &value) == HANDLE && GetThemeInt(0, 1, 1, 1, 0) == POINTER);
    CHECK(GetThemeMargins(0, 0, 1, 1, 1, 0, &out) == HANDLE);
    CHECK(GetThemeTextExtent(0, 0, 1, 1, L"a", 1, 0, 0, &out) == HANDLE);
    CHECK(HitTestThemeBackground(0, 0, 1, 1, 0, &box, 0, 0, &hit) == HANDLE);
    CHECK(HitTestThemeBackground(0, 0, 1, 1, 0, &box, 0, 0, 0) == POINTER);
    CHECK(EnableTheming(1) == 0);

    // System values.
    U font[23], metrics[126], title[23];
    metrics[0] = sizeof metrics;
    CHECK(SystemParametersInfoW(0x29, sizeof metrics, metrics, 0));
    CHECK(GetThemeSysFont(0, 805, font) == 0);
    for (U i = 0; i < 23; ++i) CHECK(font[i] == metrics[102 + i]);
    CHECK(GetThemeSysFont(0, 801, font) == 0 && font[0] == metrics[6]);
    CHECK(SystemParametersInfoW(0x1f, sizeof title, title, 0) && GetThemeSysFont(0, 806, font) == 0 && font[0] == title[0]);
    CHECK(GetThemeSysFont(0, 807, font) == 0x80070057 && GetThemeSysFont(0, 805, 0) == POINTER);
    CHECK(GetThemeSysSize(0, 2) == GetSystemMetrics(2) && GetThemeSysColor(0, 5) == GetSysColor(5));
    H brush = GetThemeSysColorBrush(0, 5);
    CHECK(brush && DeleteObject(brush));

    // Windows.
    H window = CreateWindowExW(0, L"Static", L"parent", 0x80000000, 0, 0, 200, 100, 0, 0, 0, 0);
    H child = window ? CreateWindowExW(0, L"Static", L"child", 0x40000000, 20, 10, 50, 20, window, 0, 0, 0) : 0;
    CHECK(child && !IsThemeDialogTextureEnabled(window));
    CHECK(DrawThemeParentBackground(0, 0, 0) == HANDLE);
    H dc = GetDC(child);
    int origin[2] = {-1, -1};
    CHECK(dc && SetViewportOrgEx(dc, 3, 4, 0) && DrawThemeParentBackground(child, dc, &box) == 0);
    CHECK(GetViewportOrgEx(dc, origin) && origin[0] == 3 && origin[1] == 4);
    ReleaseDC(child, dc);
    CHECK(ShutdownBlockReasonCreate(window, L"busy") && ShutdownBlockReasonDestroy(window));
    CHECK(!ShutdownBlockReasonCreate(window, 0) && GetLastError() == 87);
    CHECK(!ShutdownBlockReasonCreate(0, L"busy") && GetLastError() == 5);
    DisableProcessWindowsGhosting();
    H bars = CreateWindowExW(0, L"Static", L"bars", 0x40300000, 0, 0, 100, 100, window, 0, 0, 0);
    CHECK(bars && !InitializeFlatSB(bars));
    FlatSB_SetScrollRange(bars, 1, 0, 50, 0);
    FlatSB_SetScrollPos(bars, 1, 7, 0);
    CHECK(FlatSB_GetScrollPos(bars, 1) == 7);
    CHECK(SetScrollPos(bars, 1, 9, 0) == 7);
    CHECK(DestroyWindow(bars) && DestroyWindow(window));

    // Icons: a sign, a folder with its file, wrong sizes and numbers.
    static StockIcon icon;
    icon.size = sizeof icon;
    CHECK(SHGetStockIconInfo(77, 0x101, &icon) == 0 && icon.icon && DestroyIcon(icon.icon));
    CHECK(SHGetStockIconInfo(3, 0x4100, &icon) == 0 && icon.icon && icon.list >= 0 && icon.path[0] == 'C');
    CHECK(DestroyIcon(icon.icon) && SHGetStockIconInfo(3, 0, &icon) == 0 && !icon.icon);
    CHECK(GetFileAttributesW(icon.path) != UINT32_MAX);
    CHECK(SHGetStockIconInfo(181, 0x100, &icon) == 0x80070057);
    icon.size = 4;
    CHECK(SHGetStockIconInfo(3, 0x100, &icon) == 0x80070057);

    // The lists of the shell are objects and handles at once.
    static const U images[] = {0x46eb5926, 0x4017582e, 0x98e8df9f, 0x5009aa8d}, other[] = {1, 2, 3, 4};
    typedef struct {
        U(CALL *query)(H, const void *, H *);
        U(CALL *add)(H);
        U(CALL *release)(H);
        void *more[13];
        U(CALL *size)(H, int *, int *);
        U(CALL *resize)(H, int, int);
        U(CALL *count)(H, int *);
    } Methods;
    icon.size = sizeof icon;
    CHECK(SHGetStockIconInfo(3, 0x4000, &icon) == 0);
    for (int kind = 0; kind < 5; ++kind) {
        static const int sides[] = {11, 49, 0, 49, 0};
        H list = 0, again = 0;
        int w = 0, h = 0, count = 0, side = kind == 2 ? 48 : kind == 4 ? 256 : GetSystemMetrics(sides[kind]);
        CHECK(SHGetImageList(kind, images, &list) == 0 && list);
        const Methods *m = *(const Methods **)list;
        CHECK(m->size(list, &w, &h) == 0 && w == side && h == side);
        CHECK(m->count(list, &count) == 0 && count > icon.list && ImageList_GetImageCount(list) == count);
        H picture = ImageList_GetIcon(list, icon.list, 1);
        CHECK(picture && DestroyIcon(picture));
        CHECK(m->query(list, images, &again) == 0 && again == list && m->query(list, other, &again) == 0x80004002 && !again);
        U refs = m->release(list);
        CHECK(refs && m->release(list) == refs - 1 && ImageList_GetImageCount(list) == count);
    }
    void *none;
    CHECK(SHGetImageList(5, images, &none) == 0x80070057 && SHGetImageList(0, images, 0) == POINTER);
    H own = ImageList_Create(16, 16, 0x21, 1, 1);
    CHECK(own && (*(const Methods **)own)->add(own) == 2 && ImageList_Destroy(own));
    CHECK((*(const Methods **)own)->count(own, &value) == 0 && ImageList_Destroy(own) && !ImageList_Destroy(own));
    CHECK(IsWow64GuestMachineSupported(0x14c, &value) == 0 && value && IsWow64GuestMachineSupported(0xaa64, &value) == 0 && !value);

    // Folders.
    static const W folder[] = L"C:\\Users\\Default\\AppData\\Local\\Temp\\prepare\\one";
    static const W outer[] = L"C:\\Users\\Default\\AppData\\Local\\Temp\\prepare";
    static const W file[] = L"C:\\Users\\Default\\AppData\\Local\\Temp\\prepare\\one\\file.txt";
    RemoveDirectoryW(folder), RemoveDirectoryW(outer);
    CHECK(SHPathPrepareForWriteW(0, 0, L"C:\\", 0) == 0);
    CHECK(SHPathPrepareForWriteW(0, 0, folder, 0) == 0x80070003);
    CHECK(SHPathPrepareForWriteW(0, 0, folder, 2) == 0x80070003); // nobody to ask
    CHECK(SHPathPrepareForWriteW(0, 0, folder, 3) == 0x80070057);
    CHECK(GetFileAttributesW(outer) == UINT32_MAX);
    CHECK(SHPathPrepareForWriteW(0, 0, file, 5) == 0 && GetFileAttributesW(folder) & 16);
    CHECK(GetFileAttributesW(file) == UINT32_MAX && SHPathPrepareForWriteW(0, 0, folder, 1) == 0);
    CHECK(RemoveDirectoryW(folder) && RemoveDirectoryW(outer));
    ExitProcess(0);
}
