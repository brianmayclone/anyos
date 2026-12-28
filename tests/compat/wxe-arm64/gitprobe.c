// SPDX-License-Identifier: MIT
// Git for Windows ARM64 inside a disposable guest. All commands are builtins.
// No shell, pager, installed templates, external editor or existing checkout.
#include <stdint.h>
#include <stddef.h>

typedef void *H;
typedef uint32_t U32;
typedef uint16_t W;
typedef struct {
    U32 size;
    void *reserved, *desktop, *title;
    U32 x, y, width, height, columns, rows, fill, flags;
    W show, reserved_size;
    void *reserved_bytes;
    H in, out, err;
} Startup;
typedef struct { H process, thread; U32 pid, tid; } Child;
_Static_assert(sizeof(Startup) == 104 && sizeof(Child) == 24, "Win64 ABI");

#define API __declspec(dllimport)
API int CreateDirectoryW(const W *, void *);
API int SetEnvironmentVariableW(const W *, const W *);
API int CreateProcessW(const W *, W *, void *, void *, int, U32, void *, const W *, Startup *, Child *);
API U32 WaitForSingleObject(H, U32);
API int GetExitCodeProcess(H, U32 *);
API int TerminateProcess(H, U32);
API H GetStdHandle(U32);
API H CreateFileW(const W *, U32, U32, void *, U32, U32, H);
API int WriteFile(H, const void *, U32, U32 *, void *);
API int ReadFile(H, void *, U32, U32 *, void *);
API int DeleteFileW(const W *);
API int CloseHandle(H);
API __declspec(noreturn) void ExitProcess(U32);

#define ROOT L"C:\\test\\"
#define REPO ROOT L"repo"
#define FILE_PATH REPO L"\\data.bin"
static const unsigned char data[] = {0, 0x7f, 0x80, 0xff, '\r', '\n', 26, 0, 'W', 'X', 'E', '\n'};

static void print(const char *text, U32 size) {
    U32 count;
    WriteFile(GetStdHandle((U32)-11), text, size, &count, NULL);
}

static void create(const W *path, const void *bytes, U32 size, U32 failure) {
    H f = CreateFileW(path, 0x40000000, 0, NULL, 1, 0x80, NULL); // CREATE_NEW
    if (f == (H)-1) ExitProcess(failure);
    U32 count = 0;
    int ok = !size || WriteFile(f, bytes, size, &count, NULL);
    if (!CloseHandle(f) || !ok || count != size) ExitProcess(failure + 1);
}

static U32 read_back(const W *path, unsigned char *buf, U32 size, U32 failure) {
    H f = CreateFileW(path, 0x80000000, 0, NULL, 3, 0x80, NULL);
    if (f == (H)-1) ExitProcess(failure);
    U32 count = 0;
    int ok = ReadFile(f, buf, size, &count, NULL);
    if (!CloseHandle(f) || !ok) ExitProcess(failure + 1);
    return count;
}

// Keep Git's stdout and stderr attached to the terminal. The child inherits
// the guest's complete environment, including the overrides below.
static void git(W *command, U32 base) {
    static Startup si = {.size = sizeof(si)};
    Child c;
    if (!CreateProcessW(ROOT L"git.exe", command, NULL, NULL, 0, 0, NULL, REPO, &si, &c))
        ExitProcess(base);
    if (WaitForSingleObject(c.process, 30000)) {
        TerminateProcess(c.process, 124);
        ExitProcess(base + 1);
    }
    U32 code;
    if (!GetExitCodeProcess(c.process, &code) || !CloseHandle(c.thread) ||
        !CloseHandle(c.process)) ExitProcess(base + 2);
    if (code) {
        char msg[] = "git exit 0x00000000\n";
        for (U32 i = 0; i < 8; ++i)
            msg[11+i] = "0123456789abcdef"[(code >> (28 - i * 4)) & 15];
        print(msg, sizeof(msg) - 1);
        ExitProcess(base + 3);
    }
}

#define RUN(base, args) do { \
    static W line[] = L"git.exe --no-pager " L##args; \
    print("git " args "\n", sizeof("git " args "\n") - 1); \
    git(line, base); \
} while (0)

void mainCRTStartup(void) {
    // Refuse to overwrite any existing repository, templates or config.
    if (!CreateDirectoryW(REPO, NULL)) ExitProcess(50);
    if (!CreateDirectoryW(ROOT L"emptytemplates", NULL)) ExitProcess(51);
    create(ROOT L"emptyconfig", NULL, 0, 52);
    if (!SetEnvironmentVariableW(L"GIT_CONFIG_NOSYSTEM", L"1")) ExitProcess(54);
    if (!SetEnvironmentVariableW(L"GIT_CONFIG_GLOBAL", L"C:/test/emptyconfig")) ExitProcess(55);
    if (!SetEnvironmentVariableW(L"HOME", L"C:/test")) ExitProcess(56);
    if (!SetEnvironmentVariableW(L"GIT_TEMPLATE_DIR", L"C:/test/emptytemplates")) ExitProcess(57);

    RUN(60, "init -q -b main");
    create(FILE_PATH, data, sizeof(data), 64);
    RUN(70, "add -- data.bin");
    RUN(80, "-c maintenance.auto=false -c user.name=Tester -c user.email=test@example.invalid commit -m smoke");
    RUN(90, "log -1 --format=%s --output=message.txt");
    unsigned char buf[32];
    U32 n = read_back(REPO L"\\message.txt", buf, sizeof(buf), 94);
    if (!((n == 6 && buf[5] == '\n') || (n == 7 && buf[5] == '\r' && buf[6] == '\n')))
        ExitProcess(96);
    for (U32 i = 0; i < 5; ++i)
        if (buf[i] != "smoke"[i]) ExitProcess(97);

    // Check an actual blob roundtrip from HEAD, not the original worktree.
    if (!DeleteFileW(FILE_PATH)) ExitProcess(98);
    RUN(100, "checkout HEAD -- data.bin");
    n = read_back(FILE_PATH, buf, sizeof(buf), 104);
    if (n != sizeof(data)) ExitProcess(106);
    for (U32 i = 0; i < n; ++i)
        if (buf[i] != data[i]) ExitProcess(107);
    ExitProcess(42);
}
