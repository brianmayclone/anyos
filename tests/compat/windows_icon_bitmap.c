// SPDX-License-Identifier: MIT
// An icon becomes an imaging component bitmap with its transparency.
// Exit 0, or the failing line.
#include <stdint.h>
#define API __declspec(dllimport)
#define CALL __stdcall
typedef unsigned U;
typedef uintptr_t H;
typedef struct Object { void *const *v; } Object;
typedef struct { U icon, x, y; H mask, color; } IconInfo;
API __declspec(noreturn) void CALL ExitProcess(U);
API H CALL CreateBitmap(int, int, U, U, const void *);
API int CALL DeleteObject(H);
API H CALL CreateIconIndirect(const IconInfo *);
API int CALL DestroyIcon(H);
API U CALL WICCreateImagingFactory_Proxy(U, Object **);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
#define METHOD(object, slot, ...) ((U(CALL *)(void *, __VA_ARGS__))(object)->v[slot])
#define DROP(object) ((U(CALL *)(void *))(object)->v[2])(object)

void CALL start(void) {
    static const U pixels[4] = {0xff102030, 0x80402010, 0, 0xffffffff};
    static const uint8_t none[4] = {0};
    Object *factory, *bitmap = (Object *)1;
    CHECK(!WICCreateImagingFactory_Proxy(0x236, &factory));
    CHECK(METHOD(factory, 22, H, Object **)(factory, 0, &bitmap) && !bitmap);
    IconInfo info = {1, 0, 0, CreateBitmap(2, 2, 1, 1, none), CreateBitmap(2, 2, 1, 32, pixels)};
    H icon = CreateIconIndirect(&info);
    CHECK(info.mask && info.color && icon);
    CHECK(DeleteObject(info.mask) && DeleteObject(info.color));
    CHECK(!METHOD(factory, 22, H, Object **)(factory, icon, &bitmap) && bitmap);
    CHECK(DestroyIcon(icon)); // the bitmap is a copy
    U width = 0, height = 0, format[4] = {0}, out[4] = {0};
    CHECK(!METHOD(bitmap, 3, U *, U *)(bitmap, &width, &height) && width == 2 && height == 2);
    CHECK(!METHOD(bitmap, 4, U *)(bitmap, format) && format[3] >> 24 == 15); // 32bppBGRA
    CHECK(!METHOD(bitmap, 7, const void *, U, U, void *)(bitmap, 0, 8, 16, out));
    for (int i = 0; i < 4; ++i) CHECK(out[i] == pixels[i]);
    CHECK(!DROP(bitmap));
    DROP(factory);
    ExitProcess(0);
}
