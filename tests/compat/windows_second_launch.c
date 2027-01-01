// SPDX-License-Identifier: MIT
// #3088: run second32.exe and second32.exe runas from an ordinary desktop.
// One PE32 image plays three roles: desktop caller, setup and first app.
// The caller tries the same app's single-instance check while it is alive.
#include <stdint.h>
typedef unsigned U;
typedef uint16_t W;
typedef uintptr_t H;
#define API __declspec(dllimport)
#define CALL __stdcall
typedef struct { U size, mask; H window; const W *verb, *file, *parameters, *directory; int show;
                 H instance; void *list; const W *class; H key; U hot; H icon, process; } Shell;
typedef struct { U size; W *a, *b, *c; U d[8]; uint16_t e, f; void *g; H i[3]; } Startup;
typedef struct { H process, thread; U pid, tid; } Result;
API __declspec(noreturn) void CALL ExitProcess(U);
API W *CALL GetCommandLineW(void);
API U CALL GetModuleFileNameW(H, W *, U);
API U CALL GetCurrentProcessId(void);
API H CALL GetCurrentProcess(void);
API int CALL OpenProcessToken(H, U, H *);
API int CALL GetTokenInformation(H, U, void *, U, U *);
API int CALL ShellExecuteExW(Shell *);
API int CALL CreateProcessW(const W *, W *, void *, void *, int, U, void *, const W *, Startup *, Result *);
API U CALL WaitForSingleObject(H, U);
API int CALL GetExitCodeProcess(H, U *);
API int CALL CloseHandle(H);
API H CALL CreateNamedPipeW(const W *, U, U, U, U, U, U, void *);
API H CALL CreateFileW(const W *, U, U, void *, U, U, H);
API int CALL PeekNamedPipe(H, void *, U, U *, U *, U *);
API int CALL ReadFile(H, void *, U, U *, void *);
API int CALL WriteFile(H, const void *, U, U *, void *);
API void CALL Sleep(U);
API H CALL OpenMutexW(U, int, const W *);
API H CALL CreateMutexW(void *, int, const W *);
API U CALL GetLastError(void);
API void CALL SetLastError(U);
API void CALL OutputDebugStringA(const char *);

static W own[512], line[560], mutex[64], outer[64], inner[64];
static W *put(W *dst, const W *text) {
    while (*text) *dst++ = *text++;
    *dst = 0;
    return dst;
}
static U elevation(void) {
    H token;
    U state, used;
    if (!OpenProcessToken(GetCurrentProcess(), 8, &token)) ExitProcess(10);
    int ok = GetTokenInformation(token, 20, &state, sizeof state, &used);
    CloseHandle(token);
    if (!ok || used != sizeof state || state > 1) ExitProcess(11);
    return state;
}
static H launch(const W *params, int approve) {
    if (approve) {
        static Shell req;
        req.size = sizeof req;
        req.mask = 0x40; // SEE_MASK_NOCLOSEPROCESS
        req.verb = L"runas";
        req.file = own;
        req.parameters = params;
        req.show = 1;
        if (!ShellExecuteExW(&req)) ExitProcess(GetLastError() == 1223 ? 1223 : 12);
        if (!req.process) ExitProcess(13);
        return req.process;
    }
    static Startup si;
    Result pi;
    si.size = sizeof si;
    put(put(put(put(line, L"\""), own), L"\" "), params);
    if (!CreateProcessW(own, line, 0, 0, 0, 0, 0, 0, &si, &pi)) ExitProcess(14);
    CloseHandle(pi.thread);
    return pi.process;
}
static U finish(H process) {
    U code;
    if (WaitForSingleObject(process, 15000) || !GetExitCodeProcess(process, &code)) ExitProcess(15);
    CloseHandle(process);
    return code;
}

// The setup relays the handshake. Only it needs access to its caller's
// pipe. No assumption about that access passing to its CreateProcess child.
static H channel(const W *name, int server) {
    H h = server ? CreateNamedPipeW(name, 3, 0, 1, 4096, 4096, 0, 0)
                 : CreateFileW(name, 0xc0000000, 0, 0, 3, 0, 0);
    if (h == (H)-1) ExitProcess(server ? 16 : 17);
    return h;
}
static void send_byte(H h, char value) {
    U n;
    if (!WriteFile(h, &value, 1, &n, 0) || n != 1) ExitProcess(18);
}
static char receive(H h, H child) {
    for (U i = 0; i < 1500; ++i) {
        U n;
        char value;
        // A server listens from creation. Only read an available byte,
        // never block waiting for a connection or a failing peer.
        if (PeekNamedPipe(h, 0, 0, 0, &n, 0) && n) {
            if (!ReadFile(h, &value, 1, &n, 0) || n != 1) ExitProcess(19);
            return value;
        }
        if (child && WaitForSingleObject(child, 0) != 258) {
            U code = finish(child);
            ExitProcess(code ? code : 20);
        }
        Sleep(10);
    }
    ExitProcess(21);
}
static U first(void) {
    H pipe = channel(inner, 0);
    SetLastError(0);
    H held = CreateMutexW(0, 0, mutex);
    if (!held || GetLastError()) return 22;
    send_byte(pipe, elevation() ? '1' : '0');
    if (receive(pipe, 0) != 'X') return 23;
    CloseHandle(held);
    CloseHandle(pipe);
    return 0;
}
static U setup(const W *id, U approved) {
    W args[32];
    if (elevation() != approved) return 24;
    H server = channel(inner, 1), caller = channel(outer, 0);
    put(put(args, L"app "), id);
    H app = launch(args, 0);
    send_byte(caller, receive(server, app));
    if (receive(caller, 0) != 'X') return 25;
    send_byte(server, 'X');
    U code = finish(app);
    CloseHandle(server);
    CloseHandle(caller);
    return code;
}
static U desktop(const W *id, U approved) {
    W args[32];
    if (elevation()) return 26;
    H server = channel(outer, 1);
    put(put(args, approved ? L"high " : L"plain "), id);
    H child = launch(args, approved);
    char token = receive(server, child);
    SetLastError(0);
    H opened = OpenMutexW(0x100000, 0, mutex);
    U open_error = GetLastError();
    SetLastError(0);
    H created = CreateMutexW(0, 0, mutex);
    U create_error = GetLastError();
    if (opened) CloseHandle(opened);
    if (created) CloseHandle(created);
    send_byte(server, 'X');
    U code = finish(child);
    CloseHandle(server);
    if (code) return code;
    if (token != (approved ? '1' : '0')) return 27;
    if (approved ? opened || open_error != 2 : !opened || open_error) return 28;
    if (!created || create_error != (approved ? 0u : 183u)) return 29;
    OutputDebugStringA(approved ? "SECOND32 runas elevation=0/1/1 open=missing:2 create=new:0\n"
                                : "SECOND32 control elevation=0/0/0 open=found:0 create=existing:183\n");
    return 0;
}
static int prefix(const W *s, const W *p) {
    while (*p) if (*s++ != *p++) return 0;
    return 1;
}
static U run(void) {
    U n = GetModuleFileNameW(0, own, 512);
    if (!n || n >= 512) return 30;
    const W *args = GetCommandLineW();
    int quote = 0;
    while (*args && (quote || *args != ' ')) {
        if (*args == '"') quote = !quote;
        ++args;
    }
    while (*args == ' ') ++args;
    W local[12];
    const W *id;
    if (prefix(args, L"app ")) id = args + 4;
    else if (prefix(args, L"high ")) id = args + 5;
    else if (prefix(args, L"plain ")) id = args + 6;
    else {
        if (*args && !(prefix(args, L"runas") && args[5] == 0)) return 31;
        W *p = local;
        for (U pid = GetCurrentProcessId(); pid; pid /= 10) *p++ = '0' + pid % 10;
        *p = 0;
        id = local;
    }
    if (!*id) return 32;
    for (U i = 0; id[i]; ++i) if (i >= 10 || id[i] < '0' || id[i] > '9') return 32;
    put(put(mutex, L"Local\\second32-"), id);
    put(put(outer, L"\\\\.\\pipe\\second32-out-"), id);
    put(put(inner, L"\\\\.\\pipe\\second32-in-"), id);
    if (id == local) return desktop(id, !!*args);
    if (*args == 'a') return first();
    return setup(id, *args == 'h');
}
void mainCRTStartup(void) { ExitProcess(run()); }
