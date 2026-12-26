// SPDX-License-Identifier: MIT
// Large parts of a library stay in its file until somebody needs them. The
// program must not notice: protection, addresses, changes of the code, and an
// overwritten file.
#include "windows_late_library.h"
typedef unsigned long long u64;
typedef struct {
    u64 base, allocation;
    unsigned initial, partition;
    u64 size;
    unsigned state, protection, type, pad;
} Region;
typedef struct {
    unsigned bytes, faults;
    u64 peak, now, rest[6];
} Memory;
#define IMPORT __declspec(dllimport)
IMPORT __attribute__((noreturn)) void ExitProcess(unsigned);
IMPORT void *LoadLibraryA(const char *);
IMPORT void *GetProcAddress(void *, const char *);
IMPORT u64 VirtualQuery(const void *, Region *, u64);
IMPORT int VirtualProtect(void *, u64, unsigned, unsigned *);
IMPORT int ReadProcessMemory(void *, const void *, void *, u64, u64 *);
IMPORT int WriteProcessMemory(void *, void *, const void *, u64, u64 *);
IMPORT void *GetCurrentProcess(void);
IMPORT int K32GetProcessMemoryInfo(void *, Memory *, unsigned);
IMPORT int CopyFileA(const char *, const char *, int);
IMPORT int DeleteFileA(const char *);
IMPORT void *CreateFileA(const char *, unsigned, unsigned, void *, unsigned, unsigned, void *);
IMPORT int WriteFile(void *, const void *, unsigned, unsigned *, void *);
IMPORT unsigned GetFileSize(void *, unsigned *);
IMPORT int CloseHandle(void *);
IMPORT void *GetStdHandle(unsigned);
IMPORT u64 GetTickCount64(void);

static void say(const char *text) {
    unsigned n = 0;
    while (text[n]) n++;
    WriteFile(GetStdHandle(-11), text, n, &n, 0);
}
static void number(const char *name, u64 value) {
    char text[24];
    unsigned at = sizeof text;
    text[--at] = 0;
    text[--at] = '\n';
    do text[--at] = '0' + value % 10; while (value /= 10);
    say(name);
    say(text + at);
}
static void check(int ok, const char *what) {
    if (ok) return;
    say("FAILED: ");
    say(what);
    say("\n");
    ExitProcess(1);
}
static u64 pages(void) {
    Memory memory = {.bytes = sizeof memory};
    K32GetProcessMemoryInfo(GetCurrentProcess(), &memory, sizeof memory);
    return memory.now / PAGE;
}
static u64 address(const unsigned char *at) {
    u64 value = 0;
    for (int i = 7; i >= 0; i--) value = value << 8 | at[i];
    return value;
}
// Everything in block `i` of the code.
static int right(unsigned char *blocks, u64 marker, unsigned i) {
    unsigned char *block = blocks + i * 2 * PAGE;
    int (*function)(void) = (int (*)(void))(block + PAGE + 16);
    return block[0] == 0xcc && address(block + PAGE - 3) == marker && address(block + PAGE + 32) == marker
        && function() == (int)i && block[2 * PAGE - 1] == 0xcc;
}
static unsigned char filler[65536];

int mainCRTStartup(void) {
    u64 before = pages(), start = GetTickCount64();
    void *library = LoadLibraryA("late.dll");
    check(library != 0, "load");
    number("load ms ", GetTickCount64() - start);
    int (*answer)(void) = GetProcAddress(library, "answer");
    unsigned char *blocks = GetProcAddress(library, "blocks");
    u64 marker = (u64)GetProcAddress(library, "marker");
    const unsigned *numbers = GetProcAddress(library, "numbers");
    check(answer && blocks && marker && numbers && answer() == 42, "exports and start");
    u64 loaded = pages() - before;
    number("pages after load ", loaded);
    check(loaded < BLOCKS, "only a part is loaded");

    Region region = {0};
    check(VirtualQuery(blocks + 64 * PAGE, &region, sizeof region) == sizeof region, "query");
    check(region.protection == 0x20 && region.state == 0x1000 && region.type == 0x1000000, "code that nobody has used");
    check(region.base == (u64)blocks + 64 * PAGE && region.size >= (2 * BLOCKS - 64) * PAGE, "all of it at once");
    check(VirtualQuery(numbers + NUMBERS / 2, &region, sizeof region) && region.protection == 2, "constant data");
    check(right(blocks, marker, 0) && right(blocks, marker, BLOCKS - 1), "first and last code");
    check(numbers[0] == 7 && numbers[NUMBERS / 2] == 0 && numbers[NUMBERS - 1] == 9, "constants");

    u64 word = 0, count = 0;
    check(ReadProcessMemory(GetCurrentProcess(), blocks + 81 * PAGE - 3, &word, 8, &count) && word == marker, "read by a debugger");

    // Change one function, as programs do that watch others.
    unsigned old = 0, unused;
    unsigned char *function = blocks + 101 * PAGE + 16;
    check(VirtualProtect(function, 5, 0x40, &old) && old == 0x20, "make code writable");
    function[1] = 0x77;
    check(VirtualProtect(function, 5, old, &unused), "make it code again");
    check(((int (*)(void))function)() == 0x77, "changed code runs");
    check(right(blocks, marker, 49) && right(blocks, marker, 51), "its neighbours are the same");
    unsigned char five = 0x55;
    check(WriteProcessMemory(GetCurrentProcess(), blocks + 111 * PAGE + 17, &five, 1, &count), "change code from outside");
    check(((int (*)(void))(blocks + 111 * PAGE + 16))() == 0x55, "that runs as well");

    // A second library whose file somebody replaces while it runs.
    check(CopyFileA("late.dll", "late2.dll", 0), "copy");
    void *second = LoadLibraryA("late2.dll");
    check(second && second != library, "load the copy");
    blocks = GetProcAddress(second, "blocks");
    marker = (u64)GetProcAddress(second, "marker");
    check(right(blocks, marker, 3), "code of the copy");
    void *file = CreateFileA("late2.dll", 0x40000000, 7, 0, 3, 0, 0);
    if (file != (void *)-1) {
        unsigned rest = GetFileSize(file, 0), n;
        for (unsigned i = 0; i < sizeof filler; i++) filler[i] = 0x11;
        while (rest && WriteFile(file, filler, rest < sizeof filler ? rest : sizeof filler, &n, 0) && n) rest -= n;
        CloseHandle(file);
        check(rest == 0, "overwrite the file");
        say("overwritten\n");
    }
    for (unsigned i = 0; i < BLOCKS; i++) check(right(blocks, marker, i), "code after the file has changed");
    DeleteFileA("late2.dll");

    // The same library with a header of the .NET runtime in its first page of code.
    loaded = pages();
    void *managed = LoadLibraryA("latenet.dll");
    check(managed != 0, "load compiled .NET code");
    loaded = pages() - loaded;
    number("pages of compiled .NET code ", loaded);
    check(loaded < BLOCKS, "only a part of it is loaded");
    blocks = GetProcAddress(managed, "blocks");
    marker = (u64)GetProcAddress(managed, "marker");
    check(((unsigned char *)marker)[0x410] == 0xcc, "page of the header");
    check(VirtualQuery((void *)marker, &region, sizeof region) && region.protection == 0x20
              && region.size >= (2 * BLOCKS + 1) * PAGE, "loaded page and the rest are one range");
    for (unsigned i = 0; i < BLOCKS; i++) check(right(blocks, marker, i), "compiled .NET code");

    blocks = GetProcAddress(library, "blocks");
    marker = (u64)GetProcAddress(library, "marker");
    for (unsigned i = 0; i < BLOCKS; i++) {
        if (i != 50 && i != 55) check(right(blocks, marker, i), "all of the code");
    }
    number("pages in the end ", pages() - before);
    say("late library passed\n");
    ExitProcess(0);
}
