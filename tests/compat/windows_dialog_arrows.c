// SPDX-License-Identifier: MIT
// Direct WM_KEYDOWN offers to IsDialogMessage, independent of host keyboard delivery.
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
static H radio[5], sender, command;
static U count;
static const U ids[] = {51, 120, 27, 85, 90};

static L __stdcall proc(H h, U msg, H w, L l) {
    if (msg == 0x111) {
        ++count;
        sender = (H)l;
        command = w;
        return 0;
    }
    return DefWindowProcW(h, msg, w, l);
}

typedef L (__stdcall *Proc)(H, U, H, L);
API(L) CallWindowProcW(Proc, H, U, H, L);
static Proc original;
static U requested;
static L __stdcall wants_arrows(H h, U msg, H w, L l) {
    if (msg == 0x87 && w == 0x27) {
        ++requested;
        return 0x2041; // DLGC_BUTTON | DLGC_RADIOBUTTON | DLGC_WANTARROWS
    }
    return CallWindowProcW(original, h, msg, w, l);
}

// Three radios between two other groups. Restore a known selection each time.
static int selected(U index) {
    for (U i = 0; i < 5; ++i)
        if (SendMessageW(radio[i], 0xf0, 0, 0) != (i == 0 || i == 4 || i == index)) return 0;
    return 1;
}

static U offer(H host, U key, U start, U end, int wide) {
    for (U i = 0; i < 5; ++i)
        SendMessageW(radio[i], 0xf1, i == 0 || i == 4 || i == start, 0);
    SetFocus(radio[start]);
    CHECK(GetFocus() == radio[start] && selected(start));
    U failures = 0;
    if (GetNextDlgGroupItem(host, radio[start], key == 0x25 || key == 0x26) != radio[end])
        failures |= 1;
    count = 0;
    Message msg = {radio[start], 0x100, key, 1};
    if (!(wide ? IsDialogMessageW(host, &msg) : IsDialogMessageA(host, &msg))) failures |= 2;
    if (GetFocus() != radio[end]) failures |= 4;
    if (!selected(end)) failures |= 8;
    if (start == end ? count != 0 : (count != 1 || command != ids[end] || sender != radio[end]))
        failures |= 16;
    OutputDebugStringA(failures & 1 ? "DIALOG_ROUTE_BAD\n" : "DIALOG_ROUTE_OK\n");
    OutputDebugStringA(failures & 2 ? "DIALOG_UNUSED\n" : "DIALOG_USED\n");
    OutputDebugStringA(failures & 4 ? "DIALOG_FOCUS_BAD\n" : "DIALOG_FOCUS_OK\n");
    OutputDebugStringA(failures & 8 ? "DIALOG_MARK_BAD\n" : "DIALOG_MARK_OK\n");
    OutputDebugStringA(!count ? "DIALOG_NONE\n" : failures & 16 ? "DIALOG_OTHER\n" : "DIALOG_CLICK_OK\n");
    return failures;
}

void mainCRTStartup(void) {
    const struct { U style; void *proc; int a, b; H module, icon, cursor, brush; const W *menu, *name; }
        kind = {.proc = proc, .module = GetModuleHandleW(0), .name = L"ArrowGroup"};
    CHECK(RegisterClassW(&kind));
    H host = CreateWindowExW(0, kind.name, L"Radio groups", 0x10cf0000,
                              60, 60, 300, 240, 0, 0, kind.module, 0);
    CHECK(host);
    for (U i = 0; i < 5; ++i) {
        U style = 0x50000009 | ((i == 0 || i == 1 || i == 4) ? 0x30000 : 0);
        radio[i] = CreateWindowExW(0, L"BUTTON", L"Choice", style, 10, 10 + i * 32,
                                   180, 24, host, ids[i], kind.module, 0);
        CHECK(radio[i]);
    }
    U failures = 0;
    for (int wide = 0; wide < 2; ++wide) {
        OutputDebugStringA(wide ? "DIALOG_W\n" : "DIALOG_A\n");
        failures |= offer(host, 0x27, 1, 2, wide); // Right
        failures |= offer(host, 0x25, 2, 1, wide); // Left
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
        requested = count = 0;
        Message msg = {radio[1], 0x100, 0x27, 1};
        if (wide) IsDialogMessageW(host, &msg);
        else IsDialogMessageA(host, &msg);
        CHECK(SetWindowLongPtrW(radio[1], -4, (H)original) == (H)wants_arrows);
        CHECK(requested && !count && GetFocus() == radio[1] && selected(1));
        OutputDebugStringA("DIALOG_WANTARROWS_OK\n");
    }
    CHECK(DestroyWindow(host));
    ExitProcess(failures);
}
