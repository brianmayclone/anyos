// SPDX-License-Identifier: MIT
// Fields with one line: capital letters, small letters, password, digits,
// centred. Type into them and compare with the lines below, which show what
// the program reads. Escape or the close button ends it.
#include <windows.h>

static HWND fields[5], results[5];
static const DWORD styles[5] = {ES_UPPERCASE | ES_AUTOHSCROLL, ES_LOWERCASE | ES_AUTOHSCROLL,
                                ES_PASSWORD | ES_AUTOHSCROLL, ES_NUMBER, ES_CENTER};

static LRESULT CALLBACK proc(HWND h, UINT message, WPARAM w, LPARAM l) {
    WCHAR text[64];
    unsigned id = LOWORD(w) - 100;
    if (message == WM_COMMAND && HIWORD(w) == EN_CHANGE && id < 5) {
        GetWindowTextW(fields[id], text, 64);
        SetWindowTextW(results[id], text);
        return 0;
    }
    if (message == WM_DESTROY) PostQuitMessage(0);
    return DefWindowProcW(h, message, w, l);
}

int WINAPI WinMain(HINSTANCE instance, HINSTANCE previous, LPSTR command, int show) {
    (void)previous, (void)command, (void)show;
    WNDCLASSW c = {.lpfnWndProc = proc, .hInstance = instance, .lpszClassName = L"EditSingle",
                   .hbrBackground = (HBRUSH)(COLOR_BTNFACE + 1)};
    RegisterClassW(&c);
    HWND window = CreateWindowW(c.lpszClassName, L"Single lines", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 60, 60, 420, 260,
                                NULL, NULL, instance, NULL);
    for (int i = 0; i < 5; ++i) {
        fields[i] = CreateWindowW(L"EDIT", L"", WS_CHILD | WS_VISIBLE | WS_BORDER | WS_TABSTOP | styles[i], 16,
                                  16 + 40 * i, 120, 23, window, (HMENU)(INT_PTR)(100 + i), instance, NULL);
        results[i] = CreateWindowW(L"STATIC", L"-", WS_CHILD | WS_VISIBLE, 160, 18 + 40 * i, 220, 20, window, NULL,
                                   instance, NULL);
    }
    SendMessageW(fields[0], EM_LIMITTEXT, 5, 0);
    SetFocus(fields[0]);
    MSG m;
    while (GetMessageW(&m, NULL, 0, 0) > 0) {
        if (m.message == WM_KEYDOWN && m.wParam == VK_ESCAPE) break;
        if (IsDialogMessageW(window, &m)) continue;
        TranslateMessage(&m);
        DispatchMessageW(&m);
    }
    return 0;
}
