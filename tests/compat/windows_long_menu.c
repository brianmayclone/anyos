// A context menu with more entries than the screen has room for. It stays in
// the work area, moves under the wheel, and the last entry can be reached.
#include <windows.h>
#include <stdio.h>

enum { ENTRIES = 120 };
static int step, failures;
static void expect(int ok, const char *what) {
    if (!ok) ++failures;
    printf("MENU %s: %s\n", what, ok ? "ok" : "WRONG");
}
static BOOL CALLBACK find(HWND window, LPARAM out) {
    WCHAR name[32];
    if (!IsWindowVisible(window) || !GetClassNameW(window, name, 32)) return TRUE;
    if (lstrcmpW(name, L"WxePopupMenu") && lstrcmpW(name, L"#32768")) return TRUE;
    *(HWND *)out = window;
    return FALSE;
}
static LRESULT CALLBACK proc(HWND h, UINT message, WPARAM w, LPARAM l) {
    if (message != WM_TIMER) return DefWindowProcW(h, message, w, l);
    HWND menu = NULL;
    EnumThreadWindows(GetCurrentThreadId(), find, (LPARAM)&menu);
    if (!menu) return 0;
    RECT place, area;
    GetWindowRect(menu, &place);
    SystemParametersInfoW(SPI_GETWORKAREA, 0, &area, 0);
    switch (step++) {
    case 0:
        expect(place.top >= area.top && place.bottom <= area.bottom, "inside the work area");
        break;
    case 3: PostMessageW(menu, WM_MOUSEWHEEL, (WPARAM)(-WHEEL_DELTA << 16), 0); break;
    case 5: PostMessageW(menu, WM_KEYDOWN, VK_UP, 0); break; // from the first entry to the last
    case 8: PostMessageW(menu, WM_KEYDOWN, VK_RETURN, 0); break;
    case 12: EndMenu(); break;
    }
    return 0;
}
int main(void) {
    setvbuf(stdout, NULL, _IONBF, 0);
    WNDCLASSW c = {.lpfnWndProc = proc, .lpszClassName = L"LongMenu", .hCursor = LoadCursorW(NULL, (LPCWSTR)IDC_ARROW)};
    RegisterClassW(&c);
    HWND h = CreateWindowW(L"LongMenu", L"Long menu", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 40, 40, 400, 300, NULL, NULL, NULL, NULL);
    HMENU menu = CreatePopupMenu();
    for (int i = 1; i <= ENTRIES; ++i) {
        WCHAR text[32];
        wsprintfW(text, L"Entry %d", i);
        AppendMenuW(menu, MF_STRING, (UINT_PTR)i, text);
    }
    SetForegroundWindow(h);
    SetTimer(h, 1, 700, NULL);
    int chosen = TrackPopupMenu(menu, TPM_RETURNCMD, 200, 200, 0, h, NULL);
    expect(step > 0, "shown");
    expect(chosen == ENTRIES, "the last entry");
    DestroyMenu(menu);
    printf("MENU failures %d\n", failures);
    return failures;
}
