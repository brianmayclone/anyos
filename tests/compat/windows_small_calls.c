// SPDX-License-Identifier: MIT
// HeapLock, scroll bar positions, GDI+ pens and bitmap resources, and text
// functions of Shlwapi and the C runtime. Exit 0, or the line.
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
typedef uintptr_t H;
#define API(type) __declspec(dllimport) type __stdcall
#define CRT(type) __declspec(dllimport) type __cdecl
API(void) ExitProcess(U);
API(U) GetLastError(void);
API(H) GetProcessHeap(void);
API(void *) HeapAlloc(H, U, size_t);
API(int) HeapFree(H, U, void *);
API(int) HeapLock(H);
API(int) HeapUnlock(H);
API(H) CreateThread(void *, size_t, U(__stdcall *)(void *), void *, U, U *);
API(U) WaitForSingleObject(H, U);
API(int) StrToIntExW(const W *, U, int *);
API(int) StrToInt64ExW(const W *, U, int64_t *);
API(int) PathRenameExtensionW(W *, const W *);
API(int) GetScrollBarInfo(H, int, void *);
API(H) CreateWindowExW(U, const W *, const W *, U, int, int, int, int, H, H, H, void *);
API(int) SetScrollInfo(H, int, const void *, int);
API(int) DestroyWindow(H);
API(W) RegisterClassW(const void *);
API(intptr_t) DefWindowProcW(H, U, H, intptr_t);
API(int) GdiplusStartup(H *, const void *, void *);
API(int) GdipCreateBitmapFromScan0(int, int, int, int, void *, void **);
API(int) GdipGetImageGraphicsContext(void *, void **);
API(int) GdipGraphicsClear(void *, U);
API(int) GdipCreatePen1(U, float, int, void **);
API(int) GdipDeletePen(void *);
API(int) GdipDrawLineI(void *, void *, int, int, int, int);
API(int) GdipBitmapGetPixel(void *, int, int, U *);
API(int) GdipCreateBitmapFromResource(H, const W *, void **);
API(int) GdipGetImageWidth(void *, U *);
API(H) GetModuleHandleW(const W *);
API(void *) GetProcAddress(H, const char *);
API(H) LoadLibraryW(const W *);
API(int) CoInitializeEx(void *, U);
API(int) CreateStreamOnHGlobal(H, int, void **);
API(int) CoMarshalInterThreadInterfaceInStream(const void *, void *, void **);
API(int) CoGetInterfaceAndReleaseStream(void *, const void *, void **);
API(int) CoMarshalInterface(void *, const void *, void *, U, void *, U);
API(int) CoReleaseMarshalData(void *);
CRT(size_t) wcsspn(const W *, const W *);
CRT(int) _strlwr_s(char *, size_t);
CRT(void) _swab(char *, char *, int);
CRT(float) wcstof(const W *, W **);
CRT(double) lgamma(double);
int _fltused;
void *memcpy(void *to, const void *from, size_t n) {
    for (size_t i = 0; i < n; ++i) ((volatile char *)to)[i] = ((const char *)from)[i];
    return to;
}
void *memset(void *to, int value, size_t n) {
    for (size_t i = 0; i < n; ++i) ((volatile char *)to)[i] = (char)value;
    return to;
}
extern char __ImageBase;
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)

static volatile U done;
static U __stdcall allocate(void *heap) {
    void *p = HeapAlloc((H)heap, 0, 100);
    done = 1;
    return HeapFree((H)heap, 0, p);
}
static int near(double a, double b) { return a - b < 1e-13 && b - a < 1e-13; }

void start(void) {
    H heap = GetProcessHeap();
    CHECK(!HeapUnlock(heap) && HeapLock(heap) && HeapLock(heap));
    H thread = CreateThread(0, 0, allocate, (void *)heap, 0, 0);
    CHECK(WaitForSingleObject(thread, 200) == 258 && !done);
    void *own = HeapAlloc(heap, 0, 100);
    CHECK(own && HeapFree(heap, 0, own) && HeapUnlock(heap));
    CHECK(WaitForSingleObject(thread, 50) == 258 && !done);
    CHECK(HeapUnlock(heap) && !WaitForSingleObject(thread, 5000) && done && !HeapUnlock(heap));

    int v = 0;
    int64_t wide = 0;
    CHECK(StrToIntExW(L" -42x", 0, &v) && v == -42 && StrToIntExW(L"0x1F", 1, &v) && v == 31 && !StrToIntExW(L"x", 0, &v));
    CHECK(StrToInt64ExW(L"-5000000000", 0, &wide) && wide == -5000000000ll);
    W path[260] = L"C:\\a.b\\name.old";
    CHECK(PathRenameExtensionW(path, L".new") && path[11] == '.' && path[12] == 'n' && !path[15]);
    W bare[260] = L"C:\\a.b\\name";
    CHECK(PathRenameExtensionW(bare, L".x") && bare[11] == '.' && bare[12] == 'x' && !bare[13]);
    CHECK(wcsspn(L"aabbc", L"ab") == 4 && !wcsspn(L"x", L"") && wcsspn(L"ab", L"ba") == 2);
    char text[8] = "AbC9";
    CHECK(!_strlwr_s(text, 8) && text[0] == 'a' && text[2] == 'c' && text[3] == '9');
    char swapped[5] = {0};
    _swab(text, swapped, 5);
    CHECK(swapped[0] == 'b' && swapped[1] == 'a' && swapped[2] == '9' && swapped[3] == 'c' && !swapped[4]);
    W *end;
    CHECK(wcstof(L"2.5z", &end) == 2.5f && *end == 'z');
    CHECK(near(lgamma(1), 0) && near(lgamma(5), 3.1780538303479458) && near(lgamma(0.5), 0.57236494292470008));
    CHECK(near(lgamma(-0.5), 1.2655121234846454) && near(lgamma(100), 359.13420536957540));

    // The system libraries below Advapi32 have the registry as well.
    CHECK(GetProcAddress(GetModuleHandleW(L"kernel32.dll"), "RegOpenKeyExW"));
    CHECK(GetProcAddress(GetModuleHandleW(L"kernel32.dll"), "RegCloseKey"));
    if (sizeof(void *) == 8) { // C++/CLI lets managed exceptions pass while it unwinds
        struct { U code, flags; } managed = {0xe0434352, 2};
        void *pointers[2] = {&managed, 0};
        int (*filter)(void **) = (int (*)(void **))GetProcAddress(LoadLibraryW(L"vcruntime140.dll"), "__FrameUnwindFilter");
        CHECK(filter && !filter(pointers));
    }

    // An object travels through a stream once.
    static const unsigned char unknown[16] = {[8] = 0xc0, [15] = 0x46};
    void *object = 0, *stream = 0, *result = 0;
    CHECK(!CoInitializeEx(0, 0) && !CreateStreamOnHGlobal(0, 1, &object));
    CHECK(!CoMarshalInterThreadInterfaceInStream(unknown, object, &stream) && stream);
    CHECK(!CoGetInterfaceAndReleaseStream(stream, unknown, &result) && result);
    CHECK(!CreateStreamOnHGlobal(0, 1, &stream) && !CoMarshalInterface(stream, unknown, object, 3, 0, 0));
    int(__stdcall ***methods)(void *, int64_t, U, void *) = stream;
    CHECK(!(*methods)[5](stream, 0, 0, 0) && !CoReleaseMarshalData(stream));
    CHECK(!(*methods)[5](stream, 0, 0, 0) && CoReleaseMarshalData(stream) < 0);

    H token = 0;
    struct { U version; void *callback; int a, b; } input = {1, 0, 0, 0};
    void *image = 0, *g = 0, *pen = 0, *picture = 0;
    U p = 0, q = 0;
    CHECK(!GdiplusStartup(&token, &input, 0) && !GdipCreateBitmapFromScan0(20, 20, 0, 0x26200a, 0, &image));
    CHECK(!GdipGetImageGraphicsContext(image, &g) && !GdipGraphicsClear(g, 0x80112233));
    CHECK(!GdipBitmapGetPixel(image, 19, 19, &p) && p == 0x80112233);
    CHECK(!GdipCreatePen1(0xffff0000, 1, 2, &pen) && !GdipDrawLineI(g, pen, 2, 2, 12, 7));
    CHECK(!GdipBitmapGetPixel(image, 2, 2, &p) && p == 0xffff0000 && !GdipBitmapGetPixel(image, 12, 7, &q) && q == p);
    U set = 0;
    for (int y = 0; y < 20; ++y)
        for (int x = 0; x < 20; ++x) {
            CHECK(!GdipBitmapGetPixel(image, x, y, &p));
            set += p == 0xffff0000;
        }
    CHECK(set == 11 && !GdipDeletePen(pen));
    CHECK(!GdipCreateBitmapFromResource((H)&__ImageBase, (const W *)5, &picture));
    CHECK(!GdipGetImageWidth(picture, &p) && p == 2 && !GdipBitmapGetPixel(picture, 0, 0, &p) && p == 0xff0000ff);
    CHECK(GdipCreateBitmapFromResource((H)&__ImageBase, (const W *)6, &picture) == 2);

    struct { U style; void *proc; int extra[2]; H module, icon, cursor, brush; const W *menu, *name; } type = {
        .proc = (void *)DefWindowProcW, .module = (H)&__ImageBase, .name = L"ScrollTest"};
    CHECK(RegisterClassW(&type));
    H window = CreateWindowExW(0, L"ScrollTest", L"", 0x00cf0000 | 0x200000, 50, 60, 300, 400, 0, 0, 0, 0);
    struct { U size, mask; int min, max; U page; int pos, track; } scroll = {28, 7, 0, 99, 10, 45, 0};
    int bar[15] = {60};
    CHECK(window);
    SetScrollInfo(window, 1, &scroll, 0);
    CHECK(GetScrollBarInfo(window, -5, bar) && !bar[9] && bar[6] > bar[5] && bar[7] > bar[6]);
    CHECK(bar[3] > bar[1] && bar[4] > bar[2] && bar[7] <= bar[4] - bar[2] - bar[5]);
    CHECK(GetScrollBarInfo(window, -6, bar) && bar[9] == 0x8000);
    bar[0] = 59;
    CHECK(!GetScrollBarInfo(window, -5, bar) && GetLastError() == 87);
    DestroyWindow(window);
    ExitProcess(0);
}
