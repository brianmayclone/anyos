// SPDX-License-Identifier: MIT
// Input contexts without an input method. The exit code names the failed check.
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
typedef uintptr_t H;
#define API __declspec(dllimport)
typedef struct { U style; int place[2], area[4]; } Composition;
typedef struct { U index, style; int place[2], area[4]; } Candidate;
typedef struct { uint8_t metrics[28]; W face[32]; } FontW;
typedef struct { uint8_t metrics[28]; char face[32]; } FontA;
API H ImmCreateContext(void);
API int ImmDestroyContext(H);
API H ImmGetContext(H);
API H ImmAssociateContext(H, H);
API int ImmAssociateContextEx(H, H, U);
API int ImmReleaseContext(H, H);
API int ImmGetOpenStatus(H);
API int ImmSetOpenStatus(H, int);
API int ImmGetConversionStatus(H, U *, U *);
API int ImmSetConversionStatus(H, U, U);
API int ImmGetCompositionWindow(H, Composition *);
API int ImmSetCompositionWindow(H, const Composition *);
API int ImmGetCandidateWindow(H, U, Candidate *);
API int ImmSetCandidateWindow(H, const Candidate *);
API int ImmGetCompositionFontW(H, FontW *);
API int ImmSetCompositionFontA(H, const FontA *);
API int ImmGetCompositionStringW(H, U, void *, U);
API int ImmNotifyIME(H, U, U, U);
API H CreateWindowExW(U, const W *, const W *, U, int, int, int, int, H, H, H, void *);
API int DestroyWindow(H);
API U GetLastError(void);
API _Noreturn void ExitProcess(U);
#define CHECK(n, what) do { if (!(what)) ExitProcess(n); } while (0)

void mainCRTStartup(void) {
    H window = CreateWindowExW(0, L"STATIC", L"", 0, 0, 0, 50, 50, 0, 0, 0, 0);
    CHECK(1, window);
    H first = ImmCreateContext(), second = ImmCreateContext();
    CHECK(2, first && second && first != second);
    CHECK(3, !ImmGetOpenStatus(first) && ImmSetOpenStatus(first, 5) && ImmGetOpenStatus(first) == 1 && !ImmGetOpenStatus(second));
    U mode = 9, sentence = 9;
    CHECK(4, ImmGetConversionStatus(first, &mode, &sentence) && !mode && !sentence);
    CHECK(5, ImmSetConversionStatus(first, 1, 8) && ImmGetConversionStatus(first, &mode, &sentence) && mode == 1 && sentence == 8);
    Composition form = {2, {30, 40}, {1, 2, 3, 4}}, form_back;
    CHECK(6, !ImmGetCompositionWindow(first, &form_back) && ImmSetCompositionWindow(first, &form));
    CHECK(7, ImmGetCompositionWindow(first, &form_back) && form_back.style == 2 && form_back.place[1] == 40 && form_back.area[3] == 4);
    Candidate list = {2, 0x40, {5, 6}, {0}}, list_back;
    CHECK(8, ImmSetCandidateWindow(first, &list) && !ImmGetCandidateWindow(first, 1, &list_back));
    CHECK(9, ImmGetCandidateWindow(first, 2, &list_back) && list_back.place[0] == 5 && !ImmGetCandidateWindow(first, 4, &list_back));
    FontA font = {{16}, "Arial"};
    FontW font_back;
    CHECK(10, !ImmGetCompositionFontW(first, &font_back) && ImmSetCompositionFontA(first, &font));
    CHECK(11, ImmGetCompositionFontW(first, &font_back) && font_back.metrics[0] == 16 && font_back.face[0] == 'A' && font_back.face[4] == 'l' && !font_back.face[5]);
    CHECK(12, !ImmGetCompositionStringW(first, 8, 0, 0) && ImmNotifyIME(first, 0x15, 4, 0));

    ImmAssociateContext(window, first);
    CHECK(13, ImmGetContext(window) == first && ImmReleaseContext(window, first));
    CHECK(14, ImmAssociateContext(window, second) == first && ImmAssociateContext(window, 0) == second && !ImmGetContext(window));
    CHECK(15, ImmAssociateContextEx(window, first, 0x20) && !ImmGetContext(window)); // it had none
    CHECK(16, ImmAssociateContextEx(window, first, 0) && ImmGetContext(window) == first);
    CHECK(17, ImmDestroyContext(first) && !ImmGetContext(window) && !ImmDestroyContext(first) && GetLastError() == 6);
    H third = ImmCreateContext(); // may reuse the place, not the handle
    CHECK(18, third && third != first && !ImmSetOpenStatus(first, 1) && !ImmGetOpenStatus(third));
    CHECK(19, !ImmAssociateContextEx(window, first, 0) && GetLastError() == 6);
    CHECK(20, DestroyWindow(window) && !ImmGetContext(window) && GetLastError() == 1400);
    ExitProcess(0);
}
