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
IMPORT int CreatePipe(H *, H *, Security *, U32);
// kernel32 has no attribute lists yet, this is the service below them.
IMPORT uint64_t WxeSpawnChild(const W *, const W *, U32, const void *);
IMPORT U32 GetCurrentProcessId(void);
IMPORT U32 GetLastError(void);
IMPORT __declspec(noreturn) void ExitProcess(U32);
enum { BROKEN_PIPE = 109, WIDE = 1, LISTED = 16, WITH_HANDLE = 64 };

// The command line names a mode and a handle that must not exist here.
static __declspec(noreturn) void child(const W *line) {
    const H *standard = (const H *)(*(uint8_t **)(RtlGetCurrentPeb() + 0x20) + 0x20);
    W mode = *line++;
    H missing = 0;
    for (; *line; ++line) missing = missing << 4 | (*line <= '9' ? *line - '0' : *line - 'a' + 10);
    char data[8];
    U32 n = 0, flags;
    if (missing && GetHandleInformation(missing, &flags)) ExitProcess(79);
    if (mode == 'n') ExitProcess(standard[0] || standard[1] || standard[2] ? 78 : 37);
    // Mode m: input is an anonymous pipe, output and errors are one named pipe.
    if (mode == 'm' ? standard[0] || standard[1] != standard[2] : !standard[0] || standard[2]) ExitProcess(80);
    if (!standard[1]) ExitProcess(83);
    if (!ReadFile(mode == 'm' ? (H)-10 : standard[0], data, sizeof data, &n, 0) || n != 4) ExitProcess(81);
    for (U32 i = 0; i < n; ++i) data[i] ^= 0x20;
    if (!WriteFile(standard[1 + (mode == 'm')], data, n, &n, 0) || n != 4) ExitProcess(82);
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

static W name[] = L"\\\\?\\pipe\\WXE-STREAMS-0-00000000";

// The caller has closed its client ends, so this ends with the child.
static void ends(H pipe, U32 code) {
    char data[8];
    U32 n;
    if (ReadFile(pipe, data, sizeof data, &n, 0) || GetLastError() != BROKEN_PIPE) ExitProcess(code);
    if (!CloseHandle(pipe)) ExitProcess(code + 1);
}

static int start(W mode, H missing, H in, H out, H err, int inherit, const H *list, Child *c) {
    static W command[] = L"wxe-streams.exe *00000000";
    Startup s = {.size = sizeof s, .flags = 0x100, .standard = {in, out, err}};
    command[16] = mode;
    for (U32 i = 0; i < 8; ++i) command[17 + i] = L"0123456789abcdef"[missing >> (28 - 4 * i) & 15];
    const W *image = mode == '-' ? L"C:\\test\\wxe-none.exe" : L"C:\\test\\wxe-streams.exe";
    if (!list) return CreateProcessW(image, command, 0, 0, inherit, 0, 0, 0, &s, c);
    U32 streams[3] = {(U32)in, (U32)out, err == (H)-12 ? 2 : (U32)err};
    const uintptr_t options[6] = {(uintptr_t)streams, 0, 0, (uintptr_t)list, 2, 0};
    uint64_t made = WxeSpawnChild(image, command + 16, WIDE | LISTED | WITH_HANDLE, options);
    *c = (Child){.process = made >> 32, .pid = (U32)made};
    return c->pid != 0;
}

static void finish(Child *c) {
    U32 code = 0;
    if (WaitForSingleObject(c->process, 10000) || !GetExitCodeProcess(c->process, &code)) ExitProcess(68);
    if (code != 37) ExitProcess(code);
    if (!CloseHandle(c->process) || (c->thread && !CloseHandle(c->thread))) ExitProcess(70);
}

static void answered(Child *c, H in, H out) {
    char data[8];
    U32 n = 0;
    if (!WriteFile(in, "node", 4, &n, 0) || n != 4) { finish(c); ExitProcess(65); }
    if (!ReadFile(out, data, sizeof data, &n, 0)) ExitProcess(66);
    if (n != 4 || data[0] != 'N' || data[3] != 'E') ExitProcess(67);
}

// Input and output are pipes. With a list, the third pipe can be inherited too
// and must still stay behind.
static void both(int listed) {
    Child c;
    H ends_of[2], closed, in, out, other;
    in = server(name, 'i', &ends_of[0], 1);
    out = server(name, 'o', &ends_of[1], 1);
    other = server(name, 'n', &closed, listed);
    if (!start('b', closed, ends_of[0], ends_of[1], (H)-12, 1, listed ? ends_of : 0, &c)) ExitProcess(63);
    if (!CloseHandle(ends_of[0]) || !CloseHandle(ends_of[1]) || !CloseHandle(closed)) ExitProcess(64);
    ends(other, 86);
    answered(&c, in, out);
    finish(&c);
    ends(out, 88);
    if (!CloseHandle(in)) ExitProcess(70);
}

static void mixed(void) {
    Child c;
    Security security = {sizeof security, 0, 1};
    H reader, writer, client, out = server(name, 'o', &client, 1);
    if (!CreatePipe(&reader, &writer, &security, 0)) ExitProcess(71);
    if (!start('m', 0, reader, client, client, 1, 0, &c)) ExitProcess(72);
    if (!CloseHandle(reader) || !CloseHandle(client)) ExitProcess(64);
    answered(&c, writer, out);
    finish(&c);
    ends(out, 90);
    if (!CloseHandle(writer)) ExitProcess(70);
}

// Nothing crosses over without bInheritHandles.
static void separate(void) {
    Child c;
    H client, out = server(name, 'o', &client, 1);
    if (!start('n', client, client, client, client, 0, 0, &c)) ExitProcess(73);
    finish(&c);
    if (!CloseHandle(client)) ExitProcess(64);
    ends(out, 92);
}

// A start that fails keeps no end of a pipe open.
static void refused(void) {
    Child c;
    H client, other, out = server(name, 'o', &client, 1), more = server(name, 'i', &other, 1);
    if (start('-', 0, client, client, client, 1, 0, &c)) ExitProcess(74);
    // The stream is not in the list.
    H list[2] = {other, other};
    if (start('b', 0, client, client, client, 1, list, &c)) ExitProcess(75);
    // An invalid handle is not a console.
    H valid[2] = {client, other};
    if (start('b', 0, client, client, (H)0xffffffff, 1, valid, &c)) ExitProcess(76);
    if (start('b', 0, client, (H)0xffffffff, (H)-12, 1, valid, &c)) ExitProcess(77);
    if (!CloseHandle(client) || !CloseHandle(other)) ExitProcess(64);
    ends(out, 94);
    ends(more, 96);
}

void mainCRTStartup(void) {
    const W *line = GetCommandLineW();
    while (*line && *line != ' ') ++line;
    while (*line == ' ') ++line;
    if (*line) child(line);
    both(0);
    both(1);
    mixed();
    separate();
    for (U32 i = 0; i < 20; ++i) refused();
    ExitProcess(42);
}
