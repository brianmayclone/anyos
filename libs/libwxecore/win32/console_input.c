// SPDX-License-Identifier: MIT
// Key events of a console. The terminal sends bytes: UTF-8 text, control
// characters and the sequences of the cursor keys.
#include "dispatcher.h"
#include "console.h"
typedef uint8_t u8;
#ifdef _M_IX86
#define IS_FIRST(h) (!(h))
#define INPUT_FILE 0
static u32 WxeConsoleKeys(u32 on) { return wxe_call(0x219, on, 0, 0, 0); }
static u32 WxeConsoleBytes(uintptr_t h, u32 *count) { return wxe_call(0x216, (u32)h, U(count), 0, 0); }
#else
#define IS_FIRST(h) ((h) == STANDARD_INPUT)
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
DISPATCH_IMPORT u32 __stdcall GetLastError(void);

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
static int collect_key(void) {
    u8 c;
    if (used + 4 > LIMIT || !next_byte(&c)) return 0;
    if (c == 0x1b) sequence();
    else if (c == '\r' || c == '\n') press(0x0d, '\r', 0);
    else if (c == 0x7f || c == 8) press(8, 8, 0);
    else if (c == 9) press(9, 9, 0);
    else if (c < 32) press(c ? c + 64 : ' ', c, CTRL);
    else text_key(c);
    return 1;
}
// Turn what the terminal has sent into events.
static void collect(void) {
    WxeConsoleKeys(1);
    started = 1;
    while (collect_key()) {}
}

int wxe_console_input(uintptr_t handle) {
    u32 count;
    if (IS_FIRST(handle)) return WxeConsoleBytes(STANDARD_INPUT, &count) != 0;
    // Copies are descriptors. Other objects have larger numbers. The keys come
    // from the standard input, so that has to be the console as well.
    if (handle <= 2 || handle >= 0x10000) return 0;
    const u32 error = GetLastError();
    if (WxeConsoleBytes(STANDARD_INPUT, &count) && WxeConsoleBytes(handle, &count)) return 1;
    SetLastError(error); // a wait for another object may still succeed
    return 0;
}
#ifdef _M_IX86
// A scan code or the rest of a UTF-8 character belongs to the CRT, not
// the Win32 input queue. Both are protected by the same console lock.
static u8 pending[4];
static u32 offset, available, readers;
static Input take_event(void) {
    Input e = queue[first];
    first = (first + 1) % LIMIT;
    --used;
    return e;
}
static void encode_key(Input e) {
    offset = 0;
    if (!e.unit && !(e.control & CTRL)) {
        if (!e.scan) return;
        pending[0] = (e.control & ENHANCED) ? 0xe0 : 0;
        pending[1] = (u8)e.scan;
        if (e.key == 0x7a || e.key == 0x7b) { // F11 and F12 use BIOS extended codes.
            pending[0] = 0xe0;
            pending[1] = (u8)(0x85 + e.key - 0x7a);
        }
        available = 2;
        return;
    }
    u16 units[2] = {e.unit, 0};
    int n = 1;
    if (e.unit >= 0xd800 && e.unit <= 0xdbff && used >= 2) {
        // text_key queues the two halves together, with an intervening release.
        Input low = queue[(first + 1) % LIMIT];
        if (!queue[first].down && low.down && low.unit >= 0xdc00 && low.unit <= 0xdfff) {
            take_event();
            units[n++] = take_event().unit;
        }
    }
    available = WideCharToMultiByte(65001, 0, units, n, (char *)pending, sizeof pending, NULL, NULL);
}
CRT int _getch(void) {
    enter();
    ++readers;
    while (!available) {
        if (!wxe_console_input(INPUT_FILE)) break;
        if (!WxeConsoleKeys(1)) break;
        if (!used) collect_key();
        if (used) {
            Input e = take_event();
            if (e.down) encode_key(e);
        } else {
            leave();
            Sleep(10);
            enter();
        }
    }
    if (!--readers && !started) WxeConsoleKeys(0);
    int result = -1;
    if (available) {
        result = pending[offset++];
        --available;
    }
    leave();
    return result;
}
#endif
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
