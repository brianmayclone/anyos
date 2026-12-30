// SPDX-License-Identifier: MIT
// Win64 built-in RichEdit streaming. A nonzero exit identifies the failed line.
#include <windows.h>
#include <richedit.h>
#include <stddef.h>

_Static_assert(sizeof(DWORD_PTR) == 8 && offsetof(EDITSTREAM, pfnCallback) == 12,
               "expected the four-byte packed Win64 EDITSTREAM");
#define CHECK(expr) do { if (!(expr)) ExitProcess(__LINE__); } while (0)
#define COOKIE ((DWORD_PTR)0x1234567887654321ULL)

static const char *input;
static unsigned calls;
static BOOL fail;
static HWND destroy;

static DWORD CALLBACK supply(DWORD_PTR cookie, LPBYTE buffer, LONG size, LONG *count) {
    CHECK(cookie == COOKIE && buffer && count && size > 0);
    ++calls;
    *count = 0;
    if (destroy) {
        CHECK(calls == 1 && DestroyWindow(destroy));
        *count = 1;
        buffer[0] = '{';
        return 0;
    }
    if (fail && calls == 2) return ERROR_READ_FAULT;
    // Force control words, numbers and Unicode fallback characters across calls.
    while (*count < size && *count < 3 && *input)
        buffer[(*count)++] = (BYTE)*input++;
    return 0;
}

static void stream(HWND edit, const char *data, DWORD error) {
    EDITSTREAM source = {COOKIE, 0xffffffffu, supply};
    input = data;
    calls = 0;
    fail = error == ERROR_READ_FAULT;
    LRESULT units = SendMessageW(edit, EM_STREAMIN, SF_RTF, (LPARAM)&source);
    CHECK(source.dwError == error);
    CHECK(units == (error ? 0 : 4));
    CHECK(calls >= 2 && (fail ? calls == 2 : *input == 0));
    // Both failed attempts must leave the entire previous value intact.
    WCHAR text[16];
    CHECK(GetWindowTextW(edit, text, 16) == 4);
    CHECK(text[0] == L'A' && text[1] == 0x0141 && text[2] == 0x03a9 &&
          text[3] == L'Z' && text[4] == 0);
}

void mainCRTStartup(void) {
    HINSTANCE self = GetModuleHandleW(NULL);
    HWND top = CreateWindowExW(0, L"STATIC", L"RTF", WS_POPUP,
                               0, 0, 240, 80, NULL, NULL, self, NULL);
    CHECK(top);
    HWND edit = CreateWindowExW(0, L"RichEdit20W", L"old", WS_CHILD | ES_MULTILINE,
                                0, 0, 200, 60, top, (HMENU)1, self, NULL);
    CHECK(edit);
    stream(edit, "{\\rtf1\\ansi{\\*\\listtable\\listid2147483647}"
                 "\\listid-2147483648 A\\ansicpg1250\\'a3\\u937?Z}", 0);
    stream(edit, "{\\rtf1 partial}", ERROR_READ_FAULT);
    stream(edit, "{\\rtf1 truncated", ERROR_INVALID_DATA);
    EDITSTREAM source = {COOKIE, 0, supply};
    destroy = edit;
    calls = 0;
    CHECK(!SendMessageW(edit, EM_STREAMIN, SF_RTF, (LPARAM)&source));
    CHECK(calls == 1 && source.dwError == ERROR_INVALID_WINDOW_HANDLE);
    CHECK(DestroyWindow(top));
    ExitProcess(0);
}
