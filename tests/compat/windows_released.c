// SPDX-License-Identifier: MIT
// Memory that a program gives back while its other threads run. The system may
// collect such releases, but the program must not notice: the addresses are
// free at once, new memory is empty, and nothing gets lost.
typedef unsigned U;
typedef unsigned long long H;
typedef struct { void *base, *allocation; U initial, pad; H size; U state, protection, kind, tail; } Info;
typedef struct { U bytes, faults; H peak, now, rest[6]; } Memory;
#define API __declspec(dllimport)
API __attribute__((noreturn)) void ExitProcess(U);
API void *VirtualAlloc(void *, H, U, U);
API int VirtualFree(void *, H, U);
API H VirtualQuery(const void *, Info *, H);
API void *CreateThread(void *, H, U (*)(void *), void *, U, U *);
API U WaitForSingleObject(void *, U);
API U WaitForMultipleObjects(U, void *const *, int, U);
API void *GetCurrentProcess(void);
API int K32GetProcessMemoryInfo(void *, Memory *, U);
API void *GetStdHandle(U);
API int WriteFile(void *, const void *, U, U *, void *);
API H GetTickCount64(void);
enum { COMMIT = 0x1000, RESERVE = 0x2000, RELEASE = 0x8000, FREE = 0x10000, BLOCK = 65536, PAGE = 4096, THREADS = 4, ROUNDS = 3000 };
static volatile int stop;

static void say(const char *text) {
    U n = 0;
    while (text[n]) n++;
    WriteFile(GetStdHandle((U)-11), text, n, &n, 0);
}
static void number(const char *name, H value) {
    char text[24];
    U at = sizeof text;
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
static H resident(void) {
    Memory memory = {.bytes = sizeof memory};
    check(K32GetProcessMemoryInfo(GetCurrentProcess(), &memory, sizeof memory), "memory of the process");
    return memory.now;
}
static char *block(void *at, H size) { return VirtualAlloc(at, size, RESERVE | COMMIT, 4); }
static void fill(char *at, H size, H mark) {
    for (H i = 0; i < size; i += PAGE) {
        check(*(volatile H *)(at + i) == 0, "new memory is empty");
        *(volatile H *)(at + i) = mark + i;
    }
}
static void same(char *at, H size, H mark) {
    for (H i = 0; i < size; i += PAGE) check(*(volatile H *)(at + i) == mark + i, "memory keeps its content");
}
static U spin(void *page) {
    while (!stop) (void)*(volatile char *)page;
    return 0;
}
// Every thread takes and gives back blocks. Two of them never share a frame.
static U work(void *name) {
    char *kept[8] = {0};
    H marks[8] = {0}, sizes[8] = {0};
    for (U round = 0; round < ROUNDS; round++) {
        U i = (round * 5 + round / 7) % 8;
        if (kept[i]) {
            same(kept[i], sizes[i], marks[i]);
            check(VirtualFree(kept[i], 0, RELEASE), "release");
        }
        sizes[i] = (H)PAGE << round % 6;
        marks[i] = (H)name << 48 | (H)round << 24;
        kept[i] = block(0, sizes[i]);
        check(kept[i] != 0, "allocate");
        fill(kept[i], sizes[i], marks[i]);
    }
    for (U i = 0; i < 8; i++) {
        if (kept[i]) same(kept[i], sizes[i], marks[i]), check(VirtualFree(kept[i], 0, RELEASE), "last release");
    }
    return 0;
}

int mainCRTStartup(void) {
    char *page = block(0, PAGE);
    void *threads[THREADS];
    for (U i = 0; i < 3; i++) check((threads[i] = CreateThread(0, 0, spin, page, 0, 0)) != 0, "thread");

    // The addresses can be used again at once, all of them and in one piece.
    for (U round = 0; round < 200; round++) {
        char *at = block(0, BLOCK), *next = block(at + BLOCK, BLOCK);
        check(at != 0, "first block");
        fill(at, BLOCK, round);
        if (next) fill(next, BLOCK, round);
        check(VirtualFree(at, 0, RELEASE), "release a block");
        check(!VirtualFree(at, 0, RELEASE), "release it twice");
        check(!VirtualAlloc(at, PAGE, COMMIT, 4), "commit what is not reserved");
        if (round % 3 == 0) {
            Info info = {0};
            check(VirtualQuery(at, &info, sizeof info) == sizeof info && info.state == FREE && info.base == at, "it is free");
            check(info.size >= BLOCK, "all of it is free");
        }
        if (next) check(VirtualFree(next, 0, RELEASE), "release its neighbour");
        char *again = block(at, next ? 2 * BLOCK : BLOCK);
        check(again == at, "the same addresses again");
        fill(again, next ? 2 * BLOCK : BLOCK, ~(H)round);
        check(VirtualFree(again, 0, RELEASE), "release both");
    }
    // Nothing piles up.
    H before = resident(), most = 0, start = GetTickCount64();
    for (U round = 0; round < 4000; round++) {
        char *at = block(0, BLOCK);
        check(at != 0, "many blocks");
        for (U i = 0; i < BLOCK; i += PAGE) at[i] = 1;
        check(VirtualFree(at, 0, RELEASE), "many releases");
        H now = round % 100 ? 0 : resident();
        if (now > most) most = now;
    }
    number("4000 blocks ms ", GetTickCount64() - start);
    check(most <= before + (1 << 20), "memory that was given back does not count");
    stop = 1;
    for (U i = 0; i < 3; i++) WaitForSingleObject(threads[i], 0xffffffff);

    for (H i = 0; i < THREADS; i++) check((threads[i] = CreateThread(0, 0, work, (void *)(i + 1), 0, 0)) != 0, "worker");
    WaitForMultipleObjects(THREADS, threads, 1, 0xffffffff);
    say("released memory passed\n");
    ExitProcess(0);
}
