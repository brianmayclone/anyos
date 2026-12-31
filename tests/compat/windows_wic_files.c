// SPDX-License-Identifier: MIT
// The imaging component reads icon, bitmap and PNG files from a path, an open
// file and a stream, with every image of an icon. Exit 0 or the failing line.
#include <stddef.h>
#include <stdint.h>
#define API(type) __declspec(dllimport) type __stdcall
typedef uint32_t U;
typedef struct { const void *const *v; } O;
__declspec(noreturn) API(void) ExitProcess(U);
API(uintptr_t) CreateFileW(const uint16_t *, U, U, void *, U, U, uintptr_t);
API(int) WriteFile(uintptr_t, const void *, U, U *, void *);
API(int) SetFilePointerEx(uintptr_t, int64_t, int64_t *, U);
API(int) CloseHandle(uintptr_t);
API(int) DeleteFileW(const uint16_t *);
API(U) WICCreateImagingFactory_Proxy(U, O **);
API(U) CreateStreamOnHGlobal(void *, int, O **);
#define FN(o, i, ...) ((U (__stdcall *)(O *, __VA_ARGS__))(o)->v[i])
#define F0(o, i) ((U (__stdcall *)(O *))(o)->v[i])(o)
#define CHECK(x) if (!(x)) ExitProcess(__LINE__)

// 2 x 2 with alpha, 2 x 1 in two colours with a mask, and 1 x 1 as a PNG.
static const unsigned char icon[] = {
    0,0,1,0,3,0,2,2,0,0,1,0,32,0,64,0,0,0,54,0,0,0,2,1,0,0,1,0,1,0,
    56,0,0,0,118,0,0,0,1,1,0,0,1,0,32,0,70,0,0,0,174,0,0,0,40,0,0,0,2,0,
    0,0,4,0,0,0,1,0,32,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,
    0,0,0,0,19,18,17,64,35,34,33,255,51,50,49,255,67,66,65,0,0,0,0,0,0,0,0,0,40,0,
    0,0,2,0,0,0,2,0,0,0,1,0,1,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,
    0,0,0,0,0,0,0,0,48,32,16,0,255,255,255,0,64,0,0,0,128,0,0,0,137,80,78,71,13,10,
    26,10,0,0,0,13,73,72,68,82,0,0,0,1,0,0,0,1,8,6,0,0,0,31,21,196,137,0,0,0,
    13,73,68,65,84,120,218,99,16,50,9,107,0,0,2,21,1,29,166,211,82,167,0,0,0,0,73,69,78,68,
    174,66,96,130,
};
static const unsigned char bitmap[] = {
    66,77,70,0,0,0,0,0,0,0,54,0,0,0,40,0,0,0,2,0,0,0,1,0,0,0,1,0,32,0,
    0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,51,34,17,0,102,85,
    68,0,
};
static const unsigned char png[] = {
    137,80,78,71,13,10,26,10,0,0,0,13,73,72,68,82,0,0,0,1,0,0,0,1,8,6,0,0,0,31,
    21,196,137,0,0,0,13,73,68,65,84,120,218,99,16,50,9,107,0,0,2,21,1,29,166,211,82,167,0,0,
    0,0,73,69,78,68,174,66,96,130,
};

static O *factory;
static void save(const uint16_t *path, const void *data, U size) {
    U done;
    uintptr_t file = CreateFileW(path, 0x40000000, 0, 0, 2, 0, 0);
    CHECK(file != UINTPTR_MAX && WriteFile(file, data, size, &done, 0) && done == size && CloseHandle(file));
}
static void image(O *d, U index, U w, U h, U type, const U *want, int icon) {
    O *frame, *small;
    U x, y, id[4], got[4];
    CHECK(!FN(d,13,U,O **)(d, index, &frame) && !FN(frame,3,U *,U *)(frame, &x, &y) && x == w && y == h);
    CHECK(!FN(frame,4,U *)(frame, id) && id[0] == 0x6fddc324 && id[3] >> 24 == type);
    CHECK(!FN(frame,7,const void *,U,U,void *)(frame, 0, w * 4, w * h * 4, got));
    for (U i = 0; i < w * h; ++i) CHECK(got[i] == want[i]);
    // Each image of an icon has a thumbnail, others need not have one.
    U hr = FN(frame,10,O **)(frame, &small);
    CHECK(icon ? !hr && !FN(small,3,U *,U *)(small, &x, &y) && x == w && y == h : hr == 0x88982f44);
    if (icon) F0(small,2);
    CHECK(F0(frame,2) == 1);
}
static void codec(O *d, U container, U clsid, const uint16_t *mime, int several) {
    O *info, *same;
    U id[4], n;
    int yes;
    CHECK(!FN(d,5,U *)(d, id) && id[0] == container && !FN(d,6,O **)(d, &info));
    CHECK(!FN(info,4,U *)(info, id) && id[0] == clsid && !FN(factory,6,U *,O **)(factory, id, &same));
    CHECK(!FN(same,11,U *)(same, id) && id[0] == container && !F0(same,2));
    CHECK(!FN(info,17,U,uint16_t *,U *)(info, 0, 0, &n) && n > 4);
    CHECK(!FN(info,21,int *)(info, &yes) && yes == several);
    CHECK(!FN(info,22,const uint16_t *,int *)(info, mime, &yes) && yes);
    CHECK(!FN(info,22,const uint16_t *,int *)(info, u"image/x", &yes) && !yes && !F0(info,2));
}
static void check_icon(O *d) {
    static const U full[] = {0xff313233,0x00414243,0x40111213,0xff212223}, mono[] = {0x00102030,0xffffffff};
    static const U one[] = {0x80123456};
    U n;
    O *no;
    CHECK(!FN(d,12,U *)(d, &n) && n == 3 && FN(d,13,U,O **)(d, 3, &no) == 0x88982f62 && !no);
    image(d, 0, 2, 2, 15, full, 1);
    image(d, 1, 2, 1, 15, mono, 1);
    image(d, 2, 1, 1, 15, one, 1);
    codec(d, 0xa3a860c4, 0xc61bfcdf, u"image/X-Icon", 1);
}
// Our images have no palette, but a program creates one to ask for it.
static void palettes(O *d) {
    static const U colors[] = {0xff102030,0x80405060,0xffffffff};
    O *p, *q, *frame;
    U n, got[4] = {0};
    int alpha, gray;
    CHECK(!FN(factory,9,O **)(factory, &p) && !FN(factory,9,O **)(factory, &q) && !FN(d,13,U,O **)(d, 0, &frame));
    CHECK(FN(frame,6,O *)(frame, p) == 0x88982f45 && F0(frame,2) == 1);
    CHECK(!FN(p,8,U *)(p, &n) && !n && FN(p,9,U,U *,U *)(p, 4, got, &n) == 0x88982f0c);
    CHECK(FN(p,4,const U *,U)(p, colors, 257) == 0x80070057 && !FN(p,4,const U *,U)(p, colors, 3));
    CHECK(!FN(q,6,O *)(q, p) && !FN(q,8,U *)(q, &n) && n == 3 && !FN(q,9,U,U *,U *)(q, 2, got, &n) && n == 2);
    CHECK(got[0] == colors[0] && got[1] == colors[1] && !got[2] && !FN(q,12,int *)(q, &alpha) && alpha);
    CHECK(!FN(q,3,U,int)(q, 10, 0) && !FN(q,9,U,U *,U *)(q, 4, got, &n) && n == 4 && got[1] == 0xff555555);
    CHECK(!FN(q,11,int *)(q, &gray) && gray && !FN(q,12,int *)(q, &alpha) && !alpha && !F0(p,2) && !F0(q,2));
}
#define BY_NAME(path, out) FN(factory,3,const uint16_t *,const void *,U,U,O **)(factory, path, 0, 0x80000000, 0, out)
#define BY_HANDLE(file, out) FN(factory,5,uintptr_t,const void *,U,O **)(factory, file, 0, 1, out)
#define BY_STREAM(s, out) FN(factory,4,O *,const void *,U,O **)(factory, s, 0, 1, out)

void mainCRTStartup(void) {
    static const uint16_t path[] = u"C:\\wxe-image.bin";
    static const U pair[] = {0xff112233,0xff445566}, one[] = {0x80123456};
    O *d, *s;
    int64_t at;
    CHECK(!WICCreateImagingFactory_Proxy(0x236, &factory));
    CHECK(BY_NAME(u"C:\\wxe-no-image.bin", &d) == 0x80070002 && !d);
    save(path, icon, sizeof icon);
    CHECK(!BY_NAME(path, &d) && d);
    check_icon(d);
    palettes(d);
    CHECK(!F0(d,2));
    uintptr_t file = CreateFileW(path, 0x80000000, 1, 0, 3, 0, 0);
    CHECK(file != UINTPTR_MAX && SetFilePointerEx(file, 5, 0, 0) && !BY_HANDLE(file, &d));
    CHECK(SetFilePointerEx(file, 0, &at, 1) && at == 5 && CloseHandle(file));
    check_icon(d);
    CHECK(!F0(d,2));
    CHECK(!CreateStreamOnHGlobal(0, 1, &s) && !FN(s,4,const void *,U,U *)(s, icon, sizeof icon, 0) && !BY_STREAM(s, &d));
    check_icon(d);
    CHECK(!F0(d,2) && !F0(s,2));
    save(path, bitmap, sizeof bitmap);
    CHECK(!BY_NAME(path, &d));
    image(d, 0, 2, 1, 14, pair, 0);
    codec(d, 0x0af1d87e, 0x6b462062, u"image/bmp", 0);
    CHECK(!F0(d,2));
    save(path, png, sizeof png);
    CHECK(!BY_NAME(path, &d));
    image(d, 0, 1, 1, 15, one, 0);
    codec(d, 0x1b7cfaf4, 0x389ea17b, u"image/png", 0);
    CHECK(!F0(d,2));
    save(path, icon, 90); // the first image is cut off
    CHECK(BY_NAME(path, &d) && !d);
    save(path, path, sizeof path);
    CHECK(BY_NAME(path, &d) == 0x88982f07 && !d);
    CHECK(DeleteFileW(path) && !F0(factory,2));
    ExitProcess(0);
}
