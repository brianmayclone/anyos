// SPDX-License-Identifier: MIT
// Appended to portable_crt.c after the shared conversion and stream helpers.
CRT int wcstombs_s(size_t *written, char *out, size_t room, const u16 *text, size_t limit) {
    int code = convert_string(written, out, room, text, limit);
    if (code && code != 80) {
        if (out && room) out[0] = 0;
        *_errno() = code;
    }
    return code;
}

CRT int freopen_s(Stream **out, const char *path, const char *mode, Stream *stream) {
    if (!out) return *_errno() = 22;
    *out = NULL;
    if (!path || !mode || !*mode || !stream) return *_errno() = 22;
    *out = freopen(path, mode, stream);
    return *out ? 0 : *_errno();
}

// The kernel32 event queue translates the terminal's UTF-8 bytes and
// escape sequences into paired key events. A peek must leave both events
// in the queue. _getch returns bytes in console encoding or a two-byte
// extended key sequence, never the corresponding key-up event.
typedef struct {
    u16 type, reserved;
    int down;
    u16 repeat, key, scan, unit;
    u32 control;
} KeyRecord;
_Static_assert(sizeof(KeyRecord) == 20, "INPUT_RECORD");
DISPATCH_IMPORT uintptr_t GetStdHandle(int);
DISPATCH_IMPORT int PeekConsoleInputW(uintptr_t, KeyRecord *, u32, u32 *);
DISPATCH_IMPORT int ReadConsoleInputW(uintptr_t, KeyRecord *, u32, u32 *);
DISPATCH_IMPORT u32 GetConsoleCP(void);
DISPATCH_IMPORT int WideCharToMultiByte(u32, u32, const u16 *, int, char *, int, const char *, int *);

static u32 keyboard_lock;
static u8 key_bytes[4];
static unsigned first_byte, end_byte;

static int character(const KeyRecord *key) {
    return key->type == 1 && key->down && (key->unit || key->scan || key->key == ' ');
}

CRT int _kbhit(void) {
    if (__atomic_exchange_n(&keyboard_lock, 1, __ATOMIC_ACQUIRE)) return 0;
    int ready = first_byte != end_byte;
    if (!ready) {
        KeyRecord keys[64]; // entire WXE input queue
        u32 count = 0;
        if (PeekConsoleInputW(GetStdHandle(-10), keys, 64, &count))
            for (u32 i = 0; i < count && !ready; ++i) ready = character(keys + i);
    }
    __atomic_store_n(&keyboard_lock, 0, __ATOMIC_RELEASE);
    return ready;
}

static int read_key(uintptr_t input, KeyRecord *key) {
    u32 count;
    do {
        if (!ReadConsoleInputW(input, key, 1, &count) || !count) return 0;
    } while (!character(key));
    return 1;
}

static int next_key(void) {
    if (first_byte != end_byte) return key_bytes[first_byte++];
    KeyRecord key;
    uintptr_t input = GetStdHandle(-10);
    if (!read_key(input, &key)) return failed(9);
    first_byte = end_byte = 0;
    if (!key.unit) {
        if (key.key == ' ') return 0; // Ctrl+Space
        key_bytes[end_byte++] = (u8)key.scan;
        return key.control & 0x100 ? 0xe0 : 0;
    }
    u16 units[2] = {key.unit};
    int count = 1;
    // The WXE queue emits both halves of a supplementary character
    // together, each followed by a key-up record.
    if (key.unit >= 0xd800 && key.unit < 0xdc00) {
        if (!read_key(input, &key) || key.unit < 0xdc00 || key.unit >= 0xe000) return failed(42);
        units[count++] = key.unit;
    }
    int bytes = WideCharToMultiByte(GetConsoleCP(), 0, units, count,
                                    (char *)key_bytes, sizeof key_bytes, NULL, NULL);
    if (!bytes) return failed(42);
    end_byte = bytes;
    return key_bytes[first_byte++];
}

CRT int _getch(void) {
    while (__atomic_exchange_n(&keyboard_lock, 1, __ATOMIC_ACQUIRE)) Sleep(1);
    int result = next_key();
    __atomic_store_n(&keyboard_lock, 0, __ATOMIC_RELEASE);
    return result;
}
