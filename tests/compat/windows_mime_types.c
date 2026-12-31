// SPDX-License-Identifier: MIT
// The type of a document by content, proposal and name. Exits with 0.
#include <stddef.h>
#include <stdint.h>
#define API(type) __declspec(dllimport) type __stdcall
typedef uint32_t U;
typedef uint16_t W;
API(U) FindMimeFromData(void *, const W *, const void *, U, const W *, U, W **, U);
API(void) CoTaskMemFree(void *);
__declspec(dllimport) __declspec(noreturn) void __stdcall ExitProcess(U);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
static int type(const W *url, const char *data, U n, const W *proposed, const W *wanted) {
    W *out = NULL;
    if (FindMimeFromData(NULL, url, data, n, proposed, 0, &out, 0) || !out) return 0;
    U i = 0;
    while (out[i] && out[i] == wanted[i]) ++i;
    int same = out[i] == wanted[i];
    CoTaskMemFree(out);
    return same;
}
void start(void) {
    CHECK(type(NULL, "\x89PNG\r\n\x1a\n", 8, NULL, L"image/x-png"));
    CHECK(type(L"C:\\Pictures\\Welcome.PNG", NULL, 0, NULL, L"image/x-png"));
    CHECK(type(NULL, "just words", 10, NULL, L"text/plain"));
    CHECK(type(NULL, "%PDF-", 5, L"image/webp", L"image/webp"));
    W *out = NULL;
    CHECK(FindMimeFromData(NULL, NULL, NULL, 0, NULL, 0, &out, 0) == 0x80070057u);
    CHECK(FindMimeFromData(NULL, L"unknown", NULL, 0, NULL, 0, &out, 0) == 0x80070002u && !out);
    ExitProcess(0);
}
