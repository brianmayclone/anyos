// SPDX-License-Identifier: MIT
// DrawText shortens a line that is too wide. Exit code 0, or the number of the
// line that failed.
#include <stddef.h>
#include <stdint.h>
typedef uintptr_t H;
typedef struct { int left, top, right, bottom; } Rect;
#ifdef ELLIPSIS_HOST
// Every character is ten pixels wide, an ampersand marks the next one.
#include <stdio.h>
#include <stdlib.h>
static int plain(const uint16_t *s, int n, Rect *r, uint32_t flags) {
    int w = 0;
    for (int i = 0; i < n; ++i) {
        if (!(flags & 0x800) && s[i] == '&' && ++i == n) break;
        w += 10;
    }
    if (flags & 0x400) r->right = r->left + w, r->bottom = r->top + 16;
    return 16;
}
static int DrawTextW(H dc, const uint16_t *s, int n, Rect *r, uint32_t flags);
#include "../../libs/libwxecore/gdi_ellipsis.h"
static int DrawTextW(H dc, const uint16_t *s, int n, Rect *r, uint32_t flags) {
    int done;
    if (flags & DT_ELLIPSIS && ellipsis_draw(dc, s, n, r, flags, &done)) return done;
    if (n < 0) for (n = 0; s[n]; ++n) {}
    return plain(s, n, r, flags);
}
#define FAIL(line) (printf("line %d\n", line), exit(1))
#define TEXT(s) u##s
#else
#define API(type) __declspec(dllimport) type __stdcall
API(__declspec(noreturn) void) ExitProcess(uint32_t);
API(H) CreateCompatibleDC(H);
API(int) DeleteDC(H);
API(H) GetStockObject(int);
API(H) SelectObject(H, H);
API(int) DrawTextW(H, const uint16_t *, int, Rect *, uint32_t);
API(int) DrawTextA(H, const char *, int, Rect *, uint32_t);
#define FAIL(line) ExitProcess(line)
#define TEXT(s) ((const uint16_t *)L##s)
#endif
#define CHECK(x) do { if (!(x)) FAIL(__LINE__); } while (0)
enum { CALC = 0x400, LINE = 0x20, LITERAL = 0x800, PATH = 0x4000, END = 0x8000, MODIFY = 0x10000, WORD = 0x40000 };
static uint16_t text[300];
static H dc;
static int length(const uint16_t *s) { int n = 0; while (s[n]) ++n; return n; }
static int same(const uint16_t *a, const uint16_t *b) {
    while (*a && *a == *b) ++a, ++b;
    return *a == *b;
}
static int width(const uint16_t *s, uint32_t flags) {
    Rect r = {0};
    CHECK(DrawTextW(dc, s, -1, &r, CALC | LINE | (flags & LITERAL)));
    return r.right;
}
// Shortens S to WIDE pixels and returns the length of the new text.
static int cut(const uint16_t *s, int wide, uint32_t flags) {
    for (int i = 0; i < 300; ++i) text[i] = 0x7e7e;
    int n = 0;
    do text[n] = s[n]; while (s[n++]);
    Rect r = {5, 7, 5 + wide, 9};
    CHECK(DrawTextW(dc, text, -1, &r, flags | CALC | LINE | MODIFY));
    for (int i = n + 4; i < 300; ++i) CHECK(text[i] == 0x7e7e);
    CHECK(r.left == 5 && r.right - 5 == width(text, flags));
    return length(text);
}
static int starts(const uint16_t *s, int n) {
    for (int i = 0; i < n; ++i) if (text[i] != s[i]) return 0;
    return 1;
}
static int dots(int at) { return text[at] == '.' && text[at + 1] == '.' && text[at + 2] == '.'; }
static void run(void) {
    const uint16_t *words = TEXT("The quick brown fox jumps over the lazy dog"), *path = TEXT("C:\\Program Files\\Some Company\\Product\\read me.txt");
    const int whole = width(words, 0);
    // What fits stays.
    CHECK(cut(words, whole, END) == length(words) && same(text, words));
    CHECK(cut(words, whole, WORD) == length(words) && same(text, words));
    int n = cut(words, whole / 2, END);
    CHECK(n > 6 && n < length(words) && dots(n - 3) && starts(words, n - 3) && width(text, 0) <= whole / 2);
    // One character more would not have fitted.
    text[n - 3] = words[n - 3], text[n - 2] = text[n - 1] = text[n] = '.', text[n + 1] = 0;
    CHECK(width(text, 0) > whole / 2);
    // The first character stays however narrow the place is.
    CHECK(cut(words, 1, END) == 4 && dots(1) && text[0] == 'T');
    CHECK(cut(TEXT("ab"), 1, END) == 4 && dots(1) && text[0] == 'a');
    CHECK(cut(TEXT("a"), 1, END) == 1);
    // A path loses the folders in front of its name.
    n = cut(path, width(path, 0) * 2 / 3, PATH);
    int at = 0;
    while (at < n && !dots(at)) ++at;
    CHECK(at > 0 && at < n && starts(path, at) && same(text + at + 3, TEXT("\\read me.txt")));
    cut(path, 1, PATH);
    CHECK(same(text, TEXT("...\\read me.txt")));
    n = cut(path, 1, PATH | END);
    CHECK(n == 4 && text[0] == 'C' && dots(1));
    CHECK(cut(words, 1, PATH) == length(words));
    // No dot gets the underline of an ampersand.
    for (int w = 1; w < whole; w += 3) {
        n = cut(TEXT("Save && close &everything && more"), w, END);
        int marks = 0;
        while (n > 3 + marks && text[n - 4 - marks] == '&') ++marks;
        CHECK(!(marks & 1));
    }
    // Without a width the whole text is measured, and several lines stay.
    Rect r = {0};
    CHECK(DrawTextW(dc, words, -1, &r, CALC | LINE | END) && r.right == whole);
    for (int i = 0; i < 6; ++i) text[i] = TEXT("abc\nd")[i];
    r = (Rect){0, 0, 1, 1};
    CHECK(DrawTextW(dc, text, -1, &r, CALC | END | MODIFY) && text[3] == '\n');
}
#ifdef ELLIPSIS_HOST
int main(void) { run(); return 0; }
#else
void mainCRTStartup(void) {
    dc = CreateCompatibleDC(0);
    CHECK(dc && SelectObject(dc, GetStockObject(17)));
    run();
    Rect r = {0, 0, 40, 20};
    CHECK(DrawTextA(dc, "A long line of text", -1, &r, LINE | END));
    CHECK(DeleteDC(dc));
    ExitProcess(0);
}
#endif
