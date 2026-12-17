// SPDX-License-Identifier: MIT
// Start a worker through an intermediate parent. The controller creates
// the gate file only after observing that parent's real exit status.
#include <stddef.h>
#include <stdint.h>
#define IMPORT __declspec(dllimport)
typedef uint16_t Unit;
typedef uintptr_t Handle;
typedef struct { Handle process, thread; unsigned pid, tid; } Child;

IMPORT int CreateProcessW(const Unit *, Unit *, void *, void *, int, unsigned, void *, const Unit *,
                          const void *, Child *);
IMPORT Handle CreateFileW(const Unit *, unsigned, unsigned, void *, unsigned, unsigned, Handle);
IMPORT int CloseHandle(Handle);
IMPORT int WriteFile(Handle, const void *, unsigned, unsigned *, void *);
IMPORT int ReadFile(Handle, void *, unsigned, unsigned *, void *);
IMPORT int DeleteFileW(const Unit *);
IMPORT int GetExitCodeProcess(Handle, unsigned *);
IMPORT unsigned WaitForSingleObject(Handle, unsigned);
IMPORT unsigned GetCurrentProcessId(void);
IMPORT unsigned GetCurrentDirectoryW(unsigned, Unit *);
IMPORT int SetCurrentDirectoryW(const Unit *);
IMPORT const Unit *_get_wide_winmain_command_line(void);
IMPORT void Sleep(unsigned);
IMPORT __declspec(noreturn) void ExitProcess(unsigned);

static Unit name[] = L"wxe-00000000.tmp";
static const Unit workdir[] = L"C:\\Windows\\Temp";
static int create_marker(Unit kind) {
    name[3] = kind;
    Handle file = CreateFileW(name, 0x40000000, 0, NULL, 1, 0x80, 0);
    if (file == UINTPTR_MAX) return 0;
    unsigned n;
    int ok = WriteFile(file, &kind, 2, &n, NULL) && n == 2;
    return CloseHandle(file) && ok;
}
static int wait_marker(Unit kind) {
    name[3] = kind;
    for (unsigned i = 0; i < 500; ++i) {
        Handle file = CreateFileW(name, 0x80000000, 1, NULL, 3, 0x80, 0);
        if (file != UINTPTR_MAX) {
            unsigned n;
            Unit data;
            int ok = ReadFile(file, &data, 2, &n, NULL) && n == 2 && data == kind;
            if (!CloseHandle(file)) return 0;
            if (ok) return 1;
        }
        Sleep(10);
    }
    return 0;
}
static int launch(Unit mode, Child *child) {
    static Unit line[] = L"\"/system/bin/lifetime.exe\" p00000000";
    Unit *tail = line + sizeof(line) / sizeof(*line) - 10;
    *tail++ = mode;
    for (unsigned i = 0; i < 8; ++i) tail[i] = name[i + 4];
    unsigned startup[26];
    for (unsigned i = 0; i < 26; ++i) startup[i] = 0;
    startup[0] = sizeof startup;
    return CreateProcessW(NULL, line, NULL, NULL, 0, 0, NULL, NULL, startup, child);
}
static unsigned run(void) {
    Child child;
    const Unit *mode = _get_wide_winmain_command_line();
    if (!mode) return 1;
    if (*mode) {
        Unit cwd[64];
        if (GetCurrentDirectoryW(64, cwd) != sizeof(workdir) / 2 - 1) return 2;
        for (unsigned i = 0; i < sizeof(workdir) / 2; ++i)
            if (cwd[i] != workdir[i]) return 3;
        for (unsigned i = 0; i < 8; ++i) {
            Unit ch = mode[i + 1];
            if (!(ch >= '0' && ch <= '9') && !(ch >= 'a' && ch <= 'f')) return 4;
            name[i + 4] = ch;
        }
        if (mode[9]) return 5;
        // Leave both handles open until ExitProcess.
        if (*mode == 'p') return launch('c', &child) ? 61 : 6;
        if (*mode == 'c') return wait_marker('g') && create_marker('m') ? 62 : 7;
        return 8;
    }
    unsigned pid = GetCurrentProcessId();
    for (unsigned i = 0; i < 8; ++i)
        name[4 + i] = L"0123456789abcdef"[(pid >> (28 - i * 4)) & 15];
    if (!SetCurrentDirectoryW(workdir) || !launch('p', &child)) return 9;
    unsigned code;
    if (WaitForSingleObject(child.process, 5000) || !GetExitCodeProcess(child.process, &code) ||
        code != 61 || !CloseHandle(child.process) || !CloseHandle(child.thread))
        return 10;
    if (!create_marker('g')) return 11;
    int ok = wait_marker('m') && DeleteFileW(name);
    name[3] = 'g';
    return DeleteFileW(name) && ok ? 63 : 12;
}
void mainCRTStartup(void) { ExitProcess(run()); }
