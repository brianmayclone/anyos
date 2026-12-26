// SPDX-License-Identifier: MIT
// Key events of a console. The terminal sends bytes: UTF-8 text, control
// characters and the sequences of the cursor keys.
#include "dispatcher.h"
#include "console.h"
typedef uint8_t u8;
#ifdef _M_IX86
#define IS_INPUT(h) (!(h))
#define INPUT_FILE 0
static u32 WxeConsoleKeys(u32 on) { return wxe_call(0x219, on, 0, 0, 0); }
static u32 WxeConsoleBytes(uintptr_t h, u32 *count) { return wxe_call(0x216, (u32)h, U(count), 0, 0); }
#else
#define IS_INPUT(h) ((h) == STANDARD_INPUT)
#define INPUT_FILE STANDARD_INPUT
DISPATCH_IMPORT u32 WxeConsoleKeys(u32 on);
DISPATCH_IMPORT u32 WxeConsoleBytes(uintptr_t, u32 *count);
#endif
#define STANDARD_INPUT ((uintptr_t)-10)
typedef struct {
    u16 type, reserved;
    int down;
    u16 repeat, key, scan, unit;
    u32 control;
} Input;
_Static_assert(sizeof(Input) == 20, "INPUT_RECORD");
enum { LIMIT = 64, CTRL = 8, SHIFT = 16, ENHANCED = 0x100 };
u32 __stdcall MapVirtualKeyW(u32, u32);
DISPATCH_IMPORT int __stdcall MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
DISPATCH_IMPORT int __stdcall WideCharToMultiByte(u32, u32, const u16 *, int, char *, int, const char *, int *);
DISPATCH_IMPORT int __stdcall ReadFile(uintptr_t, void *, u32, u32 *, void *);

static Input queue[LIMIT];
static u32 first, used, busy, started;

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
    return WxeConsoleBytes(STANDARD_INPUT, &count) ? count : 0;
}
static int next_byte(u8 *out) {
    u32 got = 0;
    return waiting() && ReadFile(INPUT_FILE, out, 1, &got, NULL) && got == 1;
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
    WxeConsoleKeys(1);
    started = 1;
    while (used + 4 <= LIMIT && next_byte(&c)) {
        if (c == 0x1b) sequence();
        else if (c == '\r' || c == '\n') press(0x0d, '\r', 0);
        else if (c == 0x7f || c == 8) press(8, 8, 0);
        else if (c == 9) press(9, 9, 0);
        else if (c < 32) press(c ? c + 64 : ' ', c, CTRL);
        else text_key(c);
    }
}

int wxe_console_input(uintptr_t handle) {
    u32 count;
    return IS_INPUT(handle) && WxeConsoleBytes(STANDARD_INPUT, &count);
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

static int input(uintptr_t h, Input *out, u32 room, u32 *done, int remove, int wide) {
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
int WIN(ReadConsoleInputA, 16) ReadConsoleInputA(uintptr_t h, void *out, u32 n, u32 *done) { return input(h, out, n, done, 1, 0); }
int WIN(ReadConsoleInputW, 16) ReadConsoleInputW(uintptr_t h, void *out, u32 n, u32 *done) { return input(h, out, n, done, 1, 1); }
int WIN(PeekConsoleInputA, 16) PeekConsoleInputA(uintptr_t h, void *out, u32 n, u32 *done) { return input(h, out, n, done, 0, 0); }
int WIN(PeekConsoleInputW, 16) PeekConsoleInputW(uintptr_t h, void *out, u32 n, u32 *done) { return input(h, out, n, done, 0, 1); }
int WIN(GetNumberOfConsoleInputEvents, 8) GetNumberOfConsoleInputEvents(uintptr_t h, u32 *count) {
    if (!wxe_console_input(h)) return fail(6);
    if (!count) return fail(87);
    enter();
#ifndef _M_IX86
    // Asking alone leaves the terminal in line mode.
    if (!started) *count = waiting();
    else
#endif
    collect(), *count = used;
    leave();
    return 1;
}
int WIN(FlushConsoleInputBuffer, 4) FlushConsoleInputBuffer(uintptr_t h) {
    if (!wxe_console_input(h)) return fail(6);
    enter();
    collect();
    used = 0;
    leave();
    return 1;
}
