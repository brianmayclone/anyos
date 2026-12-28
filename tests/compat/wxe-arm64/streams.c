// SPDX-License-Identifier: MIT
// A child gets the client ends of named pipes as its standard streams, as
// Node passes them. It finds them in its process parameters.
#include <stdint.h>
typedef uint32_t U32;
typedef uint16_t W;
typedef uintptr_t H;
#define IMPORT __declspec(dllimport)
typedef struct { U32 length; void *descriptor; int inherit; } Security;
typedef struct {
    U32 size;
    void *reserved[3];
    U32 place[7], flags;
    W show, reserved_size;
    void *reserved_bytes;
    H standard[3];
} Startup;
typedef struct { H process, thread; U32 pid, tid; } Child;
_Static_assert(sizeof(Security) == 24 && sizeof(Startup) == 104 && sizeof(Child) == 24, "Win64 process ABI");
IMPORT uint8_t *RtlGetCurrentPeb(void);
IMPORT const W *GetCommandLineW(void);
IMPORT H CreateNamedPipeW(const W *, U32, U32, U32, U32, U32, U32, void *);
IMPORT H CreateFileW(const W *, U32, U32, void *, U32, U32, H);
IMPORT int GetHandleInformation(H, U32 *);
IMPORT int CreateProcessW(const W *, W *, void *, void *, int, U32, void *, const W *, Startup *, Child *);
IMPORT int ReadFile(H, void *, U32, U32 *, void *);
IMPORT int WriteFile(H, const void *, U32, U32 *, void *);
IMPORT U32 WaitForSingleObject(H, U32);
IMPORT int GetExitCodeProcess(H, U32 *);
IMPORT int CloseHandle(H);
IMPORT U32 GetCurrentProcessId(void);
IMPORT U32 GetLastError(void);
IMPORT __declspec(noreturn) void ExitProcess(U32);
enum { BROKEN_PIPE = 109 };

static __declspec(noreturn) void child(void) {
    const H *standard = (const H *)(*(uint8_t **)(RtlGetCurrentPeb() + 0x20) + 0x20);
    char data[8];
    U32 n = 0;
    if (!standard[0] || !standard[1] || standard[2]) ExitProcess(80);
    if (!ReadFile(standard[0], data, sizeof data, &n, 0) || n != 4) ExitProcess(81);
    for (U32 i = 0; i < n; ++i) data[i] ^= 0x20;
    if (!WriteFile(standard[1], data, n, &n, 0) || n != 4) ExitProcess(82);
    ExitProcess(37);
}

static H server(W *name, W mark, H *client, int inherit) {
    U32 pid = GetCurrentProcessId();
    for (U32 i = 0; i < 8; ++i, pid >>= 4) name[23 + i] = L"0123456789abcdef"[pid & 15];
    name[21] = mark;
    Security security = {sizeof security, 0, inherit};
    H pipe = CreateNamedPipeW(name, 3, 0, 1, 4096, 4096, 5000, 0);
    *client = CreateFileW(name, 0xc0000000u, 0, &security, 3, 0, 0);
    U32 flags = 9;
    if (pipe == ~(H)0 || *client == ~(H)0) ExitProcess(61);
    if (!GetHandleInformation(*client, &flags) || flags != (U32)inherit) ExitProcess(62);
    return pipe;
}

void mainCRTStartup(void) {
    const W *line = GetCommandLineW();
    while (*line && *line != ' ') ++line;
    while (*line == ' ') ++line;
    if (*line == 'c') child();
    static W name[] = L"\\\\?\\pipe\\WXE-STREAMS-0-00000000", command[] = L"wxe-streams.exe child";
    Startup start = {.size = sizeof start, .flags = 0x100};
    Child c;
    H closed, in, out;
    in = server(name, 'i', &start.standard[0], 1);
    out = server(name, 'o', &start.standard[1], 1);
    CloseHandle(server(name, 'n', &closed, 0));
    start.standard[2] = (H)-12;
    if (!CreateProcessW(L"C:\\test\\wxe-streams.exe", command, 0, 0, 1, 0, 0, 0, &start, &c)) ExitProcess(63);
    if (!CloseHandle(start.standard[0]) || !CloseHandle(start.standard[1]) || !CloseHandle(closed)) ExitProcess(64);
    char data[8];
    U32 n = 0, code = 0;
    if (!WriteFile(in, "node", 4, &n, 0) || n != 4) ExitProcess(65);
    if (!ReadFile(out, data, sizeof data, &n, 0)) ExitProcess(66);
    if (n != 4 || data[0] != 'N' || data[3] != 'E') ExitProcess(67);
    if (WaitForSingleObject(c.process, 10000) || !GetExitCodeProcess(c.process, &code)) ExitProcess(68);
    if (code != 37) ExitProcess(code);
    // The child had the last client end.
    if (ReadFile(out, data, sizeof data, &n, 0) || GetLastError() != BROKEN_PIPE) ExitProcess(69);
    ExitProcess(CloseHandle(in) && CloseHandle(out) && CloseHandle(c.process) && CloseHandle(c.thread) ? 42 : 70);
}
