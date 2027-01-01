// SPDX-License-Identifier: MIT
// A program uses an empty STATIC as the box around other windows: one of a
// class of its own, a tree view and controls of the desktop. They belong to
// the box, move with it and end with it.
// The exit code names the line of the first failed check.
typedef unsigned U;
#ifdef _M_IX86
typedef unsigned P;
#define STD __stdcall
#else
typedef unsigned long long P;
#define STD
#endif
typedef unsigned short W;
#define API __declspec(dllimport)
API __declspec(noreturn) void STD ExitProcess(U);
API P STD GetModuleHandleA(const char *);
API W STD RegisterClassExW(const void *);
API P STD CreateWindowExW(U, const W *, const W *, U, int, int, int, int, P, P, P, void *);
API P STD DefWindowProcW(P, U, P, P);
API int STD DestroyWindow(P);
API int STD IsWindow(P);
API int STD IsWindowVisible(P);
API int STD ShowWindow(P, int);
API int STD MoveWindow(P, int, int, int, int, int);
API int STD GetWindowRect(P, int *);
API P STD BeginDeferWindowPos(int);
API P STD DeferWindowPos(P, P, P, int, int, int, int, U);
API int STD EndDeferWindowPos(P);
API P STD GetParent(P);
API void STD InitCommonControls(void);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)

static int created, ended;
static P STD procedure(P h, U message, P w, P l) {
    if (message == 1) ++created;
    if (message == 2) ++ended;
    return DefWindowProcW(h, message, w, l);
}
typedef struct { U size, style; P (STD *proc)(P, U, P, P); int more, extra; P module, icon, cursor, brush;
                 const W *menu, *name; P small; } Class;

void mainCRTStartup(void) {
    enum { CHILD = 0x40000000, SHOWN = 0x10000000 };
    const P module = GetModuleHandleA(0);
    InitCommonControls();
    const Class c = {.size = sizeof c, .proc = procedure, .module = module, .brush = 6, .name = L"BoxTest"};
    CHECK(RegisterClassExW(&c));
    const P frame = CreateWindowExW(0, L"BoxTest", L"Box", 0x00cf0000 | SHOWN, 60, 60, 400, 300, 0, 0, module, 0);
    CHECK(frame && created == 1);
    const P box = CreateWindowExW(0, L"STATIC", L"", CHILD | SHOWN, 10, 20, 200, 200, frame, 7, module, 0);
    CHECK(box);
    P inside[4];
    inside[0] = CreateWindowExW(0, L"BoxTest", L"", CHILD | SHOWN, 5, 6, 180, 20, box, 1, module, 0);
    CHECK(inside[0] && created == 2);
    inside[1] = CreateWindowExW(0, L"SysTreeView32", L"", CHILD | SHOWN, 5, 30, 180, 100, box, 2, module, 0);
    CHECK(inside[1]);
    inside[2] = CreateWindowExW(0, L"EDIT", L"text", CHILD | SHOWN, 5, 140, 80, 20, box, 3, module, 0);
    CHECK(inside[2]);
    inside[3] = CreateWindowExW(0, L"STATIC", L"label", CHILD | SHOWN, 95, 140, 80, 20, box, 4, module, 0);
    CHECK(inside[3]);
    // A window in the box is a parent like any other.
    const P deep = CreateWindowExW(0, L"BoxTest", L"", CHILD | SHOWN, 1, 1, 10, 10, inside[0], 5, module, 0);
    CHECK(deep && GetParent(deep) == inside[0] && created == 3);

    int outer[4], before[4], after[4];
    CHECK(GetWindowRect(box, outer) && GetWindowRect(inside[0], before));
    CHECK(before[0] == outer[0] + 5 && before[1] == outer[1] + 6 && before[2] - before[0] == 180);
    CHECK(MoveWindow(box, 40, 60, 200, 200, 1) && GetWindowRect(inside[0], after));
    CHECK(after[0] == before[0] + 30 && after[1] == before[1] + 40);
    for (int i = 0; i < 4; ++i) CHECK(GetParent(inside[i]) == box && IsWindowVisible(inside[i]));
    // One batch may move windows of different parents.
    P batch = BeginDeferWindowPos(2);
    CHECK(batch && (batch = DeferWindowPos(batch, inside[0], 0, 7, 9, 170, 20, 0x14)));
    CHECK((batch = DeferWindowPos(batch, deep, 0, 3, 4, 12, 13, 0x14)) && EndDeferWindowPos(batch));
    CHECK(GetWindowRect(inside[0], before) && GetWindowRect(deep, after) && before[2] - before[0] == 170);
    CHECK(after[0] == before[0] + 3 && after[1] == before[1] + 4 && after[2] - after[0] == 12);
    ShowWindow(box, 0);
    CHECK(!IsWindowVisible(box));
    ShowWindow(box, 5);
    CHECK(IsWindowVisible(box) && IsWindowVisible(inside[0]));

    CHECK(DestroyWindow(box) && !IsWindow(box));
    for (int i = 0; i < 4; ++i) CHECK(!IsWindow(inside[i]));
    CHECK(!IsWindow(deep) && ended == 2);
    CHECK(DestroyWindow(frame) && ended == 3);
    ExitProcess(0);
}
