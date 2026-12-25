// SPDX-License-Identifier: MIT
// Text copied in one program arrives in another one, in every text format.
// Exit code 0, or the number of the first step that failed.
#include <windows.h>
#include <string.h>

static HWND window;

static int put(UINT format, const void *text, size_t bytes) {
    HGLOBAL h = GlobalAlloc(GMEM_MOVEABLE, bytes);
    memcpy(GlobalLock(h), text, bytes);
    GlobalUnlock(h);
    if (!OpenClipboard(window)) return 0;
    int ok = EmptyClipboard() && SetClipboardData(format, h) == h;
    return CloseClipboard() && ok;
}

static int has(UINT format, const void *text, size_t bytes) {
    if (!IsClipboardFormatAvailable(format) || !OpenClipboard(window)) return 0;
    HGLOBAL h = GetClipboardData(format);
    const void *data = h && GlobalSize(h) >= bytes ? GlobalLock(h) : NULL;
    int same = data && !memcmp(data, text, bytes);
    if (data) GlobalUnlock(h);
    CloseClipboard();
    return same;
}

static const WCHAR first[] = L"One \x00e4\x20ac\r\nTwo", second[] = L"Answer";

// The other program: reads the first text and answers with another one.
static int other(void) {
    if (!has(CF_UNICODETEXT, first, sizeof first)) return 1;
    if (!has(CF_TEXT, "One \xe4\x80\r\nTwo", 12)) return 2;
    return put(CF_TEXT, "Answer", 7) ? 0 : 3;
}

int main(int argc, char **argv) {
    (void)argv;
    window = CreateWindowExW(0, L"STATIC", L"Clipboard", WS_POPUP, 0, 0, 10, 10, NULL, NULL, GetModuleHandleW(NULL), NULL);
    if (!window) return 40;
    if (argc > 1) return other();
    DWORD before = GetClipboardSequenceNumber();
    if (!put(CF_UNICODETEXT, first, sizeof first)) return 10;
    DWORD own = GetClipboardSequenceNumber();
    if (own == before) return 11;
    if (!has(CF_UNICODETEXT, first, sizeof first) || GetClipboardSequenceNumber() != own) return 12;

    char command[MAX_PATH + 8];
    command[0] = '"';
    DWORD n = GetModuleFileNameA(NULL, command + 1, MAX_PATH);
    strcpy(command + 1 + n, "\" x");
    STARTUPINFOA si = {.cb = sizeof si};
    PROCESS_INFORMATION pi;
    if (!CreateProcessA(NULL, command, NULL, NULL, FALSE, 0, NULL, NULL, &si, &pi)) return 20;
    if (WaitForSingleObject(pi.hProcess, 20000)) return 21;
    DWORD code = 99;
    GetExitCodeProcess(pi.hProcess, &code);
    if (code) return 21 + (int)code;
    if (GetClipboardSequenceNumber() == own) return 30;
    if (!has(CF_UNICODETEXT, second, sizeof second)) return 31;
    if (!has(CF_TEXT, "Answer", 7)) return 32;
    // Leaving the clipboard empty in this program does not bring old text back.
    if (!OpenClipboard(window) || !EmptyClipboard()) return 33;
    if (GetClipboardData(CF_UNICODETEXT)) return 34;
    CloseClipboard();
    return 0;
}
