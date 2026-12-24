// SPDX-License-Identifier: MIT
// Text Services Framework: thread manager, documents and their focus.
#include <stdint.h>
#include <stddef.h>
typedef uint32_t U;
typedef uintptr_t H;
#define CALL __stdcall
#define API(type) __declspec(dllimport) type CALL
API(U) TF_CreateThreadMgr(void ***);
API(U) TF_GetThreadMgr(void ***);
API(U) CoInitializeEx(void *, U);
API(U) CoCreateInstance(const void *, void *, U, const void *, void ***);
API(H) CreateWindowExW(U, const uint16_t *, const uint16_t *, U, int, int, int, int, H, H, H, void *);
API(int) DestroyWindow(H);
API(H) SetFocus(H);
API(void) ExitProcess(U);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
typedef U(CALL *F1)(void *);
typedef U(CALL *F2)(void *, void *);
typedef U(CALL *F4)(void *, H, void *, void *);
typedef U(CALL *FN)(void *, U, void *, U *);
#define ONE(o, n) ((F1)(((void **)*(o))[n]))(o)
#define TWO(o, n, a) ((F2)(((void **)*(o))[n]))(o, a)
static const U manager_class[4] = {0x529a9e6b, 0x4f236587, 0x7d9c9eab, 0x503c3e68};
static const U manager_id[4] = {0xaa80e801, 0x11d22021, 0x6000e093, 0x6eb867b0};
void mainCRTStartup(void) {
    void **m = 0, **again = 0, **a = 0, **b = 0, **got = 0, **list = 0, **item[3];
    U id = 0, id2 = 0, n = 0;
    CHECK(TF_GetThreadMgr(&m) == 1 && !m);
    CHECK(TF_CreateThreadMgr(0) == 0x80070057u);
    CHECK(TF_CreateThreadMgr(&m) == 0 && m);
    CHECK(TF_GetThreadMgr(&again) == 0 && again == m && ONE(again, 2) == 1);
    CHECK(CoInitializeEx(0, 2) == 0);
    CHECK(CoCreateInstance(manager_class, 0, 1, manager_id, &again) == 0 && again == m && ONE(again, 2) == 1);
    CHECK(ONE(m, 4) == 0x8000ffffu);                                             // Deactivate without Activate
    CHECK(TWO(m, 3, &id) == 0 && id && TWO(m, 3, &id2) == 0 && id == id2);       // Activate
    CHECK(ONE(m, 4) == 0 && ONE(m, 4) == 0 && ONE(m, 4) == 0x8000ffffu);
    CHECK(TWO(m, 7, &got) == 1 && !got);                                         // GetFocus
    CHECK(TWO(m, 5, &a) == 0 && a && TWO(m, 5, &b) == 0 && b && a != b);         // CreateDocumentMgr
    CHECK(TWO(m, 6, &list) == 0 && ((FN)(((void **)*list)[4]))(list, 3, item, &n) == 1 && n == 2);
    CHECK(ONE(item[0], 2) && ONE(item[1], 2) && ONE(list, 2) == 0);
    CHECK(TWO(m, 8, a) == 0 && TWO(m, 7, &got) == 0 && got == a && ONE(got, 2) == 1); // SetFocus
    CHECK(TWO(m, 8, 0) == 0 && TWO(m, 7, &got) == 1 && !got);
    CHECK(TWO(a, 6, &got) == 0 && !got && TWO(a, 8, &list) == 0);                // GetTop, EnumContexts
    CHECK(((FN)(((void **)*list)[4]))(list, 1, item, &n) == 1 && n == 0 && ONE(list, 2) == 0);
    H h = CreateWindowExW(0, L"Static", L"Text", 0x10cf0000, 50, 50, 200, 100, 0, 0, 0, 0);
    CHECK(h);
    F4 associate = (F4)(((void **)*m)[9]);
    CHECK(associate(m, 0x1234, a, &got) == 0x80070057u);
    CHECK(associate(m, h, a, &got) == 0 && !got);
    CHECK(associate(m, h, b, &got) == 0 && got == a && ONE(got, 2) == 1);
    SetFocus(h);
    int focused = 0;
    CHECK(TWO(m, 10, &focused) == 0);                                            // IsThreadFocus
    CHECK(!focused || (TWO(m, 7, &got) == 0 && got == b && ONE(got, 2) == 1));
    CHECK(TWO(m, 8, a) == 0 && TWO(m, 7, &got) == 0 && got == a && ONE(got, 2) == 1);
    CHECK(ONE(a, 2) == 0 && TWO(m, 7, &got) == 1 && !got);                       // focus keeps nothing alive
    CHECK(ONE(m, 2) == 0 && ONE(b, 2) == 0);                                     // manager first
    CHECK(TF_GetThreadMgr(&m) == 1 && !m);
    DestroyWindow(h);
    ExitProcess(0);
}
