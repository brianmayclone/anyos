// SPDX-License-Identifier: MIT
// SHGetFileInfoW: icons, image list indices and type names. Exit 0: all right.
typedef unsigned U;
typedef unsigned short W;
typedef unsigned char B;
#ifdef _WIN64
typedef unsigned long long P;
#else
typedef U P;
#endif
#define API __declspec(dllimport)
API void __stdcall ExitProcess(U);
API int __stdcall GetIconInfo(P, void *);
API int __stdcall DestroyIcon(P);
API int __stdcall GetSystemMetrics(int);
API int __stdcall GetObjectW(P, int, void *);
API int __stdcall DeleteObject(P);
API int __stdcall ImageList_GetImageCount(P);
API int __stdcall ImageList_GetIconSize(P, int *, int *);
API U __stdcall RegCreateKeyExW(P, const W *, U, W *, U, U, void *, P *, U *);
API U __stdcall RegSetValueExW(P, const W *, U, U, const void *, U);
API U __stdcall RegCloseKey(P);
API U __stdcall RegDeleteTreeW(P, const W *);
typedef struct { P icon; U index, attributes; W name[260], type[80]; } Info;
API P __stdcall SHGetFileInfoW(const W *, U, Info *, U, U);
#define CHECK(code, ok) do { if (!(ok)) ExitProcess(code); } while (0)
enum { SMALL = 1, NAMED = 0x10, ICON = 0x100, SHOWN = 0x200, TYPE = 0x400, LOCATION = 0x1000, INDEX = 0x4000 };

static Info info;
static int equal(const W *a, const W *b) { while (*a && *a == *b) ++a, ++b; return *a == *b; }
static P ask(const W *path, U attributes, U flags) {
    B *p = (B *)&info;
    for (U i = 0; i < sizeof info; ++i) p[i] = 0;
    return SHGetFileInfoW(path, attributes, &info, sizeof info, flags);
}
static int width(P icon) {
    struct { int icon; U x, y; P mask, color; } parts;
    struct { int type, width, height, stride; W planes, bits; void *data; } bitmap;
    CHECK(80, GetIconInfo(icon, &parts) && GetObjectW(parts.color, sizeof bitmap, &bitmap));
    DeleteObject(parts.mask);
    DeleteObject(parts.color);
    return bitmap.width;
}
static void value(const W *key, const W *text) {
    P h;
    U n = 0;
    while (text[n++]) {}
    CHECK(81, !RegCreateKeyExW((P)(int)0x80000001, key, 0, 0, 0, 0xf003f, 0, &h, 0));
    CHECK(82, !RegSetValueExW(h, 0, 0, 1, text, n * 2));
    RegCloseKey(h);
}

void start(void) {
    // Only a name: an icon in both sizes, the caller owns it.
    CHECK(1, ask(L"report.txt", 0x80, NAMED | ICON | SHOWN | TYPE) == 1 && info.icon);
    CHECK(2, width(info.icon) == GetSystemMetrics(11) && DestroyIcon(info.icon));
    CHECK(3, equal(info.name, L"report.txt") && info.type[0]);
    CHECK(4, ask(L"report.txt", 0x80, NAMED | ICON | SMALL) && width(info.icon) == GetSystemMetrics(49) && DestroyIcon(info.icon));
    CHECK(5, ask(L"a.wxenone", 0x80, NAMED | TYPE) && equal(info.type, L"WXENONE File"));
    CHECK(6, ask(L"nothing", 0x80, NAMED | TYPE) && equal(info.type, L"File"));
    // Equal kinds share an image, others do not. Both lists use the same index.
    P large = ask(L"C:\\a\\one.png", 0x80, NAMED | INDEX);
    U image = info.index;
    CHECK(7, large && ask(L"two.jpg", 0x80, NAMED | INDEX) == large && info.index == image);
    P small = ask(L"two.jpg", 0x80, NAMED | INDEX | SMALL);
    CHECK(8, small && small != large && info.index == image);
    CHECK(9, ask(L"folder", 16, NAMED | INDEX) == large && info.index != image);
    int w, h;
    CHECK(10, ImageList_GetImageCount(large) == 2 && ImageList_GetImageCount(small) == 2);
    CHECK(11, ImageList_GetIconSize(small, &w, &h) && w == GetSystemMetrics(49));
    CHECK(12, ask(L"C:\\Windows", 0, ICON) && DestroyIcon(info.icon));
    CHECK(13, !ask(L"C:\\Windows\\missing.txt", 0, ICON) && !info.icon);
    // The icon a program registered, with and without an index.
    value(L"Software\\Classes\\.wxeicon", L"wxeicon.file");
    value(L"Software\\Classes\\wxeicon.file", L"Test document");
    value(L"Software\\Classes\\wxeicon.file\\DefaultIcon", L"\"%SystemRoot%\\WXEIcons\\audio.ico\",0");
    CHECK(14, ask(L"x.wxeicon", 0x80, NAMED | LOCATION | TYPE) && !info.index && equal(info.type, L"Test document"));
    CHECK(15, equal(info.name, L"C:\\Windows\\WXEIcons\\audio.ico") || equal(info.name, L"C:\\WINDOWS\\WXEIcons\\audio.ico"));
    // One that is missing leads to the common icon instead of none.
    value(L"Software\\Classes\\wxeicon.file\\DefaultIcon", L"C:\\none\\missing.exe,-4");
    CHECK(16, ask(L"x.wxeicon", 0x80, NAMED | ICON) && DestroyIcon(info.icon));
    RegDeleteTreeW((P)(int)0x80000001, L"Software\\Classes\\.wxeicon");
    RegDeleteTreeW((P)(int)0x80000001, L"Software\\Classes\\wxeicon.file");
    CHECK(17, !SHGetFileInfoW(L"a", 0, &info, sizeof info - 1, NAMED | ICON) && !ask(L"a", 0, NAMED | 8 | ICON));
    ExitProcess(0);
}
