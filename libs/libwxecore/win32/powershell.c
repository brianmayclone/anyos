// SPDX-License-Identifier: MIT
// powershell.exe. Windows brings PowerShell 5.1 along, anyOS has the free
// PowerShell 7 instead. This program passes the command line on to it, adapted
// where the two differ, and offers to get it if it is missing.
#include <stdint.h>
typedef uint16_t W;
typedef unsigned U;
typedef uintptr_t H;
#define API __declspec(dllimport)
API W *GetCommandLineW(void);
API H GetStdHandle(U);
API int WriteFile(H, const void *, U, U *, void *);
API U GetFileAttributesW(const W *);
API U GetEnvironmentVariableW(const W *, W *, U);
API int SetEnvironmentVariableW(const W *, const W *);
API void GetStartupInfoW(void *);
API int CreateProcessW(const W *, W *, void *, void *, int, U, void *, const W *, void *, void *);
API U WaitForSingleObject(H, U);
API int GetExitCodeProcess(H, U *);
API int CloseHandle(H);
API __declspec(noreturn) void ExitProcess(U);
API int MessageBoxW(H, const W *, const W *, U);

enum { FAILED = 1, YES = 6, INSTALL = 0x0324 };
static const W program[] = L"C:\\Program Files\\PowerShell\\7\\pwsh.exe";
static W line[32768];
static U used;
static struct { U size; W *text[3]; U numbers[8]; uint16_t show, more; void *data; H handles[3]; } startup;
static struct { H process, thread; U ids[2]; } child;

static void say(const char *text) {
    U n = 0;
    while (text[n]) ++n;
    WriteFile(GetStdHandle(-12u), text, n, &(U){0}, 0);
}
static __declspec(noreturn) void refuse(const char *text) {
    say(text);
    ExitProcess(FAILED);
}
static void add(const W *from, const W *end) {
    for (; from != end; ++from) {
        if (used + 1 >= sizeof line / sizeof *line) refuse("powershell: The command line is too long.\r\n");
        line[used++] = *from;
    }
    line[used] = 0;
}
static void add_text(const W *text) {
    const W *end = text;
    while (*end) ++end;
    add(text, end);
}
static const W *skip_space(const W *p) {
    while (*p == ' ' || *p == '\t') ++p;
    return p;
}
static const W *token_end(const W *p) {
    for (int quoted = 0; *p && (quoted || (*p != ' ' && *p != '\t')); ++p)
        if (*p == '"') quoted = !quoted;
    return p;
}
// Switches can be shortened to any length that is at least `least`.
static int is(const W *name, const W *end, const char *full, U least) {
    U n = 0;
    for (; name + n != end; ++n) {
        const W c = name[n] >= 'A' && name[n] <= 'Z' ? name[n] + 32 : name[n];
        if (!full[n] || c != (W)full[n]) return 0;
    }
    return n >= least;
}

static void pass_on(const W *p) {
    add_text(L"\"");
    add_text(program);
    add_text(L"\"");
    while (*(p = skip_space(p))) {
        const W *end = token_end(p), *name = p + 1;
        if (*p != '-' && *p != '/') {
            // A bare argument is a command here, but a file for PowerShell 7.
            add_text(L" -Command ");
            break;
        }
        const int version = is(name, end, "version", 1), console = is(name, end, "psconsolefile", 1);
        const int value = is(name, end, "inputformat", 2) || is(name, end, "outputformat", 1)
            || is(name, end, "if", 2) || is(name, end, "of", 2) || is(name, end, "ep", 2)
            || is(name, end, "executionpolicy", 2) || is(name, end, "windowstyle", 1)
            || is(name, end, "configurationname", 4);
        if (console) refuse("powershell: Console files are not supported by PowerShell 7.\r\n");
        // The rest belongs to the command, the file or the encoded command.
        if (end == name || is(name, end, "command", 1) || is(name, end, "file", 1)
            || (!value && (is(name, end, "encodedcommand", 1) || is(name, end, "ec", 2)))) {
            add_text(L" ");
            break;
        }
        if (!version) add_text(L" "), add(p, end);
        p = end;
        if (!version && !value) continue;
        p = skip_space(p);
        end = token_end(p);
        // -Version selects an engine here, but prints the version there.
        if (!version) add_text(L" "), add(p, end);
        p = end;
    }
    add_text(p);
}

static uintptr_t service(uintptr_t number) {
    uintptr_t result;
    __asm__ volatile("syscall" : "=a"(result) : "a"(number) : "rcx", "r11", "r10", "rdx", "r8", "r9", "memory");
    return result;
}
static int present(void) { return GetFileAttributesW(program) != ~0u; }

static void provide(void) {
    static const W question[] =
        L"A program wants to run a PowerShell script, but PowerShell is not installed.\n\n"
        L"Download PowerShell 7 from Microsoft's project page on GitHub now? "
        L"It is free software (MIT licence) and needs about 110 MB to download and 270 MB on the disk.";
    if (MessageBoxW(0, question, L"PowerShell", 0x24) != YES)
        refuse("powershell: PowerShell 7 is not installed. \"wxe install-powershell\" in a terminal gets it.\r\n");
    const U status = (U)service(INSTALL);
    if (status || !present()) {
        MessageBoxW(0, L"PowerShell could not be installed. Check the network connection and the free space, then try again.",
                    L"PowerShell", 0x10);
        refuse("powershell: PowerShell 7 could not be installed.\r\n");
    }
}

__declspec(noreturn) void mainCRTStartup(void) {
    pass_on(token_end(skip_space(GetCommandLineW())));
    if (!present()) provide();
    // PowerShell 7 reports its use to Microsoft unless somebody decides
    // otherwise. Scripts of a setup program never asked the user for that.
    static const W reports[] = L"POWERSHELL_TELEMETRY_OPTOUT";
    static W old[4];
    if (!GetEnvironmentVariableW(reports, old, 4)) SetEnvironmentVariableW(reports, L"1");
    startup.size = sizeof startup;
    GetStartupInfoW(&startup);
    if (!CreateProcessW(program, line, 0, 0, 1, 0, 0, 0, &startup, &child))
        refuse("powershell: PowerShell 7 could not be started.\r\n");
    CloseHandle(child.thread);
    U status = FAILED;
    WaitForSingleObject(child.process, ~0u);
    GetExitCodeProcess(child.process, &status);
    ExitProcess(status);
}
