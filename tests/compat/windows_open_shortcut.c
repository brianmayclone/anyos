// SPDX-License-Identifier: MIT
// ShellExecute and explorer.exe start the program of a shortcut with its
// arguments and folder. Exit code 0, or the number of the line that failed.
#include <stddef.h>
#include <stdint.h>
#define API(type) __declspec(dllimport) type __stdcall
typedef uintptr_t Handle;
typedef struct { uint8_t b[16]; } Guid;
typedef struct {
    unsigned size, mask;
    Handle owner;
    const void *verb, *file, *parameters, *directory;
    int show;
    Handle instance, list, name, key;
    unsigned hot;
    Handle icon, process;
} Info;
typedef struct { unsigned size; void *text[3]; unsigned number[8]; uint16_t show, more; void *data; Handle standard[3]; } Startup;
typedef struct { Handle process, thread; unsigned pid, tid; } Child;
API(int) ShellExecuteExW(Info *);
API(int) ShellExecuteExA(Info *);
API(int) CreateProcessW(const wchar_t *, wchar_t *, void *, void *, int, unsigned, void *, const wchar_t *, Startup *, Child *);
API(unsigned) WaitForSingleObject(Handle, unsigned);
API(int) GetExitCodeProcess(Handle, unsigned *);
API(int) CloseHandle(Handle);
API(unsigned) GetModuleFileNameW(Handle, wchar_t *, unsigned);
API(wchar_t *) GetCommandLineW(void);
API(unsigned) GetCurrentDirectoryW(unsigned, wchar_t *);
API(Handle) CreateFileW(const wchar_t *, unsigned, unsigned, void *, unsigned, unsigned, Handle);
API(int) WriteFile(Handle, const void *, unsigned, unsigned *, void *);
API(int) DeleteFileW(const wchar_t *);
API(unsigned) GetFileAttributesW(const wchar_t *);
API(unsigned) GetLastError(void);
API(void) Sleep(unsigned);
API(int) lstrcmpiW(const wchar_t *, const wchar_t *);
API(int) CoInitializeEx(void *, unsigned);
API(int) CoCreateInstance(const Guid *, void *, unsigned, const Guid *, void **);
__declspec(dllimport) __declspec(noreturn) void __stdcall ExitProcess(unsigned);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
#define METHOD(object, slot, ...) ((int (__stdcall *)(void *, __VA_ARGS__))(*(void ***)(object))[slot])
static const wchar_t shortcut[] = L"C:\\wxe test link.lnk", marker[] = L"C:\\wxe-opened.tmp";
static const Guid shell_link = {{1, 0x14, 2, [8] = 0xc0, [15] = 0x46}}, link_w = {{0xf9, 0x14, 2, [8] = 0xc0, [15] = 0x46}},
                  persist = {{0x0b, 1, [8] = 0xc0, [15] = 0x46}};

static const wchar_t *find(const wchar_t *s, const wchar_t *part) {
    for (; *s; ++s) {
        int i = 0;
        while (part[i] && s[i] == part[i]) ++i;
        if (!part[i]) return s;
    }
    return 0;
}
static void make(const wchar_t *program) {
    void *link, *file;
    CHECK(!CoCreateInstance(&shell_link, 0, 1, &link_w, &link));
    CHECK(!METHOD(link, 20, const wchar_t *)(link, program));
    CHECK(!METHOD(link, 11, const wchar_t *)(link, L"opened one"));
    CHECK(!METHOD(link, 9, const wchar_t *)(link, L"%SystemRoot%\\System32"));
    CHECK(!METHOD(link, 0, const Guid *, void **)(link, &persist, &file));
    CHECK(!METHOD(file, 6, const wchar_t *, int)(file, shortcut, 1));
}
static unsigned result(Handle process) {
    unsigned code = 0;
    CHECK(process && !WaitForSingleObject(process, 20000) && GetExitCodeProcess(process, &code) && CloseHandle(process));
    return code;
}
void mainCRTStartup(void) {
    static wchar_t self[300], folder[300];
    static wchar_t line[] = L"explorer.exe \"C:\\wxe test link.lnk\"";
    static Startup startup;
    if (find(GetCommandLineW(), L"opened one")) {
        unsigned length = GetCurrentDirectoryW(300, folder), n;
        if (length < 9 || lstrcmpiW(folder + length - 9, L"\\System32")) ExitProcess(3);
        if (find(GetCommandLineW(), L"opened one two")) ExitProcess(42);
        Handle h = CreateFileW(marker, 0x40000000, 0, 0, 2, 0, 0);
        ExitProcess(h != (Handle)-1 && WriteFile(h, "x", 1, &n, 0) ? 43 : 4);
    }
    CHECK(GetModuleFileNameW(0, self, 300) && CoInitializeEx(0, 2) >= 0);
    DeleteFileW(marker);
    make(self);

    Info info = {.size = sizeof info, .mask = 0x40, .file = shortcut, .parameters = L"two", .show = 1};
    CHECK(ShellExecuteExW(&info) && info.instance > 32 && result(info.process) == 42);
    info = (Info){.size = sizeof info, .mask = 0x40, .file = "C:\\wxe test link.lnk", .parameters = "two", .show = 1};
    CHECK(ShellExecuteExA(&info) && result(info.process) == 42);

    Child child;
    startup.size = sizeof startup;
    CHECK(CreateProcessW(L"C:\\Windows\\explorer.exe", line, 0, 0, 0, 0, 0, 0, &startup, &child));
    CHECK(result(child.process) == 1);
    for (int i = 0; i < 100 && GetFileAttributesW(marker) == ~0u; ++i) Sleep(100);
    CHECK(GetFileAttributesW(marker) != ~0u);

    make(shortcut); // leads to itself
    info = (Info){.size = sizeof info, .file = shortcut, .show = 1};
    CHECK(!ShellExecuteExW(&info) && info.instance <= 32);
    make(L"C:\\no such program.exe");
    CHECK(!ShellExecuteExW(&info) && GetLastError() == 2);
    unsigned n;
    Handle h = CreateFileW(shortcut, 0x40000000, 0, 0, 2, 0, 0);
    CHECK(h != (Handle)-1 && WriteFile(h, "damaged", 7, &n, 0) && CloseHandle(h));
    CHECK(!ShellExecuteExW(&info) && GetLastError() == 1155);
    CHECK(DeleteFileW(shortcut) && !ShellExecuteExW(&info) && GetLastError() == 2);
    ExitProcess(0);
}
