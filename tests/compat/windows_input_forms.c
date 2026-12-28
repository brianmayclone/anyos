// SPDX-License-Identifier: MIT
// Where a program wants its text input, in the default context that a window
// of a 32-bit program has. The exit code names the failed check.
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
typedef uintptr_t H;
#define API(type) __declspec(dllimport) type __stdcall
typedef struct { U style; int place[2], area[4]; } Composition;
typedef struct { U index, style; int place[2], area[4]; } Candidate;
typedef struct { uint8_t metrics[28]; W face[32]; } FontW;
typedef struct { uint8_t metrics[28]; char face[32]; } FontA;
API(H) ImmGetContext(H);
API(int) ImmReleaseContext(H, H);
API(int) ImmAssociateContextEx(H, H, U);
API(int) ImmGetCompositionWindow(H, Composition *);
API(int) ImmSetCompositionWindow(H, const Composition *);
API(int) ImmGetCandidateWindow(H, U, Candidate *);
API(int) ImmSetCandidateWindow(H, const Candidate *);
API(int) ImmGetCompositionFontW(H, FontW *);
API(int) ImmSetCompositionFontA(H, const FontA *);
API(int) ImmSetCompositionStringW(H, U, const void *, U, const void *, U);
API(H) CreateWindowExW(U, const W *, const W *, U, int, int, int, int, H, H, H, void *);
API(H) CreateThread(void *, U, U(__stdcall *)(void *), void *, U, U *);
API(U) WaitForSingleObject(H, U);
API(int) GetExitCodeThread(H, U *);
API(U) GetLastError(void);
API(void) SetLastError(U);
__declspec(dllimport) _Noreturn void __stdcall ExitProcess(U);
#define CHECK(n, what) do { if (!(what)) ExitProcess(n); } while (0)

static H first;
// Another thread has a context of its own, and cannot use this one.
static U __stdcall other(void *unused) {
    Composition form;
    (void)unused;
    H window = CreateWindowExW(0, L"STATIC", L"", 0, 0, 0, 50, 50, 0, 0, 0, 0);
    H own = ImmGetContext(window);
    if (!own || own == first) return 1;
    if (ImmGetCompositionWindow(own, &form)) return 2;
    SetLastError(0);
    return ImmGetCompositionWindow(first, &form) || GetLastError() != 6 ? 3 : 0;
}

void __stdcall mainCRTStartup(void) {
    H window = CreateWindowExW(0, L"STATIC", L"", 0, 0, 0, 50, 50, 0, 0, 0, 0);
    CHECK(1, window && (first = ImmGetContext(window)));
    Composition form = {2, {30, 40}, {1, 2, 3, 4}}, form_back;
    CHECK(2, !ImmGetCompositionWindow(first, &form_back) && ImmSetCompositionWindow(first, &form));
    CHECK(3, ImmGetCompositionWindow(first, &form_back) && form_back.style == 2 && form_back.place[1] == 40 && form_back.area[3] == 4);
    Candidate list = {2, 0x40, {5, 6}, {0}}, list_back;
    CHECK(4, ImmSetCandidateWindow(first, &list) && !ImmGetCandidateWindow(first, 1, &list_back));
    CHECK(5, ImmGetCandidateWindow(first, 2, &list_back) && list_back.place[0] == 5);
    CHECK(6, !ImmGetCandidateWindow(first, 4, &list_back) && GetLastError() == 87);
    FontA font = {{16}, "Arial"};
    FontW font_back;
    CHECK(7, !ImmGetCompositionFontW(first, &font_back) && ImmSetCompositionFontA(first, &font));
    CHECK(8, ImmGetCompositionFontW(first, &font_back) && font_back.metrics[0] == 16 && font_back.face[0] == 'A' && font_back.face[4] == 'l' && !font_back.face[5]);
    CHECK(9, !ImmSetCompositionStringW(first, 9, L"x", 2, 0, 0)); // no input method
    U code = 9;
    H thread = CreateThread(0, 0, other, 0, 0, 0);
    CHECK(10, thread && !WaitForSingleObject(thread, 20000) && GetExitCodeThread(thread, &code));
    CHECK(10 + code, !code);
    CHECK(14, !ImmSetCompositionWindow(0, &form) && GetLastError() == 6);
    CHECK(15, ImmReleaseContext(window, first));
    H child = CreateWindowExW(0, L"STATIC", L"", 0x40000000, 0, 0, 9, 9, window, 0, 0, 0);
    CHECK(16, child && ImmGetContext(child) == first);
    CHECK(17, ImmAssociateContextEx(window, 0, 0) && !ImmGetContext(window) && ImmGetContext(child) == first);
    CHECK(18, ImmAssociateContextEx(window, first, 0x20) && !ImmGetContext(window)); // has none, stays so
    CHECK(19, ImmAssociateContextEx(window, 0, 0x10) && ImmGetContext(window) == first);
    CHECK(20, ImmAssociateContextEx(window, 0, 1) && !ImmGetContext(window) && !ImmGetContext(child));
    CHECK(21, ImmAssociateContextEx(window, 0, 0x11) && ImmGetContext(child) == first);
    CHECK(22, !ImmAssociateContextEx(window, 0, 2) && GetLastError() == 87);
    CHECK(23, !ImmAssociateContextEx(window, 0x1234, 0) && GetLastError() == 6);
    ExitProcess(0);
}
