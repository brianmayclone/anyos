// SPDX-License-Identifier: MIT
// Read-only and private views of a large file, whose pages load on first use.
#include <stddef.h>
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
typedef uintptr_t H;
#define API __declspec(dllimport)
#define CALL __stdcall
API H CALL CreateFileW(const W *, U, U, void *, U, U, H);
API int CALL WriteFile(H, const void *, U, U *, void *);
API int CALL ReadFile(H, void *, U, U *, void *);
API U CALL SetFilePointer(H, int, int *, U);
API int CALL SetEndOfFile(H);
API int CALL CloseHandle(H);
API int CALL DeleteFileW(const W *);
API U CALL GetLastError(void);
API H CALL CreateFileMappingW(H, void *, U, U, U, const W *);
API void *CALL MapViewOfFile(H, U, U, U, size_t);
API int CALL UnmapViewOfFile(const void *);
API size_t CALL VirtualQuery(const void *, void *, size_t);
API int CALL VirtualProtect(void *, size_t, U, U *);
API int CALL ReadProcessMemory(H, const void *, void *, size_t, size_t *);
API H CALL OpenProcess(U, int, U);
API U CALL GetCurrentProcessId(void);
API const W *CALL GetCommandLineW(void);
API U CALL GetModuleFileNameW(H, W *, U);
API int CALL CreateProcessW(const W *, W *, void *, void *, int, U, void *, const W *, void *, void *);
API U CALL WaitForSingleObject(H, U);
API int CALL GetExitCodeProcess(H, U *);
API int CALL TerminateProcess(H, U);
API int CALL WriteProcessMemory(H, void *, const void *, size_t, size_t *);
API int CALL MoveFileExW(const W *, const W *, U);
API void CALL Sleep(U);
API __declspec(noreturn) void CALL ExitProcess(U);
#define PAGE 4096
#define WORDS (PAGE / 4)
#define PAGES 300
#define NONE ((H)-1)
#define CHECK(ok, code) do { if (!(ok)) ExitProcess(code); } while (0)
typedef struct { uintptr_t base, allocation; U first; size_t size; U state, protect, type, rest[2]; } Info;
static const W *const F = L"C:\\view.bin", *const G = L"C:\\view2.bin";
static U buffer[PAGES * WORDS];
static uintptr_t number(const W **s) {
    uintptr_t n = 0;
    while (**s == ' ') ++*s;
    while (**s >= '0' && **s <= '9') n = n * 10 + *(*s)++ - '0';
    return n;
}
#ifndef _M_IX86
static W *digits(W *to, uintptr_t n) {
    W part[24];
    int i = 0;
    do { part[i++] = (W)('0' + (U)(n % 10)); n /= 10; } while (n);
    *to++ = ' ';
    while (i) *to++ = part[--i];
    *to = 0;
    return to;
}
#endif
// The other process reads pages that this one has never touched.
static void child(const W *s) {
    U pid = (U)number(&s);
    const U *view = (const U *)(uintptr_t)number(&s);
    H process = OpenProcess(0x38, 0, pid);
    size_t n = 0;
    CHECK(process, 2);
    U *copy = (U *)(uintptr_t)number(&s), word = 77;
    CHECK(WriteProcessMemory(process, copy + 2 * WORDS + 7, &word, 4, &n) && n == 4, 5);
    CHECK(ReadProcessMemory(process, view + 200 * WORDS - 4, buffer, 2 * PAGE, &n) && n == 2 * PAGE, 3);
    for (U i = 0; i < 2 * WORDS; ++i) CHECK(buffer[i] == 200 * WORDS - 4 + i, 4);
    ExitProcess(0);
}
// Ends without giving anything back, with a part of the view loaded.
static void victim(void) {
    H file = CreateFileW(F, 0x80000000, 7, 0, 3, 0, 0);
    const volatile U *view = MapViewOfFile(CreateFileMappingW(file, 0, 2, 0, 0, 0), 4, 0, 0, 0);
    U n;
    if (!view || view[120 * WORDS] != 120 * WORDS) ExitProcess(2);
    CloseHandle(CreateFileW(G, 0x40000000, 7, 0, 2, 0, 0));
    for (;;) n = view[0], (void)n, Sleep(10);
}
static H start(W *line) {
    static W self[300];
    static U startup[26];
    startup[0] = (U)(sizeof(void *) == 8 ? 104 : 68);
    H process[4];
    CHECK(GetModuleFileNameW(0, self, 300) && CreateProcessW(self, line, 0, 0, 0, 0, 0, 0, startup, process), 25);
    return process[0];
}
static void poke(U at, U value) {
    U n;
    H file = CreateFileW(F, 0x40000000, 7, 0, 3, 0, 0);
    CHECK(file != NONE && SetFilePointer(file, (int)at * 4, 0, 0) == at * 4, 40);
    CHECK(WriteFile(file, &value, 4, &n, 0) && CloseHandle(file), 41);
}
// The section of a large program begins at 512 in the file, at 4096 in memory.
static void as_image(void) {
    enum { DATA = 280 * PAGE };
    static U head[128] = {[0] = 0x5a4d, [15] = 0x80, [0x80 / 4] = 0x4550, [0x84 / 4] = 0x18664, [0x94 / 4] = 0x202200f0,
        [0x98 / 4] = 0x20b, [0xb0 / 4] = 0x80000000, [0xb4 / 4] = 1, [0xb8 / 4] = PAGE, [0xbc / 4] = 512,
        [0xd0 / 4] = DATA + 2 * PAGE, [0xd4 / 4] = 512, [0xdc / 4] = 3, [0x104 / 4] = 16, [0x188 / 4] = 0x7461642e,
        [0x18c / 4] = 'a', [0x190 / 4] = DATA + PAGE, [0x194 / 4] = PAGE, [0x198 / 4] = DATA, [0x19c / 4] = 512,
        [0x1ac / 4] = 0x40000040};
    U n, old;
    Info q;
    for (U i = 0; i < DATA / 4; ++i) buffer[i] = ~i;
    H file = CreateFileW(F, 0x40000000, 0, 0, 2, 0, 0);
    CHECK(WriteFile(file, head, sizeof head, &n, 0) && WriteFile(file, buffer, DATA, &n, 0) && CloseHandle(file), 80);
    file = CreateFileW(F, 0x80000000, 7, 0, 3, 0, 0);
    H section = CreateFileMappingW(file, 0, 0x11000002, 0, 0, 0);
    U *view = MapViewOfFile(section, 4, 0, 0, 0);
    CHECK(view && CloseHandle(section) && CloseHandle(file), 81);
    CHECK(VirtualQuery(view, &q, sizeof q) && q.size == DATA + 2 * PAGE && q.type == 0x1000000 && q.protect == 2, 82);
    CHECK(view[0] == 0x5a4d && !view[128] && !view[WORDS - 1], 83);
    for (U i = 0; i < DATA / 4; i += 511) CHECK(view[WORDS + i] == ~i, 84);
    CHECK(view[WORDS + DATA / 4 - 1] == ~(U)(DATA / 4 - 1) && !view[WORDS + DATA / 4], 85);
    // Writes to an image stay in this program.
    CHECK(VirtualProtect(view + 100 * WORDS, PAGE, 4, &old) && old == 2, 86);
    view[100 * WORDS] = 5;
    CHECK(view[100 * WORDS] == 5 && view[100 * WORDS + 1] == ~(U)(99 * WORDS + 1), 87);
    CHECK(UnmapViewOfFile(view) && DeleteFileW(F), 88);
}

void mainCRTStartup(void) {
    for (const W *s = GetCommandLineW(); *s; ++s) {
        if (*s == '#') child(s + 1);
        if (*s == '!') victim();
    }
    U n, old;
    Info q;
    for (U i = 0; i < PAGES * WORDS; ++i) buffer[i] = i;
    H file = CreateFileW(F, 0x40000000, 0, 0, 2, 0, 0);
    // The file ends in the middle of a page.
    CHECK(file != NONE && WriteFile(file, buffer, sizeof buffer - 100, &n, 0) && CloseHandle(file), 10);
    file = CreateFileW(F, 0x80000000, 7, 0, 3, 0, 0);
    H section = CreateFileMappingW(file, 0, 2, 0, 0, 0);
    CHECK(section, 11);
    U *view = MapViewOfFile(section, 4, 0, 0, 0);
    CHECK(view && CloseHandle(file), 12);
    CHECK(VirtualQuery(view + 5 * WORDS, &q, sizeof q) && q.allocation == (uintptr_t)view, 13);
    CHECK(q.base == (uintptr_t)(view + 5 * WORDS) && q.size == (PAGES - 5) * PAGE, 14);
    CHECK(q.state == 0x1000 && q.protect == 2 && q.type == 0x40000, 15);
    CHECK(view[0] == 0 && view[77 * WORDS + 3] == 77 * WORDS + 3, 16);
    CHECK(view[PAGES * WORDS - 26] == PAGES * WORDS - 26 && !view[PAGES * WORDS - 25] && !view[PAGES * WORDS - 1], 17);

    // The system reads from pages that the program has not touched.
    H out = CreateFileW(G, 0xc0000000, 0, 0, 2, 0, 0);
    CHECK(out != NONE && WriteFile(out, view + 100 * WORDS, 50 * PAGE, &n, 0) && n == 50 * PAGE, 20);
    for (U i = 0; i < 50 * WORDS; ++i) buffer[i] = 0;
    CHECK(!SetFilePointer(out, 0, 0, 0) && ReadFile(out, buffer, 50 * PAGE, &n, 0) && n == 50 * PAGE, 21);
    for (U i = 0; i < 50 * WORDS; ++i) CHECK(buffer[i] == 100 * WORDS + i, 22);
    CloseHandle(out);

#ifndef _M_IX86 // 32-bit programs cannot reach other processes here.
    file = CreateFileW(F, 0x80000000, 7, 0, 3, 0, 0);
    H other = CreateFileMappingW(file, 0, 8, 0, 0, 0);
    U *copy = MapViewOfFile(other, 1, 0, 2 * 65536, 0);
    CHECK(copy && CloseHandle(other) && CloseHandle(file), 24);
    static W line[80] = L"view #";
    digits(digits(digits(line + 6, GetCurrentProcessId()), (uintptr_t)view), (uintptr_t)copy);
    H process = start(line);
    CHECK(!WaitForSingleObject(process, 30000) && GetExitCodeProcess(process, &n), 26);
    CHECK(!n, 26 + n);
    CHECK(copy[2 * WORDS + 7] == 77 && copy[2 * WORDS + 8] == 34 * WORDS + 8 && view[34 * WORDS + 7] == 34 * WORDS + 7, 32);
    CHECK(UnmapViewOfFile(copy), 33);
#endif

    // What another handle writes appears, also on pages that were loaded.
    poke(77 * WORDS + 3, 111);
    poke(250 * WORDS + 3, 222);
    CHECK(view[77 * WORDS + 3] == 111 && view[250 * WORDS + 3] == 222 && view[77 * WORDS + 4] == 77 * WORDS + 4, 42);

    // Untouched pages of the view go to another place of the same file.
    file = CreateFileW(F, 0x40000000, 7, 0, 3, 0, 0);
    CHECK(WriteFile(file, view + 160 * WORDS, 20 * PAGE, &n, 0) && n == 20 * PAGE && CloseHandle(file), 43);
    for (U i = 0; i < 20 * WORDS; ++i) CHECK(view[i] == 160 * WORDS + i, 44);

    // Nobody shortens the file under the view.
    file = CreateFileW(F, 0x40000000, 7, 0, 3, 0, 0);
    CHECK(file != NONE && SetFilePointer(file, PAGE, 0, 0) == PAGE && !SetEndOfFile(file) && GetLastError() == 1224, 45);
    CloseHandle(file);
    CHECK(CreateFileW(F, 0x40000000, 7, 0, 2, 0, 0) == NONE && GetLastError() == 1224, 46);
    CHECK(view[299 * WORDS] == 299 * WORDS, 47);

    // Writes to a private view reach neither the file nor other views.
    file = CreateFileW(F, 0x80000000, 7, 0, 3, 0, 0);
    H copies = CreateFileMappingW(file, 0, 8, 0, 0, 0);
    U *mine = MapViewOfFile(copies, 1, 0, 3 * 65536, 10000);
    CHECK(mine && CloseHandle(file) && CloseHandle(copies), 50);
    CHECK(VirtualQuery(mine, &q, sizeof q) && q.size == 3 * PAGE && q.protect == 8, 51);
    mine[5] = 9;
    CHECK(mine[5] == 9 && mine[6] == 48 * WORDS + 6 && view[48 * WORDS + 5] == 48 * WORDS + 5, 52);
    CHECK(UnmapViewOfFile(mine), 53);

    // Protection of pages that are not loaded.
    CHECK(VirtualProtect(view + 260 * WORDS, 2 * PAGE, 1, &old) && old == 2, 60);
    CHECK(VirtualQuery(view + 260 * WORDS, &q, sizeof q) && q.protect == 1 && q.size == 2 * PAGE, 61);
    CHECK(VirtualQuery(view + 262 * WORDS, &q, sizeof q) && q.protect == 2 && q.size == 38 * PAGE, 62);
    CHECK(VirtualProtect(view + 260 * WORDS, 2 * PAGE, 2, &old) && old == 1 && view[261 * WORDS] == 261 * WORDS, 63);
    CHECK(!VirtualProtect(view + 270 * WORDS, PAGE, 4, &old), 64);

    // A section without views still holds the file. Many short views.
    CHECK(UnmapViewOfFile(view) && !UnmapViewOfFile(view), 70);
    for (U i = 0; i < 200; ++i) {
        view = MapViewOfFile(section, 4, 0, 0, 0);
        CHECK(view && view[(i + 90) * WORDS] == (i + 90) * WORDS && UnmapViewOfFile(view), 71);
    }
    CHECK(CloseHandle(section), 72);
    file = CreateFileW(F, 0x40000000, 7, 0, 3, 0, 0);
    CHECK(SetFilePointer(file, PAGE, 0, 0) == PAGE && SetEndOfFile(file) && CloseHandle(file), 73);

    // The end of a process releases the file, however it ends.
    DeleteFileW(G);
    file = CreateFileW(F, 0x40000000, 7, 0, 2, 0, 0);
    for (U i = 0; i < PAGES * WORDS; ++i) buffer[i] = i;
    CHECK(WriteFile(file, buffer, sizeof buffer, &n, 0) && CloseHandle(file), 90);
    W last[8] = L"view !";
    H dead = start(last), seen = NONE;
    for (U i = 0; i < 1500 && seen == NONE; ++i) {
        CHECK(WaitForSingleObject(dead, 20), 91);
        seen = CreateFileW(G, 0x80000000, 7, 0, 3, 0, 0);
    }
    CHECK(seen != NONE && CloseHandle(seen), 92);
    CHECK(CreateFileW(F, 0x40000000, 7, 0, 2, 0, 0) == NONE && GetLastError() == 1224, 93);
    CHECK(TerminateProcess(dead, 5) && !WaitForSingleObject(dead, 10000) && CloseHandle(dead), 94);

    // A view keeps the content of a file that another one replaces.
    file = CreateFileW(F, 0x80000000, 7, 0, 3, 0, 0);
    section = CreateFileMappingW(file, 0, 2, 0, 0, 0);
    view = MapViewOfFile(section, 4, 0, 0, 0);
    CHECK(view && view[0] == 0 && CloseHandle(section) && CloseHandle(file), 95);
    for (U i = 0; i < PAGES * WORDS; ++i) buffer[i] = 7;
    file = CreateFileW(G, 0x40000000, 0, 0, 2, 0, 0);
    CHECK(WriteFile(file, buffer, sizeof buffer, &n, 0) && CloseHandle(file), 96);
    n = (U)MoveFileExW(G, F, 1); // Windows refuses this, a system may allow it.
    for (U i = 1; i < PAGES; ++i) CHECK(view[i * WORDS] == i * WORDS, 97);
    CHECK(UnmapViewOfFile(view), 98);
    file = CreateFileW(F, 0x40000000, 7, 0, 2, 0, 0);
    CHECK(file != NONE && CloseHandle(file) && DeleteFileW(F) && (n || DeleteFileW(G)), 74);
    as_image();
    ExitProcess(0);
}
