// SPDX-License-Identifier: MIT
// Start with Caps Lock off and Num Lock on. See the input sequence below.
#include <windows.h>
#define CHECK(x) do { if (!(x)) ExitProcess(256 + __LINE__); } while (0)

#ifdef TEST_HELD
// Send one edge per marker. The sender waits for LOCK_RELEASE before
// releasing the key, even if the guest takes a long time to dispatch it.
static unsigned held(HWND h, const char *marker, UINT vk, unsigned toggle) {
    OutputDebugStringA(marker);
    DWORD start = GetTickCount();
    unsigned errors = 0;
    for (unsigned edge = 0; edge < 2;) {
        MSG m;
        CHECK(GetTickCount() - start < 12000);
        if (!PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) {
            Sleep(5);
            continue;
        }
        if (m.wParam == vk && (m.message == WM_KEYDOWN || m.message == WM_KEYUP)) {
            CHECK(m.hwnd == h && m.message == (edge ? WM_KEYUP : WM_KEYDOWN));
            BYTE keys[258];
            keys[0] = keys[257] = 0xee;
            CHECK(GetKeyboardState(keys + 1) && keys[0] == 0xee && keys[257] == 0xee);
            SHORT single = GetKeyState(vk);
            if ((single < 0) != !edge || (unsigned)(single & 1) != toggle)
                errors |= 1u << (2 * edge);
            if (keys[1 + vk] != ((edge ? 0 : 0x80) | toggle))
                errors |= 2u << (2 * edge);
            if (!edge) OutputDebugStringA("LOCK_RELEASE\n");
            ++edge;
        }
        DispatchMessageW(&m);
    }
    return errors;
}
#else
#ifdef TEST_SCROLL
static unsigned events;
static UINT watched;

static unsigned scroll_state(void) {
    BYTE keys[258];
    keys[0] = keys[257] = 0xee;
    CHECK(GetKeyboardState(keys + 1) && keys[0] == 0xee && keys[257] == 0xee);
    return ((GetKeyState(VK_SCROLL) & 1) << 2) | ((keys[1 + VK_SCROLL] & 1) << 3);
}
#else
static unsigned snapshot(int caps, int num) {
    BYTE keys[258];
    keys[0] = keys[257] = 0xee;
    CHECK(GetKeyboardState(keys + 1) && keys[0] == 0xee && keys[257] == 0xee);
    unsigned mask = (GetKeyState(VK_CAPITAL) & 1) != caps;
    if ((keys[1 + VK_CAPITAL] & 1) != caps) mask |= 2;
    if ((GetKeyState(VK_NUMLOCK) & 1) != num) mask |= 4;
    if ((keys[1 + VK_NUMLOCK] & 1) != num) mask |= 8;
    return mask;
}

#endif

static void input(HWND h, const char *marker, UINT vk, UINT character) {
    OutputDebugStringA(marker);
    DWORD start = GetTickCount();
    unsigned down = 0, up = 0, text = 0;
    while (!up || (character && !text)) {
        MSG m;
        CHECK(GetTickCount() - start < 12000);
        if (!PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) {
            Sleep(5);
            continue;
        }
#ifdef TEST_SCROLL
        if (m.wParam == watched && (m.message == WM_KEYDOWN || m.message == WM_KEYUP)) {
            CHECK(m.hwnd == h);
            events |= m.message == WM_KEYDOWN ? 1 : 2;
        }
#endif
        if (m.message == WM_KEYDOWN && m.wParam == vk) {
            CHECK(m.hwnd == h && !down);
            down = 1;
        }
        if (m.message == WM_KEYUP && m.wParam == vk) {
            CHECK(m.hwnd == h && down);
            up = 1;
        }
        if (m.message == WM_CHAR) {
            CHECK(m.hwnd == h && down && character && m.wParam == character);
            text = 1;
        }
        TranslateMessage(&m);
        DispatchMessageW(&m);
    }
}

#endif

void start(void) {
    WNDCLASSW cls = {.lpfnWndProc = DefWindowProcW, .hInstance = GetModuleHandleW(NULL),
                     .lpszClassName = L"LockKeys"};
    CHECK(RegisterClassW(&cls));
    HWND h = CreateWindowExW(0, cls.lpszClassName, L"Lock keys", WS_POPUP,
                             80, 96, 240, 160, NULL, NULL, cls.hInstance, NULL);
    CHECK(h);
    ShowWindow(h, SW_SHOW);
#ifdef TEST_HELD
    unsigned mask = held(h, "LOCK_CAPS_ON\n", VK_CAPITAL, 1);
    mask |= held(h, "LOCK_CAPS_OFF\n", VK_CAPITAL, 0);
    mask |= held(h, "LOCK_NUM_OFF\n", VK_NUMLOCK, 0) << 4;
    mask |= held(h, "LOCK_NUM_ON\n", VK_NUMLOCK, 1) << 4;
#elif defined(TEST_SCROLL)
    // Each lock press is followed by a K to bound the observation interval.
    watched = VK_NUMLOCK;
    input(h, "LOCK_NUM_FIRST\n", 'K', 'k');
    CHECK(events == 3);
    events = 0;
    input(h, "LOCK_NUM_SECOND\n", 'K', 'k');
    CHECK(events == 3);
    watched = VK_SCROLL;
    unsigned initial = scroll_state();
    events = 0;
    input(h, "LOCK_SCROLL_FIRST\n", 'K', 'k');
    unsigned mask = (events ^ 3) | (scroll_state() ^ initial ^ 12);
    events = 0;
    input(h, "LOCK_SCROLL_SECOND\n", 'K', 'k');
    mask |= ((events ^ 3) | (scroll_state() ^ initial)) << 4;
#else
    unsigned mask = snapshot(0, 1);
    input(h, "LOCK_CAPS_ON\n", 'K', 'K');
    mask |= snapshot(1, 1);
    input(h, "LOCK_CAPS_OFF\n", 'K', 'k');
    mask |= snapshot(0, 1);
    input(h, "LOCK_NUM_OFF\n", VK_HOME, 0);
    mask |= snapshot(0, 0);
    input(h, "LOCK_NUM_ON\n", VK_NUMPAD7, '7');
    mask |= snapshot(0, 1);
#endif
    CHECK(DestroyWindow(h));
    ExitProcess(mask);
}
