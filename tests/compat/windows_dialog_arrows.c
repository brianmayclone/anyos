// SPDX-License-Identifier: MIT
// Compare direct WM_KEYDOWN offers with keys removed from the guest queue.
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
API(int) EnableWindow(H, int);
#ifndef _WIN64
#define SetWindowLongPtrW SetWindowLongW
#endif
API(H) SetWindowLongPtrW(H, int, H);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
API(void) OutputDebugStringA(const char *);
API(H) GetNextDlgGroupItem(H, H, int);
API(L) SendMessageW(H, U, H, L);
API(int) IsDialogMessageA(H, void *);
API(int) IsDialogMessageW(H, void *);

typedef struct { H hwnd; U message; H w; L l; U time; int x, y; } Message;
#ifdef TEST_LABEL
API(int) IsWindowVisible(H);
API(int) IsWindowEnabled(H);
API(int) ShowWindow(H, int);
static H label;
#endif
static H radio[5], sender, command;
static U count;
static const U ids[] = {51, 120, 27, 85, 90};

#if defined(TEST_TAB_SPACE) || defined(TEST_TAB_ALT)
static int tab_stops(U index);
static int activation_pending, command_stops;
#endif

static L __stdcall proc(H h, U msg, H w, L l) {
    if (msg == 0x111) {
        ++count;
        sender = (H)l;
        command = w;
#if defined(TEST_TAB_SPACE) || defined(TEST_TAB_ALT)
        if (activation_pending) {
            command_stops = tab_stops(2);
#ifdef TEST_TAB_ALT
            OutputDebugStringA(command_stops ? "DIALOG_ALT_COMMAND_OK\n" : "DIALOG_ALT_COMMAND_BAD\n");
#else
            OutputDebugStringA(command_stops ? "DIALOG_SPACE_COMMAND_OK\n" : "DIALOG_SPACE_COMMAND_BAD\n");
#endif
        }
#endif
        return 0;
    }
    return DefWindowProcW(h, msg, w, l);
}

typedef L (__stdcall *Proc)(H, U, H, L);
API(L) CallWindowProcW(Proc, H, U, H, L);
static Proc original;
static U requested, received;
static L __stdcall wants_arrows(H h, U msg, H w, L l) {
    if (msg == 0x87 && w == 0x27) {
        ++requested;
        return 0x2041; // DLGC_BUTTON | DLGC_RADIOBUTTON | DLGC_WANTARROWS
    }
    if (msg == 0x100 && w == 0x27) ++received;
    return CallWindowProcW(original, h, msg, w, l);
}

// Three radios between two other groups. Restore a known selection each time.
static int selected(U index) {
    for (U i = 0; i < 5; ++i)
        if (SendMessageW(radio[i], 0xf0, 0, 0) != (i == 0 || i == 4 || i == index)) return 0;
    return 1;
}

#ifdef TEST_ARROW_KEYS
API(void) Sleep(U);
API(U) GetTickCount(void);
API(int) PeekMessageW(Message *, H, U, U, U);
API(int) TranslateMessage(const Message *);
API(L) DispatchMessageW(const Message *);

// Check both transitions and any delayed commands. Keep the actual HWND
// supplied by the queue, including when WXE delivers arrows to the host.
static U queued(H host, U key, U start, U end, int wide) {
    U begin = GetTickCount(), first = 0, down = 0, up = 0, failures = 0;
    if (key == 9) OutputDebugStringA(start == 0 ? "DIALOG_TAB_FORWARD\n" : "DIALOG_TAB_BACKWARD\n");
    else OutputDebugStringA(wide ? "DIALOG_READY_W\n" : "DIALOG_READY_A\n");
    do {
        CHECK(GetTickCount() - begin < 15000);
        Message msg;
        if (!PeekMessageW(&msg, 0, 0, 0, 1)) {
            Sleep(5);
            continue;
        }
        int navigation = (msg.message == 0x100 || msg.message == 0x101) &&
                         (msg.w == 9 || msg.w == 0x20 || (msg.w >= 0x25 && msg.w <= 0x28));
        int press = navigation && msg.message == 0x100;
        if (navigation) {
            if (!down && !up) first = GetTickCount();
            if (msg.w != key || (key == 0x20 && msg.hwnd != radio[start])) failures |= 32;
            if (press) {
                if (++down != 1 || up || count || (msg.hwnd != host && msg.hwnd != radio[start]))
                    failures |= 32;
                OutputDebugStringA(msg.hwnd == host ? "DOWN_HOST\n" : "DOWN_RADIO\n");
            } else {
                if (++up != 1 || down != 1 ||
                    (msg.hwnd != host && msg.hwnd != radio[start] && msg.hwnd != radio[end]))
                    failures |= 32;
                OutputDebugStringA(msg.hwnd == host ? "UP_HOST\n" : "UP_RADIO\n");
            }
        }
        int used = wide ? IsDialogMessageW(host, &msg) : IsDialogMessageA(host, &msg);
        if (!used) {
            if (press) failures |= 2;
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    } while ((!down && !up) || GetTickCount() - first < 750);
    return failures | (down == 1 && up == 1 ? 0 : 32);
}
#endif

static U offer(H host, U key, U start, U end, int wide) {
    for (U i = 0; i < 5; ++i)
        SendMessageW(radio[i], 0xf1, i == 0 || i == 4 || i == start, 0);
    SetFocus(radio[start]);
    CHECK(GetFocus() == radio[start] && selected(start));
    U failures = 0;
    H neighbor = radio[end];
#ifdef TEST_LABEL
    if (IsWindowVisible(label) && IsWindowEnabled(label)) neighbor = label;
#endif
    if (GetNextDlgGroupItem(host, radio[start], key == 0x25 || key == 0x26) != neighbor)
        failures |= 1;
    count = 0;
#ifdef TEST_ARROW_KEYS
    failures |= queued(host, key, start, end, wide);
#else
    Message msg = {radio[start], 0x100, key, 1};
    if (!(wide ? IsDialogMessageW(host, &msg) : IsDialogMessageA(host, &msg))) failures |= 2;
#endif
    if (GetFocus() != radio[end]) failures |= 4;
#ifdef TEST_MANUAL
    if (!selected(start)) failures |= 8;
    if (count) failures |= 16;
#else
    if (!selected(end)) failures |= 8;
    if (start == end ? count != 0 : (count != 1 || command != ids[end] || sender != radio[end]))
        failures |= 16;
#endif
    OutputDebugStringA(failures & 1 ? "DIALOG_ROUTE_BAD\n" : "DIALOG_ROUTE_OK\n");
    OutputDebugStringA(failures & 2 ? "DIALOG_UNUSED\n" : "DIALOG_USED\n");
    OutputDebugStringA(failures & 4 ? "DIALOG_FOCUS_BAD\n" : "DIALOG_FOCUS_OK\n");
    OutputDebugStringA(failures & 8 ? "DIALOG_MARK_BAD\n" : "DIALOG_MARK_OK\n");
    OutputDebugStringA(!count ? "DIALOG_NONE\n" : failures & 16 ? "DIALOG_OTHER\n" : "DIALOG_CLICK_OK\n");
    return failures;
}

#ifdef TEST_ARROW_TAB
API(int) GetWindowLongW(H, int);
API(H) GetNextDlgTabItem(H, H, int);

static int returned_to_selection(U index, U errors) {
    H focus = GetFocus();
    int marks = selected(index);
    OutputDebugStringA(errors & 2 ? "DIALOG_TAB_UNUSED\n" : "DIALOG_TAB_USED\n");
    if (errors & 32) OutputDebugStringA("DIALOG_TAB_TRANSITION_BAD\n");
    OutputDebugStringA(focus == radio[index] ? "DIALOG_TAB_FOCUS_OK\n" : "DIALOG_TAB_FOCUS_BAD\n");
    OutputDebugStringA(marks ? "DIALOG_TAB_MARK_OK\n" : "DIALOG_TAB_MARK_BAD\n");
    OutputDebugStringA(count ? "DIALOG_TAB_COMMAND_BAD\n" : "DIALOG_TAB_COMMAND_OK\n");
    return !errors && focus == radio[index] && marks && !count;
}

static int tab_stops(U index) {
    for (U i = 0; i < 5; ++i) {
        int stop = !!(GetWindowLongW(radio[i], -16) & 0x10000);
        if (stop != (i == 0 || i == 4 || i == index)) return 0;
    }
    return 1;
}

// The outside groups provide stable anchors on both sides of the selection.
static U tab_return(H host, U index, int wide) {
    U failures = tab_stops(index) ? 0 : 32;
    H forward = GetNextDlgTabItem(host, radio[0], 0);
    H backward = GetNextDlgTabItem(host, radio[4], 1);
    if (forward != radio[index] || backward != radio[index]) failures |= 64;
    SetFocus(radio[0]);
    CHECK(GetFocus() == radio[0] && selected(index));
    count = 0;
#ifdef TEST_ARROW_KEYS
    U next = queued(host, 9, 0, index, wide);
    if (!returned_to_selection(index, next)) {
        OutputDebugStringA("DIALOG_FORWARD_RETURN_BAD\n");
        failures |= 128;
    } else OutputDebugStringA("DIALOG_FORWARD_RETURN_OK\n");
    SetFocus(radio[4]);
    CHECK(GetFocus() == radio[4] && selected(index));
    count = 0;
    U previous = queued(host, 9, 4, index, wide);
    if (!returned_to_selection(index, previous)) {
        OutputDebugStringA("DIALOG_BACK_RETURN_BAD\n");
        failures |= 128;
    } else OutputDebugStringA("DIALOG_BACK_RETURN_OK\n");
#else
    Message msg = {radio[0], 0x100, 9, 1};
    int used = wide ? IsDialogMessageW(host, &msg) : IsDialogMessageA(host, &msg);
    if (!returned_to_selection(index, used ? 0 : 2)) failures |= 128;
#endif
    OutputDebugStringA(failures & 32 ? "DIALOG_STYLE_BAD\n" : "DIALOG_STYLE_OK\n");
    OutputDebugStringA(forward == radio[index] ? "DIALOG_FORWARD_OK\n" : "DIALOG_FORWARD_BAD\n");
    OutputDebugStringA(backward == radio[index] ? "DIALOG_BACK_OK\n" : "DIALOG_BACK_BAD\n");
    OutputDebugStringA(failures & 128 ? "DIALOG_TAB_BAD\n" : "DIALOG_TAB_OK\n");
    return failures;
}
#endif

void mainCRTStartup(void) {
    const struct { U style; void *proc; int a, b; H module, icon, cursor, brush; const W *menu, *name; }
        kind = {.proc = proc, .module = GetModuleHandleW(0), .name = L"ArrowGroup"};
    CHECK(RegisterClassW(&kind));
    H host = CreateWindowExW(0, kind.name, L"Radio groups", 0x10cf0000,
                              60, 60, 300, 240, 0, 0, kind.module, 0);
    CHECK(host);
    for (U i = 0; i < 5; ++i) {
#ifdef TEST_MANUAL
        const U kind_bits = 4;
#else
        const U kind_bits = 9;
#endif
        U style = 0x50000000 | kind_bits | ((i == 0 || i == 1 || i == 4) ? 0x30000 : 0);
#ifdef TEST_LABEL
        if (i == 2) {
            label = CreateWindowExW(0, L"STATIC", L"Caption", 0x50000000,
                                    195, 59, 80, 20, host, 74, kind.module, 0);
            CHECK(label);
        }
#endif
        const W *caption = L"Choice";
#ifdef TEST_TAB_ALT
        if (i == 2) caption = L"&Choice";
#endif
        radio[i] = CreateWindowExW(0, L"BUTTON", caption, style, 10, 10 + i * 32,
                                   180, 24, host, ids[i], kind.module, 0);
        CHECK(radio[i]);
    }
    U failures = 0;
    for (int wide = 0; wide < 2; ++wide) {
        OutputDebugStringA(wide ? "DIALOG_W\n" : "DIALOG_A\n");
#ifdef TEST_LABEL
        ShowWindow(label, 5);
        EnableWindow(label, 1);
        CHECK(IsWindowVisible(label) && IsWindowEnabled(label));
        OutputDebugStringA("DIALOG_LABEL_VISIBLE\n");
        failures |= offer(host, 0x27, 1, 1, wide);
        failures |= offer(host, 0x25, 2, 2, wide);
        EnableWindow(label, 0);
        CHECK(IsWindowVisible(label) && !IsWindowEnabled(label));
        OutputDebugStringA("DIALOG_LABEL_DISABLED\n");
        failures |= offer(host, 0x27, 1, 2, wide);
        failures |= offer(host, 0x25, 2, 1, wide);
        ShowWindow(label, 0);
        EnableWindow(label, 1);
        CHECK(!IsWindowVisible(label) && IsWindowEnabled(label));
        OutputDebugStringA("DIALOG_LABEL_HIDDEN\n");
#endif
#ifdef TEST_ARROW_TAB
        for (U i = 0; i < 5; ++i)
            SendMessageW(radio[i], 0xf1, i == 0 || i == 1 || i == 4, 0);
        OutputDebugStringA("DIALOG_INITIAL\n");
        failures |= tab_return(host, 1, wide);
#if defined(TEST_TAB_SPACE) || defined(TEST_TAB_ALT)
#ifdef TEST_TAB_SPACE
        SetFocus(radio[2]);
        CHECK(GetFocus() == radio[2] && selected(1));
#else
        CHECK(GetFocus() == radio[1] && selected(1));
#endif
        count = 0;
#ifdef TEST_TAB_SPACE
        OutputDebugStringA("DIALOG_SPACE_BEGIN\n");
#else
        OutputDebugStringA("DIALOG_ALT_BEGIN\n");
#endif
        command_stops = 0;
        activation_pending = 1;
#ifdef TEST_TAB_SPACE
        CHECK(!(queued(host, 0x20, 2, 2, wide) & 32));
#else
        // WXEUI handles the mnemonic before the guest receives a key pair.
        OutputDebugStringA(wide ? "DIALOG_READY_W\n" : "DIALOG_READY_A\n");
        U begin = GetTickCount(), first = 0;
        do {
            CHECK(GetTickCount() - begin < 15000);
            Message msg;
            if (!PeekMessageW(&msg, 0, 0, 0, 1)) {
                Sleep(5);
                continue;
            }
            if (!(wide ? IsDialogMessageW(host, &msg) : IsDialogMessageA(host, &msg))) {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            if (count && !first) first = GetTickCount();
        } while (!first || GetTickCount() - first < 750);
#endif
        activation_pending = 0;
        if (!command_stops) failures |= 32;
        CHECK(GetFocus() == radio[2] && selected(2));
        CHECK(count == 1 && sender == radio[2] && command == ids[2]);
#ifdef TEST_TAB_SPACE
        OutputDebugStringA("DIALOG_SPACE_SELECTED\n");
#else
        OutputDebugStringA("DIALOG_ALT_SELECTED\n");
#endif
        failures |= tab_return(host, 2, wide);
#ifdef TEST_TAB_SPACE
        OutputDebugStringA("DIALOG_SPACE_END\n");
#else
        OutputDebugStringA("DIALOG_ALT_END\n");
#endif
#endif
#endif
        failures |= offer(host, 0x27, 1, 2, wide); // Right
#ifdef TEST_ARROW_TAB
        failures |= tab_return(host, 2, wide);
#endif
        failures |= offer(host, 0x25, 2, 1, wide); // Left
#ifdef TEST_ARROW_TAB
        failures |= tab_return(host, 1, wide);
#endif
        failures |= offer(host, 0x28, 3, 1, wide); // Down wraps
        failures |= offer(host, 0x26, 1, 3, wide); // Up wraps
        OutputDebugStringA("DIALOG_DISABLED_PEER\n");
        EnableWindow(radio[2], 0);
        failures |= offer(host, 0x27, 1, 3, wide);
        EnableWindow(radio[2], 1);
        OutputDebugStringA("DIALOG_SINGLE\n");
        failures |= offer(host, 0x25, 4, 4, wide);

        SendMessageW(radio[1], 0xf1, 1, 0);
        SetFocus(radio[1]);
        CHECK(GetFocus() == radio[1] && selected(1));
        original = (Proc)SetWindowLongPtrW(radio[1], -4, (H)wants_arrows);
        CHECK(original);
        requested = received = count = 0;
#ifdef TEST_ARROW_KEYS
        U reserved = queued(host, 0x27, 1, 1, wide);
        OutputDebugStringA(reserved & 2 ? "DIALOG_CALLER_DISPATCH\n" : "DIALOG_INTERNAL_DISPATCH\n");
        failures |= reserved & ~2u; // Either dispatch path must deliver the key exactly once.
        CHECK(received == 1);
#else
        Message msg = {radio[1], 0x100, 0x27, 1};
        if (wide) IsDialogMessageW(host, &msg);
        else IsDialogMessageA(host, &msg);
#endif
        CHECK(SetWindowLongPtrW(radio[1], -4, (H)original) == (H)wants_arrows);
        CHECK(requested && !count && GetFocus() == radio[1] && selected(1));
        OutputDebugStringA("DIALOG_WANTARROWS_OK\n");
    }
    CHECK(DestroyWindow(host));
    ExitProcess(failures);
}
