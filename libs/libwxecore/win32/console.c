// SPDX-License-Identifier: MIT
// Console services beyond text for both ABIs: colours, cursor and title as
// control sequences of the terminal. Only the UTF-8 code page exists.
#include "dispatcher.h"
#include "console.h"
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
#ifdef _M_IX86
// PE32 programs hold the descriptors 0 to 2, the kernel expects STD_ numbers.
static int WxeConsoleScreen(uintptr_t console, Screen *s) {
    // Other descriptors are those opened as CONOUT$.
    return wxe_call(0x213, console < 3 ? (u32)(-10 - (int)console) : console, U(s), 0, 0);
}
#define OUTPUT 1
#else
DISPATCH_IMPORT int WxeConsoleScreen(uintptr_t, Screen *);
#define OUTPUT ((uintptr_t)-11)

// Each process starts with the kernel's three console handles. Replacing a
// slot does not transfer ownership of the previous handle to SetStdHandle.
static uintptr_t standard_handles[] = {(uintptr_t)-10, OUTPUT, (uintptr_t)-12};

uintptr_t WIN(WxeGetStdHandle, 4) WxeGetStdHandle(int id) {
    if (id < -12 || id > -10) {
        SetLastError(87);
        return UINTPTR_MAX;
    }
    return __atomic_load_n(&standard_handles[-10 - id], __ATOMIC_ACQUIRE);
}

int WIN(WxeSetStdHandle, 8) WxeSetStdHandle(int id, uintptr_t handle) {
    if (id < -12 || id > -10) {
        SetLastError(87);
        return 0;
    }
    __atomic_store_n(&standard_handles[-10 - id], handle, __ATOMIC_RELEASE);
    return 1;
}
#endif
DISPATCH_IMPORT int __stdcall WriteFile(uintptr_t, const void *, u32, u32 *, void *);
DISPATCH_IMPORT int __stdcall WriteConsoleW(uintptr_t, const u16 *, u32, u32 *, void *);
DISPATCH_IMPORT int __stdcall WideCharToMultiByte(u32, u32, const u16 *, int, char *, int, const char *, int *);
DISPATCH_IMPORT int __stdcall MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
DISPATCH_IMPORT u32 __stdcall GetConsoleOutputCP(void);

enum { NORMAL = 7 };
static u16 attributes = NORMAL;
static CursorInfo cursor = {25, 1};
static Coord position;
static u16 title[512];

// The size that a program chose. The terminal may show more than that.
static Coord chosen;

static int fail(u32 error) {
    SetLastError(error);
    return 0;
}
static int screen(uintptr_t console, Screen *s) {
    if (!WxeConsoleScreen(console, s)) return 0;
    s->maximum = s->size;
    if (chosen.x && chosen.x <= s->size.x && chosen.y <= s->size.y) {
        s->size = chosen;
        s->window = (Rect){0, 0, (short)(chosen.x - 1), (short)(chosen.y - 1)};
    }
    s->attributes = attributes;
    s->cursor = position;
    return 1;
}
int WIN(GetConsoleScreenBufferInfo, 8) GetConsoleScreenBufferInfo(uintptr_t console, Screen *out) {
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

int WIN(SetConsoleOutputCP, 4) SetConsoleOutputCP(u32 page) { return page == GetConsoleOutputCP() || fail(87); }
int WIN(SetConsoleCP, 4) SetConsoleCP(u32 page) { return SetConsoleOutputCP(page); }

int WIN(SetConsoleTextAttribute, 8) SetConsoleTextAttribute(uintptr_t console, u16 value) {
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
int WIN(SetConsoleCursorPosition, 8) SetConsoleCursorPosition(uintptr_t console, Coord to) {
    Screen s;
    if (!screen(console, &s)) return 0;
    if (to.x < 0 || to.y < 0 || to.x >= s.size.x || to.y >= s.size.y) return fail(87);
    if (!move(console, to)) return 0;
    position = to;
    return 1;
}
int WIN(GetConsoleCursorInfo, 8) GetConsoleCursorInfo(uintptr_t console, CursorInfo *out) {
    Screen s;
    if (!screen(console, &s)) return 0;
    if (!out) return fail(87);
    *out = cursor;
    return 1;
}
int WIN(SetConsoleCursorInfo, 8) SetConsoleCursorInfo(uintptr_t console, const CursorInfo *next) {
    Screen s;
    if (!screen(console, &s)) return 0;
    if (!next || !next->size || next->size > 100) return fail(87);
    if (!send(console, next->visible ? "\x1b[?25h" : "\x1b[?25l", 6)) return 0;
    cursor = *next;
    return 1;
}
Coord WIN(GetLargestConsoleWindowSize, 4) GetLargestConsoleWindowSize(uintptr_t console) {
    Screen s;
    return screen(console, &s) ? s.maximum : (Coord){0, 0};
}
// A smaller size leaves the rest of the terminal empty. For a larger one the
// terminal is asked to grow, which it does for a program with its own window.
static int resize(uintptr_t console, Coord size) {
    Screen s;
    if (!screen(console, &s)) return 0;
    if (size.x <= 0 || size.y <= 0) return fail(87);
    if (size.x > s.maximum.x || size.y > s.maximum.y) {
        Sequence q = {.length = 0};
        text(&q, "\x1b[8;");
        number(&q, (u32)(size.y > s.maximum.y ? size.y : s.maximum.y));
        text(&q, ";");
        number(&q, (u32)(size.x > s.maximum.x ? size.x : s.maximum.x));
        text(&q, "t");
        if (!wxe_own_console() || !send(console, q.text, q.length)) return fail(87);
        for (int i = 0; i < 100 && (size.x > s.maximum.x || size.y > s.maximum.y); ++i) {
            Sleep(10);
            if (!screen(console, &s)) return 0;
        }
        if (size.x > s.maximum.x || size.y > s.maximum.y) return fail(87);
    }
    chosen = size;
    return 1;
}
int WIN(SetConsoleScreenBufferSize, 8) SetConsoleScreenBufferSize(uintptr_t console, Coord size) {
    return resize(console, size);
}
// The window always shows the whole buffer. A part of it is accepted, as
// programs shrink the window before they change the buffer.
int WIN(SetConsoleWindowInfo, 12) SetConsoleWindowInfo(uintptr_t console, int absolute, const Rect *r) {
    Screen s;
    if (!screen(console, &s)) return 0;
    if (!r) return fail(87);
    Rect w = *r;
    if (!absolute) w = (Rect){(short)(w.left + s.window.left), (short)(w.top + s.window.top),
                              (short)(w.right + s.window.right), (short)(w.bottom + s.window.bottom)};
    return (w.left >= 0 && w.top >= 0 && w.left <= w.right && w.top <= w.bottom && w.right < s.size.x &&
            w.bottom < s.size.y) || fail(87);
}

int WIN(FillConsoleOutputCharacterW, 20) FillConsoleOutputCharacterW(uintptr_t console, u16 c, u32 count, Coord from, u32 *written) {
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
int WIN(FillConsoleOutputCharacterA, 20) FillConsoleOutputCharacterA(uintptr_t console, char c, u32 count, Coord from, u32 *written) {
    u16 wide = (uint8_t)c;
    if (wide > 127) MultiByteToWideChar(1, 0, &c, 1, &wide, 1); // CP_OEMCP
    return FillConsoleOutputCharacterW(console, wide, count, from, written);
}
// Cells cannot be recoloured without their text. Cells filled with the
// current attributes, as every program does to clear the screen, have them.
int WIN(FillConsoleOutputAttribute, 20) FillConsoleOutputAttribute(uintptr_t console, u16 value, u32 count, Coord from, u32 *written) {
    Screen s;
    (void)from;
    if (written) *written = 0;
    if (!screen(console, &s)) return 0;
    if (value != attributes) return fail(50);
    if (written) *written = count;
    return 1;
}

u32 WIN(GetConsoleTitleW, 8) GetConsoleTitleW(u16 *out, u32 room) {
    u32 n = 0;
    while (title[n]) ++n;
    if (!out || !room) return (u32)fail(87);
    u32 i = 0;
    for (; i < n && i + 1 < room; ++i) out[i] = title[i];
    out[i] = 0;
    if (!n) SetLastError(0);
    return i;
}
int WIN(SetConsoleTitleW, 4) SetConsoleTitleW(const u16 *next) {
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
    if (WxeConsoleScreen(OUTPUT, &s)) send(OUTPUT, bytes, (u32)length + 5);
    for (u32 i = 0; i <= n; ++i) title[i] = next[i];
    return 1;
}
int WIN(SetConsoleTitleA, 4) SetConsoleTitleA(const char *title) {
    u16 wide[512];
    if (!title) return fail(87);
    return MultiByteToWideChar(0, 0, title, -1, wide, 512) ? SetConsoleTitleW(wide) : 0;
}
