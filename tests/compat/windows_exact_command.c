// SPDX-License-Identifier: MIT
// A new process sees the command line of CreateProcess unchanged: spaces at
// the end and between the words, needless quotes and a first word of the
// creator's choice. The shell puts the path in quotes and a space behind it,
// also without arguments. The setup of Citrix Workspace relies on that.
typedef unsigned int u32;
typedef unsigned short u16;
typedef __SIZE_TYPE__ Handle;
#define OS __declspec(dllimport)
OS __declspec(noreturn) void __stdcall ExitProcess(u32);
OS const u16 *__stdcall GetCommandLineW(void);
OS u32 __stdcall GetModuleFileNameW(Handle, u16 *, u32);
OS int __stdcall SetEnvironmentVariableW(const u16 *, const u16 *);
OS u32 __stdcall GetEnvironmentVariableW(const u16 *, u16 *, u32);
OS int __stdcall CreateProcessW(const u16 *, u16 *, void *, void *, int, u32, void *, const u16 *, void *, void *);
OS u32 __stdcall WaitForSingleObject(Handle, u32);
OS int __stdcall GetExitCodeProcess(Handle, u32 *);
OS int __stdcall CloseHandle(Handle);
OS int __stdcall ShellExecuteExW(void *);

static u16 image[512], line[2048];
static u32 used;
static void add(const u16 *text) { while (*text) line[used++] = *text++; line[used] = 0; }

// Never 0 or 1, and never a code of the loader for a program that failed.
static u32 digest(const u16 *text) {
    u32 h = 2166136261u;
    for (; *text; ++text) h = (h ^ *text) * 16777619u;
    return 0x1000000 | (h & 0xffffff);
}
static void run(u32 number, int named, const u16 *before, int path, const u16 *after) {
    struct { u32 size; Handle names[3]; u32 numbers[8]; u16 show, more; Handle rest[4]; } startup = {.size = sizeof startup};
    struct { Handle process, thread; u32 ids[2]; } child;
    used = 0;
    add(before);
    if (path) add(image);
    add(after);
    u32 wanted = digest(line), code = 0;
    if (!CreateProcessW(named ? image : 0, line, 0, 0, 0, 0, 0, 0, &startup, &child)) ExitProcess(number);
    WaitForSingleObject(child.process, 0xffffffff);
    if (!GetExitCodeProcess(child.process, &code) || code != wanted) ExitProcess(number + 1);
    CloseHandle(child.process);
    CloseHandle(child.thread);
}
static void shell(u32 number, const u16 *parameters) {
    struct { u32 size, mask; Handle window; const u16 *verb, *file, *parameters, *directory; int show;
             Handle instance, list; const u16 *class; Handle key; u32 hot; Handle icon, process; }
        info = {.size = sizeof info, .mask = 0x40, .file = image, .parameters = parameters, .show = 1};
    used = 0;
    add(L"\"");
    add(image);
    add(L"\" ");
    if (parameters) add(parameters);
    u32 code = 0;
    if (!ShellExecuteExW(&info) || !info.process) ExitProcess(number);
    WaitForSingleObject(info.process, 0xffffffff);
    if (!GetExitCodeProcess(info.process, &code) || code != digest(line)) ExitProcess(number + 1);
    CloseHandle(info.process);
}
void mainCRTStartup(void) {
    static const u16 marker[] = L"WXE_EXACT_COMMAND";
    u16 value[4];
    if (GetEnvironmentVariableW(marker, value, 4)) ExitProcess(digest(GetCommandLineW()));
    SetEnvironmentVariableW(marker, L"1");
    GetModuleFileNameW(0, image, 512);
    run(10, 0, L"", 1, L" ");
    run(12, 1, L"", 1, L" ");
    run(14, 0, L"\"", 1, L"\"");
    run(16, 0, L"\"", 1, L"\"   one  \"two three\"\t ");
    run(18, 1, L"another name  /x ", 0, L"");
    run(20, 0, L"", 1, L"");
    shell(22, 0);
    shell(24, L"/one \"two three\"");
    ExitProcess(0);
}
