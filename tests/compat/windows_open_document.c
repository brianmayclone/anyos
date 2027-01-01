// SPDX-License-Identifier: MIT
// ShellExecute on documents: the command that a program registered for the
// extension runs, with the path in place of %1. Item lists name a file too.
// Exit code 0, or the number of the line that failed. With the argument "show"
// it opens a text file and a folder with the programs of anyOS. With "limits" a
// child with fewer rights tries to start programs in the session of the user.
// Only the 64-bit one can: WXE has no CreateRestrictedToken for 32 bits yet.
#include <stddef.h>
#include <stdint.h>
#define API(type) __declspec(dllimport) type __stdcall
typedef uintptr_t Handle;
typedef struct {
    unsigned size, mask;
    Handle owner;
    const void *verb, *file, *parameters, *directory;
    int show;
    Handle instance, list, name, key;
    unsigned hot;
    Handle icon, process;
} Info;
API(int) ShellExecuteExW(Info *);
API(int) ShellExecuteExA(Info *);
API(Handle) ShellExecuteW(Handle, const wchar_t *, const wchar_t *, const wchar_t *, const wchar_t *, int);
API(int) SHParseDisplayName(const wchar_t *, void *, Handle *, unsigned, unsigned *);
API(unsigned) WaitForSingleObject(Handle, unsigned);
API(int) GetExitCodeProcess(Handle, unsigned *);
API(int) CloseHandle(Handle);
API(int) DuplicateHandle(Handle, Handle, Handle, Handle *, unsigned, int, unsigned);
API(unsigned) GetModuleFileNameW(Handle, wchar_t *, unsigned);
API(wchar_t *) GetCommandLineW(void);
API(Handle) CreateFileW(const wchar_t *, unsigned, unsigned, void *, unsigned, unsigned, Handle);
API(int) WriteFile(Handle, const void *, unsigned, unsigned *, void *);
API(int) DeleteFileW(const wchar_t *);
API(unsigned) GetLastError(void);
API(int) CoInitializeEx(void *, unsigned);
API(int) RegCreateKeyExW(Handle, const wchar_t *, unsigned, void *, unsigned, unsigned, void *, Handle *, unsigned *);
API(int) RegSetValueExW(Handle, const wchar_t *, unsigned, unsigned, const void *, unsigned);
API(int) RegCloseKey(Handle);
API(int) RegDeleteTreeW(Handle, const wchar_t *);
API(int) OpenProcessToken(Handle, unsigned, Handle *);
API(int) CreateRestrictedToken(Handle, unsigned, unsigned, void *, unsigned, void *, unsigned, void *, Handle *);
API(int) CreateProcessAsUserW(Handle, const wchar_t *, wchar_t *, void *, void *, int, unsigned, void *, const wchar_t *, void *, void *);
API(int) CreateDirectoryW(const wchar_t *, void *);
API(int) RemoveDirectoryW(const wchar_t *);
API(int) CopyFileW(const wchar_t *, const wchar_t *, int);
__declspec(dllimport) __declspec(noreturn) void __stdcall ExitProcess(unsigned);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
#define USER ((Handle)(intptr_t)(int32_t)0x80000001u)
static const wchar_t document[] = L"C:\\wxe open me.wxedoc", batch[] = L"C:\\wxe open me.cmd", text[] = L"C:\\wxe open me.txt";

static const wchar_t *find(const wchar_t *s, const wchar_t *part) {
    for (; *s; ++s) {
        int i = 0;
        while (part[i] && s[i] == part[i]) ++i;
        if (!part[i]) return s;
    }
    return 0;
}
static void set(const wchar_t *key, const wchar_t *value) {
    Handle h;
    unsigned n = 0;
    while (value[n]) ++n;
    CHECK(!RegCreateKeyExW(USER, key, 0, 0, 0, 0x20006, 0, &h, 0));
    CHECK(!RegSetValueExW(h, 0, 0, 1, value, (n + 1) * 2) && !RegCloseKey(h));
}
static void make(const wchar_t *name, const char *content) {
    unsigned n = 0, done;
    while (content[n]) ++n;
    Handle h = CreateFileW(name, 0x40000000, 0, 0, 2, 0, 0);
    CHECK(h != (Handle)-1 && WriteFile(h, content, n, &done, 0) && CloseHandle(h));
}
static int opens(const wchar_t *name) { return (intptr_t)ShellExecuteW(0, 0, name, 0, 0, 1) > 32; }
static const wchar_t script[] = L"C:\\wxe open me.sh", bundle[] = L"C:\\wxe open me.app";
// A program with fewer rights must not start anything with those of the user.
static void limited(void) {
    CHECK(!opens(script) && !opens(bundle) && !opens(L"C:\\wxe open me.app\\"));
    CHECK(opens(L"C:\\Windows") && opens(text));
    ExitProcess(42);
}
static unsigned result(Handle process) {
    unsigned code = 0;
    CHECK(process && !WaitForSingleObject(process, 20000) && GetExitCodeProcess(process, &code) && CloseHandle(process));
    return code;
}
void mainCRTStartup(void) {
    static wchar_t self[300], command[400];
    if (find(GetCommandLineW(), L"--opened")) // "%1" and %% are filled in, %* is empty
        ExitProcess(find(GetCommandLineW(), L"--opened \"C:\\wxe open me.wxedoc\" 5% []") ? 42 : 3);
    if (find(GetCommandLineW(), L"--limited")) limited();
    CHECK(CoInitializeEx(0, 2) >= 0);
    make(text, "Opened by a Windows program.\r\n");
    if (find(GetCommandLineW(), L" show")) {
        CHECK(ShellExecuteW(0, L"open", text, 0, 0, 1) > 32);
        CHECK(ShellExecuteW(0, 0, L"C:\\Windows", 0, 0, 1) > 32);
        ExitProcess(0);
    }
    const unsigned length = GetModuleFileNameW(0, self, 300);
    CHECK(length && length < 300);
    unsigned n = 0;
    command[n++] = '"';
    for (unsigned i = 0; i < length; ++i) command[n++] = self[i];
    for (const wchar_t *p = L"\" --opened \"%1\" 5%% [%*]"; *p;) command[n++] = *p++;
    set(L"Software\\Classes\\.wxedoc", L"wxe.test.document");
    set(L"Software\\Classes\\wxe.test.document\\shell\\open\\command", command);
    make(document, "x");
    make(batch, "@exit /b %1\r\n");

    Info info = {.size = sizeof info, .mask = 0x40, .file = document, .show = 1};
    CHECK(ShellExecuteExW(&info) && info.instance > 32 && result(info.process) == 42);
    info = (Info){.size = sizeof info, .mask = 0x40, .file = "C:\\wxe open me.wxedoc", .show = 1};
    CHECK(ShellExecuteExA(&info) && result(info.process) == 42);
    // A name without a folder counts from the folder of the call.
    info = (Info){.size = sizeof info, .mask = 0x40, .file = L"wxe open me.wxedoc", .directory = L"C:\\", .show = 1};
    CHECK(ShellExecuteExW(&info) && result(info.process) == 42);
    info = (Info){.size = sizeof info, .mask = 0x40, .file = batch, .parameters = L"7", .show = 1};
    CHECK(ShellExecuteExW(&info) && result(info.process) == 7);
    // So does the name of a program, which starts with that folder as its own.
    CreateDirectoryW(L"C:\\wxe folder", 0);
    CHECK(CopyFileW(self, L"C:\\wxe folder\\wxe here.exe", 0));
    info = (Info){.size = sizeof info, .mask = 0x40, .file = L"wxe here.exe", .parameters = L"--opened", .directory = L"C:\\wxe folder", .show = 1};
    CHECK(ShellExecuteExW(&info));
    // .NET waits with a copy of the handle. Each of both can go first.
    Handle copy = 0, second = 0;
    CHECK(DuplicateHandle((Handle)-1, info.process, (Handle)-1, &copy, 0, 0, 2) && copy && copy != info.process);
    CHECK(CloseHandle(info.process) && DuplicateHandle((Handle)-1, copy, (Handle)-1, &second, 0, 0, 3) && second);
    // The new handle may get the number of the one that this call closed.
    CHECK(copy == second || !CloseHandle(copy));
    CHECK(result(second) == 3);
    info = (Info){.size = sizeof info, .mask = 0x40, .file = "\"wxe folder\\wxe here.exe\"", .parameters = "--opened", .directory = "C:\\", .show = 1};
    CHECK(ShellExecuteExA(&info) && result(info.process) == 3);
    info = (Info){.size = sizeof info, .mask = 0x40, .file = L"wxe here.exe", .directory = L"C:\\", .show = 1};
    CHECK(!ShellExecuteExW(&info) && GetLastError() == 2 && info.instance == 2);
    CHECK(DeleteFileW(L"C:\\wxe folder\\wxe here.exe") && RemoveDirectoryW(L"C:\\wxe folder"));
    // SEE_MASK_IDLIST: the list counts and the name does not.
    info = (Info){.size = sizeof info, .mask = 0x44, .file = L"C:\\nothing.exe", .show = 1};
    CHECK(!SHParseDisplayName(document, 0, &info.list, 0, 0));
    CHECK(ShellExecuteExW(&info) && result(info.process) == 42);

    info = (Info){.size = sizeof info, .mask = 0x40, .file = L"C:\\wxe missing.wxedoc", .show = 1};
    CHECK(!ShellExecuteExW(&info) && GetLastError() == 2 && info.instance == 2 && !info.process);
    info = (Info){.size = sizeof info, .mask = 0x44, .show = 1};
    CHECK(!ShellExecuteExW(&info) && info.instance <= 32);

    if (find(GetCommandLineW(), L" limits")) { // opens a window, so only on request
        static wchar_t line[400];
        struct { unsigned size; void *text[3]; unsigned number[8]; uint16_t show, more; void *data; Handle standard[3]; } startup = {0};
        struct { Handle process, thread; unsigned pid, tid; } child;
        Handle own, token;
        startup.size = sizeof(void *) == 4 ? 68 : 104;
        make(script, "echo no\n");
        CreateDirectoryW(bundle, 0);
        n = 0;
        line[n++] = '"';
        for (unsigned i = 0; i < length; ++i) line[n++] = self[i];
        for (const wchar_t *p = L"\" --limited"; *p;) line[n++] = *p++;
        CHECK(OpenProcessToken((Handle)-1, 0xf01ff, &own));
        CHECK(CreateRestrictedToken(own, 4, 0, 0, 0, 0, 0, 0, &token)); // LUA_TOKEN
        CHECK(CreateProcessAsUserW(token, self, line, 0, 0, 0, 0, 0, 0, &startup, &child));
        const unsigned code = result(child.process);
        if (code != 42) ExitProcess(1000 + code);
        CHECK(DeleteFileW(script) && RemoveDirectoryW(bundle));
    }
    CHECK(!RegDeleteTreeW(USER, L"Software\\Classes\\.wxedoc"));
    CHECK(!RegDeleteTreeW(USER, L"Software\\Classes\\wxe.test.document"));
    CHECK(DeleteFileW(document) && DeleteFileW(batch));
    ExitProcess(0);
}
