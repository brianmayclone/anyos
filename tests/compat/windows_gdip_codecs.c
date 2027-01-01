// SPDX-License-Identifier: MIT
// The encoders of GDI+: every listed format writes a picture that loads again
// with the same pixels, and the BMP file has the layout of Windows.
#include <stddef.h>
#include <stdint.h>
#define API __declspec(dllimport)
#define NT __stdcall
typedef uint32_t u32;
typedef uint16_t u16;
typedef uint8_t u8;
typedef struct {
    u8 clsid[16], format[16];
    const u16 *name, *dll, *description, *extensions, *mime;
    u32 flags, version, count, size;
    const u8 *signature, *mask;
} Codec;
API void NT ExitProcess(u32);
API u32 NT GetTempPathW(u32, u16 *);
API u32 NT GetTempFileNameW(const u16 *, const u16 *, u32, u16 *);
API int NT DeleteFileW(const u16 *);
API void *NT CreateFileW(const u16 *, u32, u32, void *, u32, u32, void *);
API int NT ReadFile(void *, void *, u32, u32 *, void *);
API int NT WriteFile(void *, const void *, u32, u32 *, void *);
API int NT CloseHandle(void *);
API u32 NT CreateStreamOnHGlobal(void *, int, void **);
API int NT GdiplusStartup(uintptr_t *, const void *, void *);
API int NT GdipCreateBitmapFromScan0(int, int, int, int, void *, void **);
API int NT GdipBitmapGetPixel(void *, int, int, u32 *);
API int NT GdipDisposeImage(void *);
API int NT GdipGetImageEncodersSize(u32 *, u32 *);
API int NT GdipGetImageEncoders(u32, u32, void *);
API int NT GdipSaveImageToStream(void *, void *, const void *, const void *);
API int NT GdipSaveImageToFile(void *, const u16 *, const void *, const void *);
API int NT GdipLoadImageFromFile(const u16 *, void **);
API int NT GdipLoadImageFromStream(void *, void **);
#define CHECK(n, x) do { if (!(x)) ExitProcess(n); } while (0)
static int same(const u16 *a, const u16 *b) {
    while (*a && *a == *b) ++a, ++b;
    return *a == *b;
}
static u32 get(const u8 *p) { return p[0] | p[1] << 8 | p[2] << 16 | (u32)p[3] << 24; }
void start(void) {
    struct { u32 version; void *callback; int thread, codecs; } input = {1, 0, 0, 0};
    uintptr_t token;
    static uintptr_t memory[512];
    u32 count = 0, size = 0;
    CHECK(1, GdipGetImageEncodersSize(&count, &size) == 18); // not started
    CHECK(2, !GdiplusStartup(&token, &input, 0));
    CHECK(3, !GdipGetImageEncodersSize(&count, &size) && count && size <= sizeof memory);
    CHECK(4, GdipGetImageEncoders(count, size - 1, memory) == 2 && !GdipGetImageEncoders(count, size, memory));
    const Codec *codec = (const Codec *)memory, *bmp = 0, *png = 0;
    // Three pixels wide, so that rows of 24 bits need padding.
    u32 values[] = {0xff102030, 0xff405060, 0xff708090, 0xffa0b0c0, 0xff010203, 0xfffefdfc}, pixel;
    u16 dir[260], file[260];
    CHECK(5, GetTempPathW(260, dir) && GetTempFileNameW(dir, L"GDP", 0, file));
    void *source, *back, *stream;
    CHECK(6, !GdipCreateBitmapFromScan0(3, 2, 12, 0x22009, values, &source));
    for (u32 i = 0; i < count; ++i) {
        CHECK(10, codec[i].mime && (const u8 *)codec[i].mime < (u8 *)memory + size && codec[i].signature && codec[i].size);
        if (same(codec[i].mime, L"image/bmp")) bmp = codec + i;
        if (same(codec[i].mime, L"image/png")) png = codec + i;
        CHECK(11, !GdipSaveImageToFile(source, file, codec[i].clsid, 0) && !GdipLoadImageFromFile(file, &back));
        for (int p = 0; p < 6; ++p) CHECK(12, !GdipBitmapGetPixel(back, p % 3, p / 3, &pixel) && pixel == values[p]);
        CHECK(13, !GdipDisposeImage(back));
        CHECK(14, !CreateStreamOnHGlobal(0, 1, &stream) && !GdipSaveImageToStream(source, stream, codec[i].clsid, 0));
        CHECK(15, !GdipLoadImageFromStream(stream, &back) && !GdipBitmapGetPixel(back, 2, 1, &pixel) && pixel == values[5]);
        CHECK(16, !GdipDisposeImage(back) && !((u32(NT *)(void *))(*(void ***)stream)[2])(stream));
    }
    CHECK(20, bmp && png);
    CHECK(21, !GdipSaveImageToFile(source, file, bmp->clsid, 0));
    static u8 data[256];
    u32 done = 0;
    void *h = CreateFileW(file, 0x80000000, 7, 0, 3, 0, 0);
    CHECK(22, h != (void *)-1 && ReadFile(h, data, sizeof data, &done, 0) && CloseHandle(h));
    CHECK(23, done == 54 + 24 && data[0] == 'B' && data[1] == 'M' && get(data + 2) == done && get(data + 10) == 54);
    CHECK(24, get(data + 14) == 40 && get(data + 18) == 3 && get(data + 22) == 2 && data[28] == 24 && !get(data + 30));
    CHECK(25, data[54] == 0xc0 && data[56] == 0xa0 && data[66] == 0x30); // the last row comes first, blue first
    // A PNG may end before the containing stream does. Its IEND and CRC
    // must still be present and valid, including when a suffix follows.
    CHECK(30, !GdipSaveImageToFile(source, file, png->clsid, 0));
    h = CreateFileW(file, 0x80000000, 7, 0, 3, 0, 0);
    CHECK(31, h != (void *)-1 && ReadFile(h, data, sizeof data, &done, 0) && CloseHandle(h));
    CHECK(32, done >= 12 && done < sizeof data && data[done - 8] == 'I' && data[done - 5] == 'D');
    data[done] = 0xb7;
    for (int test = 0; test < 3; ++test) {
        u32 length = test == 2 ? done - 1 : done + 1, written;
        if (test == 1) data[done - 1] ^= 1;
        h = CreateFileW(file, 0x40000000, 0, 0, 2, 0, 0);
        CHECK(33, h != (void *)-1 && WriteFile(h, data, length, &written, 0) && written == length && CloseHandle(h));
        back = (void *)1;
        int result = GdipLoadImageFromFile(file, &back);
        if (!test) {
            CHECK(34, !result && back && !GdipBitmapGetPixel(back, 2, 1, &pixel) && pixel == values[5]);
            CHECK(35, !GdipDisposeImage(back));
        } else CHECK(36, result && !back);
    }
    u8 wrong[16] = {0};
    CHECK(26, GdipSaveImageToFile(source, file, wrong, 0) == 13 && DeleteFileW(file));
    ExitProcess(0);
}
