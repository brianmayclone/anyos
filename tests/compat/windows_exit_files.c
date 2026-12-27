// SPDX-License-Identifier: MIT
// Programs that end with many open files while others use the disk. The copies
// of this program leave files with FILE_FLAG_DELETE_ON_CLOSE and an open view
// behind, and threads of the first one write all the time. They end in turn in
// the usual way, with two threads at once, by themselves with TerminateProcess,
// from outside and with a crash. The exit code names the failed check. If the
// end of a program blocks the file system, nothing ends any more.
typedef unsigned U;
typedef unsigned short W;
typedef void *H;
#define API __declspec(dllimport)
API H CreateFileW(const W *, U, U, void *, U, U, H);
API int WriteFile(H, const void *, U, U *, void *);
API int CloseHandle(H);
API int DeleteFileW(const W *);
API U GetFileAttributesW(const W *);
API H CreateFileMappingW(H, void *, U, U, U, const W *);
API void *MapViewOfFile(H, U, U, U, unsigned long long);
API W *GetCommandLineW(void);
API U GetModuleFileNameW(H, W *, U);
API int CreateProcessW(const W *, W *, void *, void *, int, U, void *, const W *, void *, void *);
API H CreateThread(void *, unsigned long long, U (*)(void *), void *, U, U *);
API U WaitForSingleObject(H, U);
API int GetExitCodeProcess(H, U *);
API int TerminateProcess(H, U);
API void Sleep(U);
API _Noreturn void ExitThread(U);
API _Noreturn void ExitProcess(U);
#define BAD ((H)-1)
#define CHECK(n, what) do { if (!(what)) ExitProcess(n); } while (0)
enum { READ = 0x80000000u, WRITE = 0x40000000, DOOMED = 0x04000000, ALWAYS = 2, FILES = 24, COPIES = 4, ROUNDS = 15, WRITERS = 3 };
enum { USUAL, TWO, SELF, KILLED, CRASH, WAYS };

static char data[32768];
static volatile long stop;

// C:\Users\Public\exit-XY.tmp
static void name(W *out, U x, U y) {
    static const W base[] = L"C:\\Users\\Public\\exit-AA.tmp";
    U i = 0;
    for (; base[i]; ++i) out[i] = base[i];
    out[i] = 0;
    out[21] = (W)('A' + x);
    out[22] = (W)('A' + y);
}

static U writer(void *arg) {
    W path[40];
    U done;
    name(path, 20 + (U)(unsigned long long)arg, 0);
    while (!stop) {
        H file = CreateFileW(path, WRITE, 0, 0, ALWAYS, 0, 0);
        if (file == BAD) return 1;
        for (U i = 0; i < 8; ++i)
            if (!WriteFile(file, data, sizeof data, &done, 0) || done != sizeof data) return 2;
        CloseHandle(file);
        if (!DeleteFileW(path)) return 3;
    }
    return 0;
}

static volatile long go;

static U second(void *arg) {
    (void)arg;
    while (!go) {}
    ExitThread(7);
}

static _Noreturn void copy(U number, U way) {
    W path[40];
    U done;
    for (U i = 0; i < FILES; ++i) {
        name(path, number, i);
        H file = CreateFileW(path, READ | WRITE, 7, 0, ALWAYS, DOOMED, 0);
        CHECK(1, file != BAD && WriteFile(file, data, sizeof data, &done, 0));
        if (i % 4 == 0) {
            H section = CreateFileMappingW(file, 0, 4, 0, 0, 0);
            char *view = section ? MapViewOfFile(section, 2, 0, 0, 0) : 0;
            CHECK(2, view);
            view[number] = 1;
        }
    }
    switch (way) {
    case TWO:
        CHECK(3, CreateThread(0, 0, second, 0, 0, 0));
        Sleep(20);
        go = 1;
        ExitThread(7);
    case SELF: TerminateProcess((H)-1, 7); break;
    case KILLED: Sleep(~0u); break;
    case CRASH: *(volatile int *)16 = 1; break;
    }
    ExitProcess(7);
}

void mainCRTStartup(void) {
    W *line = GetCommandLineW(), self[260], path[40];
    U n = 0, code;
    while (line[n]) ++n;
    if (n > 2 && line[n - 1] == '#') copy(line[n - 2] - 'a', line[n - 3] - '0');
    H writers[WRITERS];
    for (U i = 0; i < WRITERS; ++i) CHECK(10, writers[i] = CreateThread(0, 0, writer, (void *)(unsigned long long)i, 0, 0));
    CHECK(11, GetModuleFileNameW(0, self, 260));
    for (U round = 0; round < ROUNDS; ++round) {
        H running[COPIES];
        const U way = round % WAYS;
        for (U i = 0; i < COPIES; ++i) {
            W command[] = L"x 0a#";
            unsigned long long startup[13] = {104};
            struct { H process, thread; U pid, tid; } child;
            command[2] = (W)('0' + way);
            command[3] = (W)('a' + i);
            CHECK(12, CreateProcessW(self, command, 0, 0, 0, 0, 0, 0, startup, &child));
            CloseHandle(child.thread);
            running[i] = child.process;
        }
        if (way == KILLED)
            for (U i = 0; i < COPIES; ++i) {
                U tries = 0;
                name(path, i, FILES - 1);
                while (GetFileAttributesW(path) == ~0u && ++tries < 3000) Sleep(10);
                CHECK(17, TerminateProcess(running[i], 7));
            }
        for (U i = 0; i < COPIES; ++i) {
            CHECK(13, WaitForSingleObject(running[i], 30000) == 0); // the disk stands still
            CHECK(14, GetExitCodeProcess(running[i], &code));
            CHECK((way + 1) << 16 | (code & 0xffff), code == (way == CRASH ? 0xc0000005u : 7));
            CloseHandle(running[i]);
        }
        // Whoever waited for a program finds its files closed. After a crash
        // or an end from outside that takes a moment.
        for (U i = 0; i < COPIES; ++i)
            for (U k = 0; k < FILES; ++k) {
                name(path, i, k);
                for (U tries = 0; way >= KILLED && tries < 1000 && GetFileAttributesW(path) != ~0u; ++tries) Sleep(10);
                CHECK(20 + way, GetFileAttributesW(path) == ~0u);
            }
    }
    stop = 1;
    for (U i = 0; i < WRITERS; ++i) CHECK(16, WaitForSingleObject(writers[i], 30000) == 0);
    ExitProcess(0);
}
