// SPDX-License-Identifier: MIT
// A program with many pictures keeps a device context and a bitmap for each,
// as GTK does. Each keeps its own pixels, and all places can be used again.
// The exit code names the failed check.
#include <stdint.h>
typedef uint32_t U;
typedef uintptr_t H;
#define API(type) __declspec(dllimport) type __stdcall
API(_Noreturn void) ExitProcess(U);
API(H) CreateCompatibleDC(H);
API(int) DeleteDC(H);
API(H) CreateBitmap(int, int, U, U, const void *);
API(H) SelectObject(H, H);
API(int) DeleteObject(H);
API(U) SetPixel(H, int, int, U);
API(U) GetPixel(H, int, int);
API(H) GetDC(H);
API(int) ReleaseDC(H, H);
#define CHECK(n, what) do { if (!(what)) ExitProcess(n); } while (0)
enum { MANY = 600, SPARE = 1200 };
static H contexts[MANY], pictures[MANY], before[MANY], spare[SPARE];

void mainCRTStartup(void) {
    for (int round = 0; round < 3; ++round) {
        for (int i = 0; i < MANY; ++i) {
            CHECK(1, contexts[i] = CreateCompatibleDC(0));
            CHECK(2, pictures[i] = CreateBitmap(4, 4, 1, 32, 0));
            CHECK(3, before[i] = SelectObject(contexts[i], pictures[i]));
            SetPixel(contexts[i], 1, 2, (U)(i + 1) * 0x101);
        }
        for (int i = 0; i < SPARE; ++i) CHECK(4, spare[i] = CreateBitmap(1, 1, 1, 32, 0));
        H screen = GetDC(0);
        CHECK(5, screen && ReleaseDC(0, screen));
        for (int i = 0; i < MANY; ++i) CHECK(6, GetPixel(contexts[i], 1, 2) == (U)(i + 1) * 0x101);
        for (int i = 0; i < SPARE; ++i) CHECK(7, DeleteObject(spare[i]));
        for (int i = 0; i < MANY; ++i) {
            CHECK(8, SelectObject(contexts[i], before[i]) == pictures[i]);
            CHECK(9, DeleteDC(contexts[i]) && DeleteObject(pictures[i]));
        }
        CHECK(10, GetPixel(contexts[5], 1, 2) == 0xffffffff);
    }
    ExitProcess(0);
}
