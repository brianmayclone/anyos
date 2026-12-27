// SPDX-License-Identifier: MIT
// Questions about the lines of an edit control for PE32 and PE32+. A line ends
// at a line feed, as for EM_LINEINDEX and EM_LINEFROMCHAR, not where the
// desktop wraps it.
#include "dispatcher.h"
#include "edit_lines.h"
#ifdef _M_IX86
#define API __stdcall
#else
#define API
#endif
DISPATCH_IMPORT void *malloc(size_t);
DISPATCH_IMPORT void free(void *);
enum { LINE_COUNT = 0xba, LINE_LENGTH = 0xc1, GET_LINE = 0xc4, LINE_FROM_CHAR = 0xc9 };
int API GetWindowTextW(uintptr_t, u16 *, int);
int API GetWindowTextLengthW(uintptr_t);
uintptr_t API SendMessageW(uintptr_t, u32, uintptr_t, uintptr_t);
int API WideCharToMultiByte(u32, u32, const u16 *, int, char *, int, const char *, int *);

typedef struct { int start, length; } Line;
static Line find_line(const u16 *text, int n, int number) {
    Line line = {0, 0};
    for (; number && line.start < n; ++line.start) number -= text[line.start] == '\n';
    if (number) return (Line){-1, 0};
    while (line.start + line.length < n && text[line.start + line.length] != '\n') ++line.length;
    int end = line.start + line.length;
    if (end < n && line.length && text[end - 1] == '\r') --line.length;
    return line;
}
static uintptr_t copy_line(const u16 *from, int n, u16 *out, int wide) {
    int room = *out; // the first word of the buffer tells its size
    if (!wide) return room ? (uintptr_t)WideCharToMultiByte(0, 0, from, n, (char *)out, room, NULL, NULL) : 0;
    if (n > room) n = room;
    __builtin_memmove(out, from, (size_t)n * 2);
    return (uintptr_t)n;
}

int wxe_edit_line_message(uintptr_t h, uint32_t m, uintptr_t w, uintptr_t l, int wide, uintptr_t *result) {
    if (m != LINE_COUNT && m != LINE_LENGTH && m != GET_LINE) return 0;
    int n = GetWindowTextLengthW(h), number = (int)w;
    u16 *text = malloc(((size_t)n + 1) * 2);
    *result = m == LINE_COUNT;
    if (!text) return 1;
    n = n ? GetWindowTextW(h, text, n + 1) : 0;
    if (m == LINE_COUNT) {
        for (int i = 0; i < n; ++i) *result += text[i] == '\n';
    } else {
        // EM_LINELENGTH names the line by one of its characters.
        if (m == LINE_LENGTH) {
            number = 0;
            int at = (int)w < 0 ? (int)SendMessageW(h, 0xbb, UINTPTR_MAX, 0) : (int)w;
            for (int i = 0; i < n && i < at; ++i) number += text[i] == '\n';
            if (at > n) number = -1;
        }
        Line line = number < 0 ? (Line){-1, 0} : find_line(text, n, number);
        if (line.start >= 0 && m == LINE_LENGTH) *result = (uintptr_t)line.length;
        else if (line.start >= 0 && l) *result = copy_line(text + line.start, line.length, (u16 *)l, wide);
    }
    free(text);
    return 1;
}
