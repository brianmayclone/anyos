// A context menu with more entries than the screen has room for. It stays in
// the work area and the last entry can be reached. The wheel moves the entries,
// and Enter then takes the one that is under the mouse, never one out of sight.
// With any argument it also asks for the mouse on the lower arrow: "mouse to X Y".
#include <windows.h>
#include <stdio.h>

enum { ENTRIES = 120 };
static int step, failures, pass, named, before, middle;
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
    if (message == WM_MENUSELECT) named = HIWORD(w) == 0xffff ? 0 : LOWORD(w);
    if (message != WM_TIMER) return DefWindowProcW(h, message, w, l);
    HWND menu = NULL;
    EnumThreadWindows(GetCurrentThreadId(), find, (LPARAM)&menu);
    if (!menu) return 0;
    RECT place, area;
    GetWindowRect(menu, &place);
    SystemParametersInfoW(SPI_GETWORKAREA, 0, &area, 0);
    if (pass) {
        int y = (place.bottom - place.top) / 2;
        switch (step++) {
        case 0:
            if (pass == 3) printf("MENU mouse to %ld %ld\n", place.left + 40, place.bottom - 6);
            break;
        case 2: if (pass < 3) PostMessageW(menu, pass == 1 ? WM_KEYDOWN : WM_MOUSEMOVE, pass == 1 ? VK_DOWN : 0, pass == 1 ? 0 : MAKELPARAM(40, y)); break;
        case 3:
            before = named;
            if (pass == 2) middle = named;
            if (pass < 3) PostMessageW(menu, WM_MOUSEWHEEL, (WPARAM)(-WHEEL_DELTA << 16), pass == 1 ? 0 : MAKELPARAM(place.left + 40, place.top + y));
            break;
        case 4:
            if (pass == 1) expect(before == 1 && !named, "nothing chosen after the wheel");
            if (pass == 2) expect(before > 1 && named > before && named <= before + 4, "the entry under the mouse after the wheel");
            if (pass == 3) break;
            before = named;
            PostMessageW(menu, WM_KEYDOWN, VK_RETURN, 0);
            break;
        // The mouse rests on the lower arrow, and the entries move. A key ends that.
        case 5: if (pass == 3) PostMessageW(menu, WM_KEYDOWN, VK_DOWN, 0); break;
        case 6: before = named; if (pass == 3) PostMessageW(menu, WM_MOUSEMOVE, 0, MAKELPARAM(40, y)); break;
        case 7:
            if (pass == 3) {
                printf("MENU after the key: %d in the middle, %d before, %d chosen by the key\n", named, middle, before);
                expect(before == 1 && named == middle, "a key ends the movement");
            }
            EndMenu();
            break;
        }
        return 0;
    }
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
int main(int argc, char **argv) {
    (void)argv;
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
    for (pass = 1; pass <= (argc > 1 ? 3 : 2); ++pass) {
        step = named = 0;
        chosen = TrackPopupMenu(menu, TPM_RETURNCMD, 200, 200, 0, h, NULL);
        printf("MENU pass %d: %d before, %d chosen\n", pass, before, chosen);
        if (pass < 3) expect(pass == 1 ? !chosen : chosen > 1 && chosen == before, pass == 1 ? "Enter takes nothing out of sight" : "Enter takes the entry under the mouse");
    }
    DestroyMenu(menu);
    printf("MENU failures %d\n", failures);
    return failures;
}
