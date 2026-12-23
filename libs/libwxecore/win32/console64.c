// SPDX-License-Identifier: MIT
// PE32+ console services beyond text: colours, cursor and title as control
// sequences of the terminal. Only the UTF-8 code page exists.
#include "dispatcher.h"
#define EXPORT __declspec(dllexport)
typedef struct { short x, y; } Coord;
typedef struct { short left, top, right, bottom; } Rect;
typedef struct {
    Coord size, cursor;
    u16 attributes;
    Rect window;
    Coord maximum;
} Screen;
_Static_assert(sizeof(Screen) == 22, "CONSOLE_SCREEN_BUFFER_INFO");
typedef struct { u32 size; int visible; } CursorInfo;
DISPATCH_IMPORT int WxeConsoleScreen(uintptr_t, Screen *);
DISPATCH_IMPORT int WriteFile(uintptr_t, const void *, u32, u32 *, void *);
DISPATCH_IMPORT int WriteConsoleW(uintptr_t, const u16 *, u32, u32 *, void *);
DISPATCH_IMPORT int WideCharToMultiByte(u32, u32, const u16 *, int, char *, int, const char *, int *);
DISPATCH_IMPORT u32 GetConsoleOutputCP(void);

enum { NORMAL = 7 };
static u16 attributes = NORMAL;
static CursorInfo cursor = {25, 1};
static Coord position;
static u16 title[512];

static int fail(u32 error) {
    SetLastError(error);
    return 0;
}
static int screen(uintptr_t console, Screen *s) {
    if (!WxeConsoleScreen(console, s)) return 0;
    s->attributes = attributes;
    s->cursor = position;
    return 1;
}
EXPORT int GetConsoleScreenBufferInfo(uintptr_t console, Screen *out) {
    return out ? screen(console, out) : fail(87);
}

typedef struct { char text[64]; u32 length; } Sequence;
static void text(Sequence *s, const char *p) {
    while (*p) s->text[s->length++] = *p++;
}
static void number(Sequence *s, u32 value) {
    char digits[10];
    u32 n = 0;
    do digits[n++] = (char)('0' + value % 10); while (value /= 10);
    while (n) s->text[s->length++] = digits[--n];
}
static int send(uintptr_t console, const void *bytes, u32 length) {
    u32 written;
    return WriteFile(console, bytes, length, &written, 0) && written == length;
}

EXPORT int SetConsoleOutputCP(u32 page) { return page == GetConsoleOutputCP() || fail(87); }
EXPORT int SetConsoleCP(u32 page) { return SetConsoleOutputCP(page); }

EXPORT int SetConsoleTextAttribute(uintptr_t console, u16 value) {
    static const u32 color[] = {0, 4, 2, 6, 1, 5, 3, 7}; // blue and red swap places
    Screen s;
    if (!screen(console, &s)) return 0;
    Sequence q = {.length = 0};
    text(&q, "\x1b[0");
    if ((value & 0xff) != NORMAL) {
        text(&q, ";");
        number(&q, (value & 8 ? 90 : 30) + color[value & 7]);
        if (value & 0xf0) {
            text(&q, ";");
            number(&q, (value & 0x80 ? 100 : 40) + color[value >> 4 & 7]);
        }
    }
    if (value & 0x4000) text(&q, ";7");
    if (value & 0x8000) text(&q, ";4");
    text(&q, "m");
    if (!send(console, q.text, q.length)) return 0;
    attributes = value;
    return 1;
}
static int move(uintptr_t console, Coord to) {
    Sequence q = {.length = 0};
    text(&q, "\x1b[");
    number(&q, (u32)to.y + 1);
    text(&q, ";");
    number(&q, (u32)to.x + 1);
    text(&q, "H");
    return send(console, q.text, q.length);
}
EXPORT int SetConsoleCursorPosition(uintptr_t console, Coord to) {
    Screen s;
    if (!screen(console, &s)) return 0;
    if (to.x < 0 || to.y < 0 || to.x >= s.size.x || to.y >= s.size.y) return fail(87);
    if (!move(console, to)) return 0;
    position = to;
    return 1;
}
EXPORT int GetConsoleCursorInfo(uintptr_t console, CursorInfo *out) {
    Screen s;
    if (!screen(console, &s)) return 0;
    if (!out) return fail(87);
    *out = cursor;
    return 1;
}
EXPORT int SetConsoleCursorInfo(uintptr_t console, const CursorInfo *next) {
    Screen s;
    if (!screen(console, &s)) return 0;
    if (!next || !next->size || next->size > 100) return fail(87);
    if (!send(console, next->visible ? "\x1b[?25h" : "\x1b[?25l", 6)) return 0;
    cursor = *next;
    return 1;
}
EXPORT Coord GetLargestConsoleWindowSize(uintptr_t console) {
    Screen s;
    return screen(console, &s) ? s.maximum : (Coord){0, 0};
}
// The terminal window determines the size. Accept what is already the case.
EXPORT int SetConsoleScreenBufferSize(uintptr_t console, Coord size) {
    Screen s;
    if (!screen(console, &s)) return 0;
    return (size.x == s.size.x && size.y == s.size.y) || fail(87);
}
EXPORT int SetConsoleWindowInfo(uintptr_t console, int absolute, const Rect *r) {
    Screen s;
    if (!screen(console, &s)) return 0;
    if (!r) return fail(87);
    Rect w = *r;
    if (!absolute) w = (Rect){(short)(w.left + s.window.left), (short)(w.top + s.window.top),
                              (short)(w.right + s.window.right), (short)(w.bottom + s.window.bottom)};
    return (w.left == s.window.left && w.top == s.window.top && w.right == s.window.right &&
            w.bottom == s.window.bottom) || fail(87);
}

EXPORT int FillConsoleOutputCharacterW(uintptr_t console, u16 c, u32 count, Coord from, u32 *written) {
    Screen s;
    if (written) *written = 0;
    if (!screen(console, &s)) return 0;
    if (from.x < 0 || from.y < 0 || from.x >= s.size.x || from.y >= s.size.y) return fail(87);
    u32 room = (u32)(s.size.y - from.y) * (u32)s.size.x - (u32)from.x;
    if (count > room) count = room;
    if (!send(console, "\x1b" "7", 2) || !move(console, from)) return 0;
    u16 run[128];
    for (u32 i = 0; i < 128; ++i) run[i] = c;
    for (u32 left = count; left;) {
        u32 n = left < 128 ? left : 128, done;
        if (!WriteConsoleW(console, run, n, &done, 0) || !done) return 0;
        left -= done;
    }
    if (written) *written = count;
    return send(console, "\x1b" "8", 2);
}
// Cells cannot be recoloured without their text. Cells filled with the
// current attributes, as every program does to clear the screen, have them.
EXPORT int FillConsoleOutputAttribute(uintptr_t console, u16 value, u32 count, Coord from, u32 *written) {
    Screen s;
    (void)from;
    if (written) *written = 0;
    if (!screen(console, &s)) return 0;
    if (value != attributes) return fail(50);
    if (written) *written = count;
    return 1;
}

EXPORT u32 GetConsoleTitleW(u16 *out, u32 room) {
    u32 n = 0;
    while (title[n]) ++n;
    if (!out || !room) return (u32)fail(87);
    u32 i = 0;
    for (; i < n && i + 1 < room; ++i) out[i] = title[i];
    out[i] = 0;
    if (!n) SetLastError(0);
    return i;
}
EXPORT int SetConsoleTitleW(const u16 *next) {
    char bytes[1600] = "\x1b]2;";
    u32 n = 0;
    if (!next) return fail(87);
    while (n < 511 && next[n]) ++n;
    if (next[n]) return fail(122);
    // A control character would end the sequence.
    u16 clean[512];
    for (u32 i = 0; i < n; ++i) clean[i] = next[i] < 32 ? ' ' : next[i];
    int length = n ? WideCharToMultiByte(65001, 0, clean, (int)n, bytes + 4, sizeof bytes - 5, 0, 0) : 0;
    if (n && !length) return 0;
    bytes[4 + length] = 7;
    Screen s;
    if (WxeConsoleScreen((uintptr_t)-11, &s)) send((uintptr_t)-11, bytes, (u32)length + 5);
    for (u32 i = 0; i <= n; ++i) title[i] = next[i];
    return 1;
}
