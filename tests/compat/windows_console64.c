// SPDX-License-Identifier: MIT
// A low preferred address exercises rebasing of the callback pointer.
#include <stdint.h>
typedef int (*Handler)(unsigned);
#define API __declspec(dllimport)
API uintptr_t GetStdHandle(int);
API int WriteConsoleW(uintptr_t, const uint16_t *, unsigned, unsigned *, void *);
API int SetConsoleCtrlHandler(Handler, int);
API unsigned GetLastError(void);
API uintptr_t GetModuleHandleW(const uint16_t *);
API unsigned SleepEx(unsigned, int);
API unsigned GetTickCount(void);
API int PathCanonicalizeA(char *, const char *);
API __declspec(noreturn) void ExitProcess(unsigned);
API uint16_t *PathFindExtensionW(const uint16_t *);
API void PathRemoveExtensionW(uint16_t *);
API int PathAppendW(uint16_t *, const uint16_t *);
API int PathRemoveFileSpecW(uint16_t *);
API uint16_t *PathCombineW(uint16_t *, const uint16_t *, const uint16_t *);
API uint16_t *PathFindFileNameW(const uint16_t *);

// Validate the startup image and kernel32 in the documented Win64
// PEB_LDR_DATA.InMemoryOrderModuleList. Never follow unbounded links.
typedef struct Link {
    struct Link *next, *prev;
} Link;
typedef struct {
    Link load, memory, init;
    uintptr_t base, entry;
    unsigned size;
    struct {
        uint16_t length, capacity;
        const uint16_t *text;
    } path, name;
} Module;
static void check_loader(void) {
    uintptr_t peb;
    __asm__("movq %%gs:0x60, %0" : "=r"(peb));
    uintptr_t loader = *(uintptr_t *)(peb + 0x18);
    if (!loader) ExitProcess(9);
    Link *head = (Link *)(loader + 0x20), *p = head->next;
    uintptr_t kernel = GetModuleHandleW(L"kernel32.dll");
    int found = 0;
    for (unsigned i = 0; p != head && i < 256; ++i, p = p->next) {
        Module *m = (Module *)(p - 1);
        if (!p || p->prev->next != p || p->next->prev != p || !m->base || !m->size ||
            !m->name.length || m->name.length > m->path.length ||
            m->name.text[m->name.length / 2] || m->path.text[m->path.length / 2])
            ExitProcess(10);
        if (!i && m->base != GetModuleHandleW(0)) ExitProcess(11);
        if (m->base == kernel && m->name.length == 24) found = 1;
    }
    if (!found || p != head) ExitProcess(12);
}

static int handler(unsigned event) { return event == 0; }
static Handler volatile relocated = handler;

#include "windows_path_prefix.h"
void mainCRTStartup(void) {
    if (!test_path_prefix()) ExitProcess(22);
    if (!test_url_unescape()) ExitProcess(23);
    if (relocated != handler || (uintptr_t)relocated < 0x08000000)
        ExitProcess(1);
    if (!SetConsoleCtrlHandler(relocated, 1) || !SetConsoleCtrlHandler(handler, 1) ||
        !SetConsoleCtrlHandler(0, 1) || !SetConsoleCtrlHandler(0, 0) ||
        !SetConsoleCtrlHandler(handler, 0) || !SetConsoleCtrlHandler(handler, 0) ||
        SetConsoleCtrlHandler(handler, 0) || GetLastError() != 87)
        ExitProcess(2);
    uint16_t path[260];
    if (PathCombineW(path, L"C:\\docs", L"sub\\..\\book") != path ||
        PathFindFileNameW(path) != path + 8 || !PathAppendW(path, L"test.pdf") ||
        PathFindFileNameW(path) != path + 13 || !PathRemoveFileSpecW(path) ||
        path[12] || path[11] != 'k')
        ExitProcess(3);
    if (PathFindExtensionW(path) != path + 12 || !PathAppendW(path, L"a.tar.gz") ||
        PathFindExtensionW(path) != path + 18)
        ExitProcess(4);
    PathRemoveExtensionW(path);
    if (path[18] || PathFindExtensionW(path) != path + 14)
        ExitProcess(5);
    static char name[260] = "C:\\test\\..\\book";
    if (!PathCanonicalizeA(name, name) || name[3] != 'b' || name[6] != 'k' || name[7] ||
        PathCanonicalizeA(name, 0) || PathCanonicalizeA(0, name))
        ExitProcess(6);
    static char too_long[261];
    for (unsigned i = 0; i < 260; ++i)
        too_long[i] = 'a';
    if (PathCanonicalizeA(name, too_long))
        ExitProcess(7);
    unsigned start = GetTickCount();
    if (SleepEx(0, 0) || SleepEx(25, 1) || GetTickCount() - start < 24)
        ExitProcess(8);
    check_loader();
    // The count is in UTF-16 code units, even when output is redirected.
    // Use BMP and supplementary characters and exclude the trailing marker.
    static const uint16_t text[] = L"WXE64_WIDE_Ω_\U0001F600_END\n!";
    const unsigned count = sizeof(text) / sizeof(*text) - 2;
    unsigned written = 0;
    if (!WriteConsoleW(GetStdHandle(-11), text, count, &written, 0) || written != count)
        ExitProcess(15);
    ExitProcess(0);
}
