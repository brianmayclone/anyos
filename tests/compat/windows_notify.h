// SPDX-License-Identifier: MIT
// Both ABIs use a message-only HWND, with no drawable client window.
#pragma once
typedef struct {
    unsigned size;
    uintptr_t h;
    unsigned id, flags, callback;
    uintptr_t icon;
    uint16_t tip[128];
    unsigned state, mask;
    uint16_t info[256];
    unsigned version;
    uint16_t title[64];
    unsigned info_flags, guid[4];
    uintptr_t balloon;
} TrayProbe;
typedef int(__stdcall *NotifyProc)(unsigned, const void *);
_Static_assert(sizeof(TrayProbe) == (sizeof(uintptr_t) == 4 ? 956 : 976), "NOTIFYICONDATAW");

static int tray_lifecycle(uintptr_t h, uintptr_t icon, int click) {
    uintptr_t shell = GetModuleHandleA("shell32.dll");
    NotifyProc wide = GetProcAddress(shell, "Shell_NotifyIconW");
    NotifyProc ansi = GetProcAddress(shell, "Shell_NotifyIconA");
    if (!shell || !wide || !ansi || wide(0, NULL) || GetLastError() != 87)
        return 0;
    TrayProbe p;
    for (unsigned i = 0; i < sizeof p; ++i)
        ((volatile uint8_t *)&p)[i] = 0;
    p.size = sizeof p;
    p.h = h;
    p.id = 732;
    p.flags = 7;
    p.callback = 0x4ab;
    p.icon = icon;
    p.tip[0] = 'T';
    p.tip[1] = 0xe4;
    p.size--;
    if (wide(0, &p) || GetLastError() != 87)
        return 0;
    p.size++;
    if (wide(1, &p) || GetLastError() != 1168 || !wide(0, &p) ||
        wide(0, &p) || GetLastError() != 183)
        return 0;
    p.version = 2;
    if (wide(4, &p) || GetLastError() != 50)
        return 0;
    p.version = 4;
    if (!wide(4, &p))
        return 0;
    p.icon = (uintptr_t)-1;
    if (wide(1, &p) || GetLastError() != 1402)
        return 0;
    p.icon = icon;
    p.flags = 8;
    p.mask = p.state = 1;
    if (!wide(1, &p))
        return 0;
    p.state = 0;
    if (!wide(1, &p))
        return 0;
    if (click) {
        // NIF_INFO should route to the native notification service even
        // when this Windows application has no drawable top-level window.
        p.flags = 16;
        const uint16_t *title = L"Windows";
        const uint16_t *message = L"Notification from a Windows application.";
        for (int j = 0; title[j]; j++) p.title[j] = title[j];
        for (int j = 0; message[j]; j++) p.info[j] = message[j];
        if (!wide(1, &p)) return 0;
        // Interactive mode. The menu-bar click must target this precise
        // HWND with the v4 icon id and the screen coordinates of the click.
        uintptr_t user = GetModuleHandleA("user32.dll");
        int(__stdcall *peek)(uintptr_t *, uintptr_t, unsigned, unsigned, unsigned) =
            GetProcAddress(user, "PeekMessageW");
        if (!peek)
            return 0;
        unsigned got = 0;
        for (int i = 0; i < 1500 && got != 7; ++i) {
            uintptr_t msg[7];
            if (peek(msg, h, p.callback, p.callback, 1)) {
                if (msg[0] != h || (unsigned)msg[1] != p.callback || msg[3] >> 16 != p.id ||
                    !msg[2] || (msg[2] >> 16) > 96)
                    return 0;
                unsigned kind = msg[3] & 0xffff;
                got |= kind == 0x201 ? 1 : kind == 0x202 ? 2 : kind == 0x400 ? 4 : 0;
            } else {
                Sleep(20);
            }
        }
        if (got != 7)
            return 0;
    }
    // A GUID is distinct from the numerical identifier and survives id
    // changes. The first icon stays registered while the second is removed.
    p.flags = 32 | 8 | 2;
    p.state = 1;
    p.guid[1] = 1234;
    if (!wide(0, &p))
        return 0;
    p.id++;
    if (!wide(2, &p) || wide(2, &p) || GetLastError() != 1168)
        return 0;
    p.id--;
    p.flags = 6;
    p.size = offsetof(TrayProbe, tip) + 64; // NOTIFYICONDATAA_V1_SIZE
    ((char *)p.tip)[1] = 0;
    if (!ansi(1, &p) || !ansi(2, &p) || ansi(2, &p) || GetLastError() != 1168)
        return 0;
    // Leave one live icon to test automatic HWND cleanup.
    return ansi(0, &p);
}
