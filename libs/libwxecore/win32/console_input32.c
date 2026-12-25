// SPDX-License-Identifier: MIT
// Key events and text in cells for PE32 programs. The terminal sends bytes:
// UTF-8 text, control characters and the sequences of the cursor keys.
#include "runtime.h"
#include "console.h"
typedef struct {
    u16 type, reserved;
    int down;
    u16 repeat, key, scan, unit;
    u32 control;
} Input;
_Static_assert(sizeof(Input) == 20, "INPUT_RECORD");
enum { KEYS = 0x219, EVENTS = 0x216, STD_INPUT = -10, LIMIT = 64, CTRL = 8, SHIFT = 16, ENHANCED = 0x100 };
u32 __stdcall MapVirtualKeyW(u32, u32);
int __stdcall MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
int __stdcall WideCharToMultiByte(u32, u32, const u16 *, int, char *, int, const char *, int *);
int __stdcall WriteFile(u32, const void *, u32, u32 *, void *);
int __stdcall ReadFile(u32, void *, u32, u32 *, void *);
void *malloc(size_t);
void free(void *);

static Input queue[LIMIT];
static u32 first, used, busy;

static int fail(u32 error) {
    SetLastError(error);
    return 0;
}
static void enter(void) {
    while (__atomic_exchange_n(&busy, 1, __ATOMIC_ACQUIRE)) Sleep(1);
}
static void leave(void) { __atomic_store_n(&busy, 0, __ATOMIC_RELEASE); }

static u32 waiting(void) {
    u32 count = 0;
    return wxe_call(EVENTS, (u32)STD_INPUT, U(&count), 0, 0) ? count : 0;
}
static int next_byte(u8 *out) {
    u32 got = 0;
    return waiting() && ReadFile(0, out, 1, &got, NULL) && got == 1;
}
static void press(u16 key, u16 unit, u32 control) {
    Input event = {.type = 1, .down = 1, .repeat = 1, .key = key, .unit = unit, .control = control};
    event.scan = (u16)MapVirtualKeyW(key, 0);
    for (int i = 0; i < 2 && used < LIMIT; ++i, event.down = 0) queue[(first + used++) % LIMIT] = event;
}
// What follows ESC, or the Escape key itself.
static void sequence(void) {
    static const struct { char last; u8 number, key; } keys[] = {
        {'A', 0, 0x26}, {'B', 0, 0x28}, {'C', 0, 0x27}, {'D', 0, 0x25}, {'H', 0, 0x24}, {'F', 0, 0x23},
        {'P', 0, 0x70}, {'Q', 0, 0x71}, {'R', 0, 0x72}, {'S', 0, 0x73}, {'~', 1, 0x24}, {'~', 2, 0x2d},
        {'~', 3, 0x2e}, {'~', 4, 0x23}, {'~', 5, 0x21}, {'~', 6, 0x22}, {'~', 15, 0x74}, {'~', 17, 0x75},
        {'~', 18, 0x76}, {'~', 19, 0x77}, {'~', 20, 0x78}, {'~', 21, 0x79}, {'~', 23, 0x7a}, {'~', 24, 0x7b},
    };
    u8 c;
    if (!next_byte(&c) || (c != '[' && c != 'O')) {
        press(0x1b, 0x1b, 0);
        return;
    }
    u32 number = 0, parameter = 0;
    while (next_byte(&c)) {
        if (c >= '0' && c <= '9') {
            if (!parameter) number = number * 10 + c - '0';
        } else if (c == ';') {
            parameter = 1;
        } else {
            break;
        }
    }
    for (u32 i = 0; i < sizeof keys / sizeof *keys; ++i)
        if (keys[i].last == (char)c && (c != '~' || keys[i].number == number))
            press(keys[i].key, 0, keys[i].key >= 0x70 ? 0 : ENHANCED);
}
static void text_key(u8 c) {
    if (c < 0x80) {
        int upper = c >= 'A' && c <= 'Z';
        u16 key = c >= 'a' && c <= 'z' ? c - 32 : upper || c == ' ' || (c >= '0' && c <= '9') ? c : 0;
        press(key, c, upper ? SHIFT : 0);
        return;
    }
    u8 bytes[4] = {c};
    int n = c >= 0xf0 ? 4 : c >= 0xe0 ? 3 : 2;
    for (int i = 1; i < n; ++i)
        if (!next_byte(bytes + i)) return;
    u16 units[2];
    int count = MultiByteToWideChar(65001, 0, (char *)bytes, n, units, 2);
    for (int i = 0; i < count; ++i) press(0, units[i], 0);
}
// Turn what the terminal has sent into events.
static void collect(void) {
    u8 c;
    wxe_call(KEYS, 1, 0, 0, 0);
    while (used + 4 <= LIMIT && next_byte(&c)) {
        if (c == 0x1b) sequence();
        else if (c == '\r' || c == '\n') press(0x0d, '\r', 0);
        else if (c == 0x7f || c == 8) press(8, 8, 0);
        else if (c == 9) press(9, 9, 0);
        else if (c < 32) press(c ? c + 64 : ' ', c, CTRL);
        else text_key(c);
    }
}

int wxe_console_input(u32 handle) {
    u32 count;
    return !handle && wxe_call(EVENTS, (u32)STD_INPUT, U(&count), 0, 0);
}
u32 wxe_wait_console(u32 ms) {
    for (u32 start = GetTickCount();;) {
        enter();
        collect();
        u32 ready = used;
        leave();
        if (ready) return 0;
        if (ms != UINT32_MAX && GetTickCount() - start >= ms) return 258; // WAIT_TIMEOUT
        Sleep(ms < 10 ? ms : 10);
    }
}

static int input(u32 h, Input *out, u32 room, u32 *done, int remove, int wide) {
    if (done) *done = 0;
    if (!wxe_console_input(h)) return fail(6);
    if (!done || (room && !out)) return fail(87);
    if (remove && room) wxe_wait_console(UINT32_MAX);
    enter();
    collect();
    u32 n = used < room ? used : room;
    for (u32 i = 0; i < n; ++i) {
        out[i] = queue[(first + i) % LIMIT];
        char narrow = 0;
        if (!wide && out[i].unit) {
            WideCharToMultiByte(0, 0, &out[i].unit, 1, &narrow, 1, NULL, NULL);
            out[i].unit = (u8)narrow;
        }
    }
    if (remove) first = (first + n) % LIMIT, used -= n;
    leave();
    *done = n;
    return 1;
}
int WIN(ReadConsoleInputA, 16) ReadConsoleInputA(u32 h, void *out, u32 n, u32 *done) { return input(h, out, n, done, 1, 0); }
int WIN(ReadConsoleInputW, 16) ReadConsoleInputW(u32 h, void *out, u32 n, u32 *done) { return input(h, out, n, done, 1, 1); }
int WIN(PeekConsoleInputA, 16) PeekConsoleInputA(u32 h, void *out, u32 n, u32 *done) { return input(h, out, n, done, 0, 0); }
int WIN(PeekConsoleInputW, 16) PeekConsoleInputW(u32 h, void *out, u32 n, u32 *done) { return input(h, out, n, done, 0, 1); }
int WIN(GetNumberOfConsoleInputEvents, 8) GetNumberOfConsoleInputEvents(u32 h, u32 *count) {
    if (!wxe_console_input(h)) return fail(6);
    if (!count) return fail(87);
    enter();
    collect();
    *count = used;
    leave();
    return 1;
}
int WIN(FlushConsoleInputBuffer, 4) FlushConsoleInputBuffer(u32 h) {
    if (!wxe_console_input(h)) return fail(6);
    enter();
    collect();
    used = 0;
    leave();
    return 1;
}

typedef struct { short size_x, size_y, x, y; u16 attributes; short window[4], largest_x, largest_y; } Screen;
int __stdcall GetConsoleScreenBufferInfo(u32, Screen *);

static u32 decimal(char *p, u32 value) {
    char digits[10];
    u32 n = 0, i = 0;
    do digits[n++] = (char)('0' + value % 10); while (value /= 10);
    while (n) p[i++] = digits[--n];
    return i;
}
// Text at a place, line by line, without moving the cursor of the program.
int WIN(WriteConsoleOutputCharacterW, 20)
WriteConsoleOutputCharacterW(u32 h, const u16 *text, u32 count, u32 at, u32 *written) {
    Screen s;
    if (written) *written = 0;
    if (!GetConsoleScreenBufferInfo(h, &s)) return 0;
    u32 x = at & 0xffff, y = at >> 16, columns = (u32)s.size_x, rows = (u32)s.size_y;
    if (!text || x >= columns || y >= rows) return fail(87);
    u32 room = (rows - y) * columns - x;
    if (count > room) count = room;
    char *out = malloc(count * 3 + (rows - y) * 16 + 8);
    if (!out) return fail(8);
    u32 n = 0;
    out[n++] = 0x1b, out[n++] = '7';
    for (u32 left = count; left; ++y, x = 0) {
        u32 part = columns - x < left ? columns - x : left;
        out[n++] = 0x1b, out[n++] = '[';
        n += decimal(out + n, y + 1);
        out[n++] = ';';
        n += decimal(out + n, x + 1);
        out[n++] = 'H';
        for (u32 i = 0; i < part; ++i) {
            u16 c = text[i] < 32 || text[i] == 127 ? ' ' : text[i];
            n += (u32)WideCharToMultiByte(65001, 0, &c, 1, out + n, 3, NULL, NULL);
        }
        text += part, left -= part;
    }
    out[n++] = 0x1b, out[n++] = '8';
    u32 sent;
    int ok = WriteFile(h, out, n, &sent, NULL) && sent == n;
    free(out);
    if (ok && written) *written = count;
    return ok;
}
int WIN(WriteConsoleOutputCharacterA, 20)
WriteConsoleOutputCharacterA(u32 h, const char *text, u32 count, u32 at, u32 *written) {
    if (written) *written = 0;
    if (!text || count > 0x100000) return fail(87);
    u16 *wide = malloc((count + 1) * sizeof *wide);
    if (!wide) return fail(8);
    int units = count ? MultiByteToWideChar(1, 0, text, (int)count, wide, (int)count) : 0; // CP_OEMCP
    int ok = WriteConsoleOutputCharacterW(h, wide, (u32)units, at, written);
    free(wide);
    return ok;
}
