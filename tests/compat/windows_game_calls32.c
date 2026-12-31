// SPDX-License-Identifier: MIT
// PE32: small calls that games import and WXE did not have. A missing import
// ends the program with 127. Serious Sam 3 stopped at _mbstrlen, the episodes
// of Back to the Future import InvalidateRgn. Exit 0 or the failing line.
#include <windows.h>
#include <mmsystem.h>
#include <stdlib.h>
#define CHECK(c) do { if (!(c)) ExitProcess(__LINE__); } while (0)
_CRTIMP size_t __cdecl _mbstrlen(const char *);

static volatile LONG fired;
static void CALLBACK count(void *context, BOOLEAN timeout) { (void)context, (void)timeout, InterlockedIncrement(&fired); }

int main(void) {
    CHECK(_mbstrlen("Serious") == 7 && !_mbstrlen(""));

    HWND window = CreateWindowExW(0, L"STATIC", L"Calls", WS_POPUP | WS_VISIBLE, 40, 40, 200, 200, NULL, NULL, NULL, NULL);
    RECT area;
    HRGN region = CreateRectRgn(10, 20, 60, 90), empty = CreateRectRgn(0, 0, 0, 0);
    CHECK(window && region && empty);
    CHECK(ValidateRect(window, NULL) && InvalidateRgn(window, empty, FALSE) && !GetUpdateRect(window, &area, FALSE));
    CHECK(InvalidateRgn(window, region, FALSE) && GetUpdateRect(window, &area, FALSE));
    CHECK(area.left == 10 && area.top == 20 && area.right == 60 && area.bottom == 90);
    FlashWindow(window, TRUE);
    CHECK(!FlashWindow((HWND)4, TRUE) && GetLastError() == ERROR_INVALID_WINDOW_HANDLE);

    CURSORINFO cursor = {.cbSize = sizeof cursor};
    CHECK(GetCursorInfo(&cursor));
    cursor.cbSize = 4;
    CHECK(!GetCursorInfo(&cursor) && GetLastError() == ERROR_INVALID_PARAMETER);
    CHECK(LoadKeyboardLayoutA("00000409", KLF_ACTIVATE));

    JOYINFOEX joystick = {.dwSize = sizeof joystick, .dwFlags = JOY_RETURNALL};
    CHECK(joyGetNumDevs() == 16);
    CHECK(joyGetPosEx(JOYSTICKID1, &joystick) == JOYERR_UNPLUGGED && joyGetPosEx(99, &joystick) == JOYERR_PARMS);
    CHECK(waveInMessage(NULL, 0, 0, 0) != MMSYSERR_NOERROR);

    HANDLE timer;
    CHECK(CreateTimerQueueTimer(&timer, NULL, count, NULL, 60000, 60000, WT_EXECUTEDEFAULT));
    CHECK(ChangeTimerQueueTimer(NULL, timer, 20, 0));
    Sleep(400);
    CHECK(fired == 1);
    CHECK(ChangeTimerQueueTimer(NULL, timer, 20, 20)); // It has fired and stays so.
    Sleep(200);
    CHECK(fired == 1 && DeleteTimerQueueTimer(NULL, timer, INVALID_HANDLE_VALUE));
    CHECK(!ChangeTimerQueueTimer(NULL, timer, 1, 1));
    return 0;
}
