// SPDX-License-Identifier: MIT
// Dialog item numbers, radio groups, position batches, drawing state and local
// memory of PE32. Exits with 0, or with the number of the failed check.
#include <stdint.h>
typedef uint32_t U;
typedef struct { int left, top, right, bottom; } Rect;
#define API __declspec(dllimport)
#define CALL __stdcall
API __declspec(noreturn) void CALL ExitProcess(U);
API U CALL GetLastError(void);
API void *CALL LocalAlloc(U, U);
API void *CALL LocalFree(void *);
API void *CALL LocalLock(void *);
API int CALL LocalUnlock(void *);
API U CALL GetProfileIntA(const char *, const char *, U);
API int CALL WriteProfileStringA(const char *, const char *, const char *);
API U CALL CreateWindowExA(U, const char *, const char *, U, int, int, int, int, U, U, U, void *);
API int CALL DestroyWindow(U);
API int CALL EnableWindow(U, int);
API int CALL GetWindowRect(U, Rect *);
API int CALL SetDlgItemInt(U, int, U, int);
API U CALL GetDlgItemInt(U, int, int *, int);
API int CALL SetDlgItemTextA(U, int, const char *);
API int CALL CheckRadioButton(U, int, int, int);
API U CALL IsDlgButtonChecked(U, int);
API U CALL GetNextDlgGroupItem(U, U, int);
API U CALL BeginDeferWindowPos(int);
API U CALL DeferWindowPos(U, U, U, int, int, int, int, U);
API int CALL EndDeferWindowPos(U);
API U CALL GetDC(U);
API int CALL ReleaseDC(U, U);
API U CALL SetTextColor(U, U);
API U CALL GetTextColor(U);
API U CALL SetBkColor(U, U);
API U CALL GetBkColor(U);
API int CALL SetBkMode(U, int);
API int CALL GetBkMode(U);
#define CHECK(n, x) do { if (!(x)) ExitProcess(n); } while (0)

static U item(const char *type, U style, int id, U parent) {
    return CreateWindowExA(0, type, "x", 0x50000000 | style, 10, 20 * id, 80, 20, parent, (U)id, 0, 0);
}
void mainCRTStartup(void) {
    char *block = LocalAlloc(0x40, 8);
    CHECK(1, block && LocalLock(block) == block && !LocalUnlock(block) && GetLastError() == 158 && !LocalFree(block));
    CHECK(2, !LocalLock(0) && GetLastError() == 6);
    CHECK(3, WriteProfileStringA("wxe probe", "number", "42") && GetProfileIntA("wxe probe", "number", 7) == 42);
    CHECK(4, GetProfileIntA("wxe probe", "absent", 7) == 7 && WriteProfileStringA("wxe probe", 0, 0));

    U top = CreateWindowExA(0, "STATIC", "probe", 0x10cf0000, 0, 0, 300, 300, 0, 0, 0, 0);
    CHECK(5, top);
    U edit = item("EDIT", 0x20000, 1, top);
    U a = item("BUTTON", 0x20009, 2, top), b = item("BUTTON", 9, 3, top), c = item("BUTTON", 9, 4, top);
    U last = item("BUTTON", 0x20000, 5, top);
    CHECK(6, edit && a && b && c && last);

    int valid = 0;
    CHECK(7, SetDlgItemInt(top, 1, (U)-123, 1) && GetDlgItemInt(top, 1, &valid, 1) == (U)-123 && valid);
    CHECK(8, !GetDlgItemInt(top, 1, &valid, 0) && !valid);
    CHECK(9, SetDlgItemInt(top, 1, 4000000000u, 0) && GetDlgItemInt(top, 1, &valid, 0) == 4000000000u && valid);
    CHECK(10, SetDlgItemTextA(top, 1, "12x") && !GetDlgItemInt(top, 1, &valid, 1) && !valid);

    CHECK(11, CheckRadioButton(top, 2, 4, 3) && !IsDlgButtonChecked(top, 2) && IsDlgButtonChecked(top, 3) == 1);
    CHECK(12, CheckRadioButton(top, 2, 4, 4) && !IsDlgButtonChecked(top, 3) && IsDlgButtonChecked(top, 4) == 1);

    CHECK(13, GetNextDlgGroupItem(top, a, 0) == b && GetNextDlgGroupItem(top, b, 0) == c);
    CHECK(14, GetNextDlgGroupItem(top, c, 0) == a && GetNextDlgGroupItem(top, a, 1) == c && GetNextDlgGroupItem(top, c, 1) == b);
    EnableWindow(b, 0);
    CHECK(15, GetNextDlgGroupItem(top, a, 0) == c && GetNextDlgGroupItem(top, last, 0) == last);
    CHECK(16, !GetNextDlgGroupItem(top, 12345, 0));

    Rect before, after;
    U batch = BeginDeferWindowPos(1);
    CHECK(17, batch && GetWindowRect(a, &before));
    batch = DeferWindowPos(batch, a, 0, 30, 60, 90, 25, 0x14); // more than announced
    CHECK(18, batch && (batch = DeferWindowPos(batch, c, 0, 40, 100, 70, 20, 0x14)));
    CHECK(19, GetWindowRect(a, &after) && after.left == before.left);
    CHECK(20, EndDeferWindowPos(batch) && GetWindowRect(a, &after));
    CHECK(21, after.left == before.left + 20 && after.right - after.left == 90 && after.bottom - after.top == 25);
    CHECK(22, !EndDeferWindowPos(batch));
    batch = BeginDeferWindowPos(1);
    CHECK(23, batch && !DeferWindowPos(batch, 12345, 0, 0, 0, 1, 1, 0) && !EndDeferWindowPos(batch));

    U dc = GetDC(top);
    CHECK(24, dc && SetTextColor(dc, 0x123456) != ~0u && GetTextColor(dc) == 0x123456);
    CHECK(25, SetBkColor(dc, 0x654321) != ~0u && GetBkColor(dc) == 0x654321);
    CHECK(26, SetBkMode(dc, 1) && GetBkMode(dc) == 1 && GetTextColor(0) == ~0u);
    ReleaseDC(top, dc);
    CHECK(27, DestroyWindow(top));
    ExitProcess(0);
}
