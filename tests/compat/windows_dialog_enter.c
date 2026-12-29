// SPDX-License-Identifier: MIT
// Radio keyboard delivery and a distinct default command (#2740, #2747, #2285).
#include <stddef.h>
#include <stdint.h>
#define API(type) __declspec(dllimport) type __stdcall
typedef uintptr_t H;
typedef intptr_t L;
typedef uint32_t U;
typedef wchar_t W;
API(__declspec(noreturn) void) ExitProcess(U);
API(H) GetModuleHandleW(const W *);
API(uint16_t) RegisterClassW(const void *);
API(H) CreateWindowExW(U, const W *, const W *, U, int, int, int, int, H, H, H, void *);
API(L) DefWindowProcW(H, U, H, L);
API(int) DestroyWindow(H);
API(H) SetFocus(H);
API(H) GetFocus(void);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
API(L) SendMessageW(H, U, H, L);
API(int) EnableWindow(H, int);
API(int) IsDialogMessageW(H, void *);
API(int) IsDialogMessageA(H, void *);

enum { NEXT = 42, RADIO = 43, WM_COMMAND = 0x111, DM_GETDEFID = 0x400,
       BM_GETCHECK = 0xf0, BM_SETCHECK = 0xf1, WM_KEYDOWN = 0x100, VK_RETURN = 13, VK_SPACE = 32 };
static H command, sender;
static U count;
#ifdef TEST_ENTER_KEY
API(void) OutputDebugStringA(const char *);
static H radio_hwnd, next_hwnd;
static U expected_mark = 1;
#endif

#ifdef TEST_GROUP
// Each WS_GROUP starts a new group. Only the middle pair may change.
static H left, peer, right;
static void check_groups(U selected) {
    CHECK(SendMessageW(left, BM_GETCHECK, 0, 0) == 1);
    CHECK(SendMessageW(peer, BM_GETCHECK, 0, 0) == (L)!selected);
    CHECK(SendMessageW(radio_hwnd, BM_GETCHECK, 0, 0) == (L)selected);
    CHECK(SendMessageW(right, BM_GETCHECK, 0, 0) == 1);
}
#endif

static L __stdcall proc(H h, U msg, H w, L l) {
    if (msg == DM_GETDEFID) return 0x534b0000u | NEXT;
    if (msg == WM_COMMAND) {
#ifdef TEST_ENTER_KEY
#ifdef TEST_MANUAL
        if (w == RADIO && (H)l == radio_hwnd)
            CHECK(SendMessageW(radio_hwnd, BM_GETCHECK, 0, 0) == (L)expected_mark);
#endif
        if (w == RADIO && (H)l == radio_hwnd) {
#ifdef TEST_GROUP
            check_groups(1);
#endif
            OutputDebugStringA("DIALOG_CLICK_RADIO\n");
        } else if (w == NEXT && (H)l == next_hwnd)
            OutputDebugStringA("DIALOG_CLICK_NEXT\n");
        else
            OutputDebugStringA("DIALOG_COMMAND_OTHER\n");
#endif
        ++count;
        command = w;
        sender = (H)l;
        return 0;
    }
    return DefWindowProcW(h, msg, w, l);
}

typedef struct { H hwnd; U message; H w; L l; U time; int x, y; } Message;

#ifdef TEST_ENTER_KEY
#ifdef TEST_POST_RETURN
API(int) PostMessageW(H, U, H, L);
#endif
API(void) Sleep(U);
API(U) GetTickCount(void);
API(int) PeekMessageW(Message *, H, U, U, U);
API(int) TranslateMessage(const Message *);
API(L) DispatchMessageW(const Message *);

// Observe any Return events between the terminal launch and the test.
// Keep startup events visible and separate from both measured passes.
static void startup(H host, H radio) {
    U start = GetTickCount();
    OutputDebugStringA("DIALOG_STARTUP\n");
    while (GetTickCount() - start < 750) {
        Message msg;
        if (!PeekMessageW(&msg, 0, 0, 0, 1)) {
            Sleep(5);
            continue;
        }
        if (msg.w == VK_RETURN && (msg.message == WM_KEYDOWN || msg.message == 0x101)) {
            CHECK(msg.hwnd == host || msg.hwnd == radio);
            if (msg.message == WM_KEYDOWN)
                OutputDebugStringA(msg.hwnd == host ? "DOWN_HOST\n" : "DOWN_RADIO\n");
            else
                OutputDebugStringA(msg.hwnd == host ? "UP_HOST\n" : "UP_RADIO\n");
        }
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
}

// One press after each marker. Keep pumping for a duplicate or missing key-up.
static U key(H host, H radio, H button, int wide) {
#ifdef TEST_SPACE
    const int space = 1;
#else
    const int space = 0;
#endif
    U start = GetTickCount(), first = 0, down = 0, up = 0, errors = 0;
    int observed = 0;
    count = 0;
    CHECK(GetFocus() == radio && SendMessageW(radio, BM_GETCHECK, 0, 0) == (L)expected_mark);
#ifdef TEST_GROUP
    check_groups(0);
    expected_mark = 1;
#endif
    OutputDebugStringA(wide ? "DIALOG_READY_W\n" : "DIALOG_READY_A\n");
#ifdef TEST_POST_RETURN
    // Exercise the same pump without native keyboard routing.
    CHECK(PostMessageW(radio, WM_KEYDOWN, VK_RETURN, 0x001c0001));
    CHECK(PostMessageW(radio, 0x101, VK_RETURN, (L)(int32_t)0xc01c0001u));
#endif
    do {
        Message msg;
        // A native control may signal activation without queuing a key.
        if (space && !observed && count) {
            observed = 1;
            first = GetTickCount();
        }
        CHECK(GetTickCount() - start < 15000);
        if (!PeekMessageW(&msg, 0, 0, 0, 1)) {
            Sleep(5);
            continue;
        }
        int pressed = msg.message == WM_KEYDOWN;
        int match = (pressed || msg.message == 0x101) && msg.w == (H)(space ? VK_SPACE : VK_RETURN);
        if (match) {
            if (!observed) first = GetTickCount();
            observed = 1;
            if (space && msg.hwnd != radio) errors |= 1;
            CHECK(msg.hwnd == radio || msg.hwnd == host);
            if (pressed) {
                OutputDebugStringA(msg.hwnd == radio ? "DOWN_RADIO\n" : "DOWN_HOST\n");
                ++down;
            } else {
                OutputDebugStringA(msg.hwnd == radio ? "UP_RADIO\n" : "UP_HOST\n");
                ++up;
            }
            CHECK(GetFocus() == radio);
            if (down != 1 || up != (U)!pressed) errors |= 1;
        }
        // A command already present cannot be credited to IsDialogMessage.
        if (!space && match && pressed && count != 0) errors |= 2;
        int used = wide ? IsDialogMessageW(host, &msg) : IsDialogMessageA(host, &msg);
        if (!space && match && pressed) {
            if (!used || count != 1 || command != NEXT || sender != button)
                errors |= 2;
        }
        if (!used) {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    } while (!observed || GetTickCount() - first < 750);
    if (down != 1 || up != 1) errors |= 1;
    if (count == 1 && command == (H)(space ? RADIO : NEXT) && sender == (space ? radio : button)) {
        OutputDebugStringA(space ? "DIALOG_RADIO\n" : "DIALOG_NEXT\n");
    } else {
        OutputDebugStringA(count ? "DIALOG_OTHER\n" : "DIALOG_NONE\n");
        errors |= 2;
    }
    CHECK(GetFocus() == radio && SendMessageW(radio, BM_GETCHECK, 0, 0) == (L)expected_mark);
    return errors;
}
#else
static void enter(H host, H radio, H button, int wide, int enabled) {
    Message msg = {radio, WM_KEYDOWN, VK_RETURN, 1};
    CHECK(GetFocus() == radio && SendMessageW(radio, BM_GETCHECK, 0, 0) == 1);
    count = 0;
    CHECK(wide ? IsDialogMessageW(host, &msg) : IsDialogMessageA(host, &msg));
    if (enabled) {
        CHECK(count == 1 && command == NEXT && sender == button);
    } else {
        CHECK(count == 0);
    }
    CHECK(SendMessageW(radio, BM_GETCHECK, 0, 0) == 1);
}

#endif

void mainCRTStartup(void) {
    const struct { U style; void *proc; int a, b; H module, icon, cursor, brush; const W *menu, *name; }
        kind = {.proc = proc, .module = GetModuleHandleW(0), .name = L"DialogEnter"};
    CHECK(RegisterClassW(&kind));
    H host = CreateWindowExW(0, kind.name, L"Default command", 0x10cf0000,
                              60, 60, 300, 180, 0, 0, kind.module, 0);
    CHECK(host);
#ifdef TEST_MANUAL
    const U style = 4; // BS_RADIOBUTTON leaves the mark to the application.
#else
    const U style = 9; // BS_AUTORADIOBUTTON
#endif
#ifdef TEST_GROUP
    const U group = 0x50030009;
    left = CreateWindowExW(0, L"BUTTON", L"Left", group, 10, 44, 90, 24, host, 44, kind.module, 0);
    peer = CreateWindowExW(0, L"BUTTON", L"Other", group, 150, 10, 90, 24, host, 45, kind.module, 0);
#endif
    H radio = CreateWindowExW(0, L"BUTTON", L"Complete", 0x50010000 | style,
                              10, 10, 140, 24, host, RADIO, kind.module, 0);
#ifdef TEST_GROUP
    right = CreateWindowExW(0, L"BUTTON", L"Right", group, 150, 44, 90, 24, host, 46, kind.module, 0);
    CHECK(left && peer && right);
    SendMessageW(left, BM_SETCHECK, 1, 0);
    SendMessageW(right, BM_SETCHECK, 1, 0);
#endif
    H button = CreateWindowExW(0, L"BUTTON", L"Next", 0x50010001,
                               140, 80, 90, 28, host, NEXT, kind.module, 0);
    CHECK(radio && button);
    SendMessageW(radio, BM_SETCHECK, 1, 0);
    SetFocus(radio);
#ifdef TEST_ENTER_KEY
    radio_hwnd = radio;
    next_hwnd = button;
    startup(host, radio);
#endif
    U failures = 0;
    for (int wide = 0; wide < 2; ++wide) {
#ifdef TEST_ENTER_KEY
#ifdef TEST_MANUAL
        for (U mark = 0; mark <= 1; ++mark) {
            expected_mark = mark;
            SendMessageW(radio, BM_SETCHECK, mark, 0);
            OutputDebugStringA(mark ? "DIALOG_CHECKED\n" : "DIALOG_UNCHECKED\n");
            failures |= key(host, radio, button, wide) << (wide * 4 + mark * 2);
        }
#elif defined(TEST_GROUP)
        SendMessageW(radio, BM_SETCHECK, 0, 0);
        SendMessageW(peer, BM_SETCHECK, 1, 0);
        expected_mark = 0;
        failures |= key(host, radio, button, wide) << (wide * 2);
        check_groups(1);
        OutputDebugStringA("DIALOG_GROUP_OK\n");
#else
        failures |= key(host, radio, button, wide) << (wide * 2);
#endif
#else
        enter(host, radio, button, wide, 1);
        CHECK(!EnableWindow(button, 0));
        enter(host, radio, button, wide, 0);
        CHECK(EnableWindow(button, 1));
        enter(host, radio, button, wide, 1);
#endif
    }
    CHECK(DestroyWindow(host));
    ExitProcess(failures);
}
