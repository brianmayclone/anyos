// SPDX-License-Identifier: MIT
// `aos COMMAND ARGUMENTS...` runs a program of anyOS for the user who is signed
// in, `aos` alone its shell. The kernel does all of it, see
// kernel/src/syscall/handlers/commands.rs. This one passes Ctrl+C on and waits.
#include <stdint.h>
#define API __declspec(dllimport)
API uintptr_t LoadLibraryA(const char *);
API void *GetProcAddress(uintptr_t, const char *);
API const uint16_t *GetCommandLineW(void);
API int WideCharToMultiByte(unsigned, unsigned, const uint16_t *, int, char *, int, const char *, int *);
API uintptr_t GetStdHandle(unsigned);
API int WriteFile(uintptr_t, const char *, unsigned, unsigned *, void *);
API void Sleep(unsigned);
API __declspec(noreturn) void ExitProcess(unsigned);

enum {
    SERVICE = 0x0340, START = 0, SIGNAL = 1, GO_ON = 2, ENDED = 3,
    EPERM = 1, ENOENT = 2, EAGAIN = 11, EACCES = 13, EBUSY = 16, EINVAL = 22,
    SIGINT = 2, ROOM = 16 * 1024,
};

static int64_t call(uint64_t op, uint64_t a, uint64_t b) {
    register uint64_t r10 __asm__("r10") = op;
    register uint64_t r8 __asm__("r8") = b;
    int64_t result = SERVICE;
    __asm__ volatile ("syscall" : "+a"(result), "+r"(r10), "+d"(a), "+r"(r8)
                      :: "rcx", "r9", "r11", "memory", "cc");
    return result;
}

static void tell(int stream, const char *text) {
    unsigned length = 0, written;
    while (text[length]) ++length;
    WriteFile(GetStdHandle(stream), text, length, &written, 0);
}

static __declspec(noreturn) void fail(const char *text, unsigned code) {
    tell(-12, text);
    ExitProcess(code);
}

static int is_help(const char *word) {
    static const char help[] = "--help";
    unsigned i = 0;
    while (i < sizeof help - 1 && word[i] == help[i]) ++i;
    return word[i] == help[i];
}

static volatile long interrupts;
static volatile int running;

// Windows calls this in a thread of its own, but the command belongs to the
// first one. While the user is still being asked, the key ends this process.
static int on_event(unsigned event) {
    if (event > 1 || !running)
        return 0;
    __atomic_add_fetch(&interrupts, 1, __ATOMIC_SEQ_CST);
    return 1;
}

void mainCRTStartup(void) {
    uint16_t **(*split)(const uint16_t *, int *) =
        GetProcAddress(LoadLibraryA("C:\\Windows\\System32\\shell32.dll"), "CommandLineToArgvW");
    int (*handle)(int (*)(unsigned), int) = GetProcAddress(LoadLibraryA("kernel32.dll"), "SetConsoleCtrlHandler");
    int count = 0;
    uint16_t **wide = split ? split(GetCommandLineW(), &count) : 0;
    if (!wide || !handle)
        fail("aos: Windows is not complete\n", 126);
    // The arguments one after the other, each with its zero
    static char words[ROOM];
    int used = 0;
    for (int i = 1; i < count; ++i) {
        int n = used < ROOM ? WideCharToMultiByte(65001, 0, wide[i], -1, words + used, ROOM - used, 0, 0) : 0;
        if (n <= 0)
            fail("aos: the arguments are too long\n", 126);
        used += n;
    }
    if (count == 2 && is_help(words)) {
        tell(-11,
#include "../../aos/help.inc"
        );
        ExitProcess(0);
    }
    handle(on_event, 1);

    int64_t command;
    int told = 0;
    while ((command = call(told ? GO_ON : START, (uint64_t)words, used)) == -EAGAIN) {
        if (!told)
            tell(-12, "aos: waiting for your answer on the desktop\n");
        told = 1;
        Sleep(100);
    }
    switch (command) {
    case -EACCES: fail("aos: not allowed. The answer on the desktop was no, or this program may not use anyOS commands.\n", 126);
    case -EPERM: fail("aos: sudo runs only programs of the system that nobody else can change\n", 126);
    case -EBUSY: fail("aos: too many wrong passwords, try again later\n", 126);
    case -ENOENT: fail("aos: command not found\n", 127);
    case -EINVAL: fail("aos: the arguments are not valid\n", 126);
    }
    if (command <= 0)
        fail("aos: the command could not be started\n", 126);

    running = 1;
    int64_t state;
    while ((state = call(ENDED, command, 0)) == 0) {
        if (__atomic_exchange_n(&interrupts, 0, __ATOMIC_SEQ_CST))
            call(SIGNAL, command, SIGINT);
        Sleep(5);
    }
    if (state < 0)
        fail("aos: the command is gone\n", 126);
    ExitProcess((unsigned)state);
}
