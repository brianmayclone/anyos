// SPDX-License-Identifier: MIT
// The AutoComplete class of the shell: its interfaces, options and references.
#include <stdint.h>
#define API(type) __declspec(dllimport) type __stdcall
#define CALL __stdcall
typedef uint32_t U; typedef uint16_t W; typedef uintptr_t H;
typedef struct { U a; W b, c; uint8_t d[8]; } Guid;
API(__declspec(noreturn) void) ExitProcess(U);
API(int) CoInitialize(void *);
API(int) CoCreateInstance(const Guid *, void *, U, const Guid *, void **);
typedef struct { U size, style; void *proc; int extra, more; H module, icon, cursor, brush; const W *menu, *name; H small; } Class;
API(W) RegisterClassExW(const Class *);
API(H) DefWindowProcW(H, U, H, H);
API(H) CreateWindowExW(U, const W *, const W *, U, int, int, int, int, H, H, H, void *);
#define CHECK(n, x) do { if (!(x)) ExitProcess(n); } while (0)
static const Guid cls = {0x00bb2763, 0x6a77, 0x11d0, {0xa5, 0x35, 0, 0xc0, 0x4f, 0xd7, 0xd0, 0x62}},
    unknown = {0, 0, 0, {0xc0, 0, 0, 0, 0, 0, 0, 0x46}},
    complete2 = {0xeac04bc0, 0x3791, 0x11d2, {0xbb, 0x95, 0, 0x60, 0x97, 0x7b, 0x46, 0x4c}},
    list = {0x3cd141f4, 0x3c6a, 0x11d2, {0xbc, 0xaa, 0, 0xc0, 0x4f, 0xd9, 0x29, 0xdb}};

typedef struct { const void *const *vt; int refs; } Words;
static int CALL words_query(Words *w, const Guid *iid, void **out) { return (void)w, (void)iid, *out = 0, (int)0x80004002; }
static U CALL words_add(Words *w) { return ++w->refs; }
static U CALL words_release(Words *w) { return --w->refs; }
static const void *const words_table[] = {words_query, words_add, words_release};

typedef struct { const void *const *vt; } Object;
#define METHOD(o, i, type, ...) ((type)(o)->vt[i])(__VA_ARGS__)
typedef int(CALL *Query)(void *, const Guid *, void **);
typedef U(CALL *Count)(void *);
typedef int(CALL *Init)(void *, H, void *, const W *, const W *);
typedef int(CALL *Set)(void *, U);
typedef int(CALL *Get)(void *, U *);
typedef int(CALL *Status)(void *, U *, W **);

void start(void) {
    Words words = {words_table, 1};
    Object *o, *down, *same;
    U value = 1;
    W *text;
    CHECK(1, CoInitialize(0) == 0);
    CHECK(2, CoCreateInstance(&cls, 0, 1, &complete2, (void **)&o) == 0 && o);
    Class top = {.size = sizeof top, .proc = DefWindowProcW, .name = L"WXE complete"};
    CHECK(12, RegisterClassExW(&top));
    H parent = CreateWindowExW(0, top.name, L"", 0x00cf0000, 0, 0, 300, 100, 0, 0, 0, 0);
    H edit = CreateWindowExW(0, L"EDIT", L"", 0x50000000, 0, 0, 100, 20, parent, 1, 0, 0);
    CHECK(3, parent && edit);
    CHECK(4, METHOD(o, 3, Init, o, 0, &words, 0, 0) < 0 && words.refs == 1);
    CHECK(5, METHOD(o, 3, Init, o, edit, &words, 0, 0) == 0 && words.refs == 2);
    CHECK(6, METHOD(o, 4, Set, o, 0) == 0 && METHOD(o, 4, Set, o, 1) == 0);
    CHECK(7, METHOD(o, 5, Set, o, 0x11) == 0 && METHOD(o, 6, Get, o, &value) == 0 && value == 0x11);
    CHECK(8, METHOD(o, 0, Query, o, &list, (void **)&down) == 0 && down);
    CHECK(9, METHOD(down, 3, Status, down, &value, &text) == 0 && !value && !text);
    CHECK(10, METHOD(down, 0, Query, down, &unknown, (void **)&same) == 0 && same == o);
    METHOD(same, 2, Count, same);
    METHOD(down, 2, Count, down);
    CHECK(11, METHOD(o, 2, Count, o) == 0 && words.refs == 1);
    ExitProcess(0);
}
