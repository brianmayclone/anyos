// SPDX-License-Identifier: MIT
// Verify storage and subclassing during WM_NCCREATE, WM_CREATE, a queued
// application message, and teardown of a real Win64 window class.
typedef uintptr_t (*DataProc)(uintptr_t, unsigned, uintptr_t, uintptr_t);
static uintptr_t (*read_field)(uintptr_t, int);
static uintptr_t (*write_field)(uintptr_t, int, uintptr_t);
static uintptr_t (*call_previous)(DataProc, uintptr_t, unsigned, uintptr_t, uintptr_t);
static int (*valid_window)(uintptr_t);
static const uintptr_t field_value = 0x1234567887654321ull;
static unsigned data_events;
static DataProc previous_proc;
static uintptr_t subclass_proc(uintptr_t h, unsigned msg, uintptr_t w, uintptr_t l) {
    if (msg == 1 && read_field(h, -21) == field_value)
        data_events |= 2;
    if (msg == 0x402 && call_previous(previous_proc, h, msg, w, l) == field_value + 1)
        return field_value;
    if (msg == 0x82 && read_field(h, -21) == field_value)
        data_events |= 4;
    return call_previous(previous_proc, h, msg, w, l);
}
static uintptr_t data_proc(uintptr_t h, unsigned msg, uintptr_t w, uintptr_t l) {
    if (msg == 0x81) {
        if (!l || !valid_window(h) || read_field(h, -21) || read_field(h, 1) ||
            write_field(h, -21, field_value) || write_field(h, 1, field_value) ||
            read_field(h, -4) != (uintptr_t)data_proc)
            return 0;
        previous_proc = (DataProc)write_field(h, -4, (uintptr_t)subclass_proc);
        if (previous_proc != data_proc)
            return 0;
        data_events |= 1;
        return 1;
    }
    if (msg == 0x402)
        return w + l;
    if (msg == 2)
        data_events |= 8;
    return 0;
}
static int test_window_data(int visible) {
    uintptr_t user = LoadLibraryA("user32.dll");
    read_field = GetProcAddress(user, "GetWindowLongPtrW");
    write_field = GetProcAddress(user, "SetWindowLongPtrA");
    call_previous = GetProcAddress(user, "CallWindowProcW");
    valid_window = GetProcAddress(user, "IsWindow");
    int (*read32)(uintptr_t, int) = GetProcAddress(user, "GetWindowLongA");
    int (*write32)(uintptr_t, int, int) = GetProcAddress(user, "SetWindowLongW");
    if (!read_field || !write_field || !read32 || !write32 || !call_previous || !valid_window)
        return 0;
    static const uintptr_t cls[10] = {80, (uintptr_t)data_proc, 9ull << 32, 0, 0, 0, 0, 0,
                                      (uintptr_t)L"WXE64Storage", 0};
    uint16_t atom = RegisterClassExW(cls);
    if (!atom)
        return 0;
    unsigned style = visible ? 0x90000000 : 0;
    uintptr_t parent = visible ? 0 : UINTPTR_MAX - 2;
    for (unsigned i = 0; i < 2; ++i) {
        data_events = 0;
        uintptr_t h = CreateWindowExW(0, atom, L"Window data", style, 0, 0, 250, 140, parent, 0, 0, NULL);
        if (!h || data_events != 3 || read_field(h, -4) != (uintptr_t)subclass_proc ||
            read_field(h, -8) != parent || read_field(h, -16) != style ||
            read_field(h, 1) != field_value || write_field(h, 2, 0) || GetLastError() != 1413 ||
            write32(h, 5, 0x23456789) != 0x12345678 || read32(h, 5) != 0x23456789 ||
            read_field(h, 1) != 0x2345678987654321ull ||
            !PostMessageW(h, 0x402, field_value, 1))
            return 0;
        ProbeMessage msg;
        if (!PeekMessageW(&msg, h, 0x402, 0x402, 1) || DispatchMessageW(&msg) != field_value ||
            !DestroyWindow(h) || data_events != 15 || valid_window(h) ||
            read_field(h, -21) || GetLastError() != 1400)
            return 0;
        // A destroyed top-level window must not terminate the UI thread.
        if (PeekMessageW(&msg, 0, 0x12, 0x12, 1))
            return 0;
    }
    if (visible) {
        void (*quit)(int) = GetProcAddress(user, "PostQuitMessage");
        if (!quit)
            return 0;
        quit(27);
        ProbeMessage msg;
        if (!PeekMessageW(&msg, 0, 0x12, 0x12, 1) || msg.h || msg.message != 0x12 ||
            msg.w != 27 || PeekMessageW(&msg, 0, 0x12, 0x12, 1))
            return 0;
    }
    return 1;
}
