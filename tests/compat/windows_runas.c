// SPDX-License-Identifier: MIT
// Programs that need an administrator, started by one that has no such rights.
//   runas.exe            CreateProcess says 740, "runas" asks and starts
//   runas.exe cancel     somebody says no: 1223
//   runas.exe swap       the file changes while the question waits: no start
//   runas.exe box        a sandbox is not even asked: 5
//   runas.exe take       the approved part takes over a file, whose owner is then not
//                        the user any more (ls -l in ProgramData shows it)
//   runas.exe stay       the approved part stays until somebody signs out
//   runas.exe part NAME  the approved part, which this program starts itself
// Exit code 0, or the number of the failed step. needs.exe beside it has the
// manifest of a program that requires an administrator. oldsetup.exe has none
// and is only known by its name.
#include <stdint.h>
typedef uint16_t W;
typedef unsigned U;
typedef uintptr_t H;
#define API __declspec(dllimport)
#define CALL __stdcall
typedef struct { U size, mask; H window; const W *verb, *file, *parameters, *directory; int show;
                 H instance; void *list; const W *class; H key; U hot; H icon, process; } Shell;
typedef struct { U size; W *a, *b, *c; U d[8]; uint16_t e, f; void *g; H i[3]; } Startup;
typedef struct { H process, thread; U pid, tid; } Result;
API __declspec(noreturn) void CALL ExitProcess(U);
API W *CALL GetCommandLineW(void);
API U CALL GetLastError(void);
API U CALL GetCurrentProcessId(void);
API U CALL GetModuleFileNameW(H, W *, U);
API int CALL CreateProcessW(const W *, W *, void *, void *, int, U, void *, const W *, Startup *, Result *);
API H CALL CreateFileW(const W *, U, U, void *, U, U, H);
API int CALL WriteFile(H, const void *, U, U *, void *);
API int CALL ReadFile(H, void *, U, U *, void *);
API int CALL CloseHandle(H);
API int CALL DeleteFileW(const W *);
API int CALL CopyFileW(const W *, const W *, int);
API int CALL MoveFileExW(const W *, const W *, U);
API U CALL WaitForSingleObject(H, U);
API int CALL GetExitCodeProcess(H, U *);
API int CALL TerminateProcess(H, U);
API H CALL OpenProcess(U, int, U);
API U CALL GetProcessId(H);
API H CALL CreateNamedPipeW(const W *, U, U, U, U, U, U, void *);
API int CALL ConnectNamedPipe(H, void *);
API H CALL CreateThread(void *, uintptr_t, U(CALL *)(void *), void *, U, U *);
API void CALL Sleep(U);
API H CALL GetCurrentProcess(void);
API U CALL GetEnvironmentVariableW(const W *, W *, U);
API int CALL SetEnvironmentVariableW(const W *, const W *);
API int CALL OpenProcessToken(H, U, H *);
API int CALL GetTokenInformation(H, U, void *, U, U *);
API int CALL ShellExecuteExW(Shell *);
API int CALL IsUserAnAdmin(void);
API int CALL CreateRestrictedToken(H, U, U, void *, U, void *, U, void *, H *);
API int CALL SetTokenInformation(H, int, void *, U);
API int CALL CreateProcessAsUserW(H, const W *, W *, void *, void *, int, U, void *, const W *, Startup *, Result *);
API H CALL CreateWindowExW(U, const W *, const W *, U, int, int, int, int, H, H, H, void *);
API H CALL FindWindowW(const W *, const W *);
API int CALL PostMessageW(H, U, uintptr_t, intptr_t);

static W own[512], other[512], pipe[80], line[600];
static int ends(const W *text, const W *word) {
    U n = 0, k = 0;
    while (text[n]) ++n;
    while (word[k]) ++k;
    while (k && n) if (text[--n] != word[--k]) return 0;
    return !k;
}
static U put(W *out, U at, const W *text) {
    while (*text) out[at++] = *text++;
    out[at] = 0;
    return at;
}
// The path of `name` beside this program
static W *beside(W *out, const W *name) {
    U n = put(out, 0, own);
    while (n && out[n - 1] != '\\') --n;
    put(out, n, name);
    return out;
}
static const W shared_file[] = L"C:\\ProgramData\\runas-take.txt";
static int text_file(const W *path, const char *text) {
    U done;
    H file = CreateFileW(path, 0x40000000, 0, 0, 2, 0, 0);
    int ok = file != (H)-1 && WriteFile(file, text, 3, &done, 0);
    CloseHandle(file);
    return ok;
}
static int elevated(void) {
    H token;
    U state = 7, used;
    if (!OpenProcessToken(GetCurrentProcess(), 8, &token)) return -1;
    int ok = GetTokenInformation(token, 20, &state, 4, &used);
    CloseHandle(token);
    return ok ? (int)state : -1;
}
static U part(const W *name) {
    static uint8_t data[64];
    U done;
    if (ends(name, L"stay")) Sleep(600000);
    if (elevated() != 1 || !IsUserAnAdmin()) return 60;
    // The old file and the new one belong to the user, the result must not.
    // Another spelling of its name must not lose the file.
    if (ends(name, L"take")) MoveFileExW(beside(line, L"take.txt"), beside(other, L"TAKE.TXT"), 1);
    if (ends(name, L"take")) return MoveFileExW(beside(other, L"take.txt"), shared_file, 1) ? 43 : 62;
    // It reads itself out of the private folder of the user.
    H file = CreateFileW(own, 0x80000000, 1, 0, 3, 0, 0);
    if (file == (H)-1 || !ReadFile(file, data, 64, &done, 0) || data[0] != 'M') return 61;
    CloseHandle(file);
    // It installs for all users.
    file = CreateFileW(L"C:\\Program Files\\runas.txt", 0x40000000, 0, 0, 2, 0, 0);
    if (file == (H)-1 || !WriteFile(file, "ok", 2, &done, 0)) return 64;
    CloseHandle(file);
    if (!DeleteFileW(L"C:\\Program Files\\runas.txt")) return 65;
    // No variable of whoever has asked
    if (GetEnvironmentVariableW(L"RUNAS_TEST", other, 512)) return 66;
    if (!CreateWindowExW(0, L"STATIC", L"Approved part", 0x10cf0000, 40, 60, 300, 120, 0, 0, 0, 0)) return 69;
    // It reports to the part without these rights.
    file = CreateFileW(name, 0xc0000000, 0, 0, 3, 0, 0);
    if (file == (H)-1) return 67;
    if (!WriteFile(file, "part", 4, &done, 0) || !ReadFile(file, data, 4, &done, 0) || data[0] != 'e') return 68;
    CloseHandle(file);
    return 42;
}
static U CALL swap(void *unused) {
    (void)unused;
    static uint8_t data[65536];
    U done, all = 0;
    Sleep(3000);
    // One more byte in a section, which still is a valid program
    H file = CreateFileW(beside(other, L"copy.exe"), 0xc0000000, 3, 0, 3, 0, 0);
    if (file == (H)-1) return 1;
    ReadFile(file, data, sizeof data, &all, 0);
    CloseHandle(file);
    data[all - 1] ^= 1;
    file = CreateFileW(other, 0x40000000, 3, 0, 2, 0, 0);
    if (file == (H)-1 || !WriteFile(file, data, all, &done, 0)) return 2;
    CloseHandle(file);
    return 0;
}
static U start(const W *file, const W *parameters, H *process) {
    Shell call = {.size = sizeof call, .mask = 0x40, .verb = L"runas", .file = file, .parameters = parameters, .show = 1};
    U error = ShellExecuteExW(&call) ? 0 : GetLastError();
    *process = call.process;
    return error;
}
static U run(const W *command) {
    H child = 0;
    U code = 0, done;
    static uint8_t data[8];
    if (elevated() != 0 || IsUserAnAdmin()) return 10;
    if (ends(command, L" cancel")) {
        U error = start(own, L"part none", &child);
        return error == 1223 && !child ? 0 : 11;
    }
    if (ends(command, L" boxed")) return start(own, L"part none", &child) == 5 && !child ? 0 : 31;
    if (ends(command, L" take")) {
        if (!text_file(shared_file, "old") || !text_file(beside(other, L"take.txt"), "new")) return 40;
        if (start(own, L"part take", &child)) return 41;
        WaitForSingleObject(child, 20000);
        return GetExitCodeProcess(child, &code) && code == 43 ? 0 : code;
    }
    if (ends(command, L" stay")) {
        U error = start(own, L"part stay", &child);
        return error ? 32 : WaitForSingleObject(child, 1000) == 258 ? 0 : 33;
    }
    if (ends(command, L" box")) {
        H token, less;
        Startup startup = {.size = sizeof startup};
        Result result = {0};
        if (!OpenProcessToken(GetCurrentProcess(), 0xf01ff, &token)) return 34;
        if (!CreateRestrictedToken(token, 1, 0, 0, 0, 0, 0, 0, &less)) return 35;
        put(line, put(line, put(line, 0, L"\""), own), L"\" boxed");
        // Low integrity. Less privileges alone are no sandbox, an ordinary user
        // has none that count.
        static const struct { uint8_t revision, count, authority[6]; U level; } low = {1, 1, {0, 0, 0, 0, 0, 16}, 0x1000};
        struct { const void *sid; U attributes; } label = {&low, 0x20};
        if (!SetTokenInformation(less, 25, &label, sizeof label + sizeof low)) return 39;
        if (!CreateProcessAsUserW(less, own, line, 0, 0, 0, 0, 0, 0, &startup, &result)) return 36;
        WaitForSingleObject(result.process, 60000);
        return GetExitCodeProcess(result.process, &code) ? code : 37;
    }
    if (ends(command, L" swap")) {
        W copy[512];
        if (!CopyFileW(own, beside(copy, L"copy.exe"), 0)) return 12;
        H thread = CreateThread(0, 0, swap, 0, 0, 0);
        U error = start(copy, L"part none", &child);
        WaitForSingleObject(thread, 5000);
        GetExitCodeProcess(thread, &code);
        return !error || child ? 13 : error == 1223 ? 14 : 0;
    }
    Startup startup = {.size = sizeof startup};
    Result result = {0};
    if (CreateProcessW(beside(other, L"needs.exe"), 0, 0, 0, 0, 0, 0, 0, &startup, &result)) return 15;
    if (GetLastError() != 740) return 16;
    // The starter can do without the rights.
    SetEnvironmentVariableW(L"__COMPAT_LAYER", L"RunAsInvoker");
    if (!CreateProcessW(other, 0, 0, 0, 0, 0, 0, 0, &startup, &result)) return 17;
    WaitForSingleObject(result.process, 20000);
    if (!GetExitCodeProcess(result.process, &code) || code != 10 + 70) return 18;
    SetEnvironmentVariableW(L"__COMPAT_LAYER", 0);
    SetEnvironmentVariableW(L"RUNAS_TEST", L"1");
    U n = put(pipe, 0, L"\\\\.\\pipe\\runas-test-");
    for (U id = GetCurrentProcessId(); id; id /= 10) pipe[n++] = '0' + id % 10;
    H server = CreateNamedPipeW(pipe, 3, 0, 1, 4096, 4096, 0, 0);
    if (server == (H)-1) return 19;
    put(line, put(line, 0, L"part "), pipe);
    if (start(own, line, &child)) return 20;
    if (!child) return 21;
    // It can be waited for, and nothing else.
    if (TerminateProcess(child, 9)) return 22;
    U pid = GetProcessId(child);
    if (!pid) return 23;
    H all = OpenProcess(0x1f0fff, 0, pid);
    if (all) return 24;
    if (!ConnectNamedPipe(server, 0) && GetLastError() != 535) return 25;
    if (!ReadFile(server, data, 4, &done, 0) || data[0] != 'p') return 26;
    // It waits for an answer now, and its window takes nothing from here.
    H window = FindWindowW(0, L"Approved part");
    if (window && PostMessageW(window, 0x10, 0, 0)) return 38;
    if (WaitForSingleObject(child, 0) != 258) return 27;
    if (!WriteFile(server, "end", 4, &done, 0)) return 28;
    if (WaitForSingleObject(child, 20000)) return 29;
    if (!GetExitCodeProcess(child, &code)) return 30;
    return code == 42 ? 0 : code ? code : 44;
}
void mainCRTStartup(void) {
    W *command = GetCommandLineW();
    GetModuleFileNameW(0, own, 512);
    if (ends(own, L"needs.exe") || ends(own, L"oldsetup.exe")) {
        int state = elevated();
        ExitProcess(state == 1 ? 81 : state ? 82 : 80);
    }
    for (W *at = command; *at; ++at)
        if (at[0] == ' ' && at[1] == 'p' && at[2] == 'a' && at[3] == 'r' && at[4] == 't' && at[5] == ' ') ExitProcess(part(at + 6));
    ExitProcess(run(command));
}
