// SPDX-License-Identifier: MIT
// An x64 program with libraries on ARM64: those of the system for x64, and one
// of its own with a DllMain and a thread variable. Ends with 43.
typedef unsigned U32;
typedef unsigned long long U64;
#define IMPORT __declspec(dllimport)

IMPORT void *GetStdHandle(U32);
IMPORT int WriteFile(void *, const void *, U32, U32 *, void *);
IMPORT int ReadFile(void *, void *, U32, U32 *, void *);
IMPORT void *CreateFileW(const unsigned short *, U32, U32, void *, U32, U32, void *);
IMPORT U32 SetFilePointer(void *, int, int *, U32);
IMPORT int CloseHandle(void *);
IMPORT int DeleteFileW(const unsigned short *);
IMPORT U32 GetFileAttributesW(const unsigned short *);
IMPORT unsigned short *GetCommandLineW(void);
IMPORT U32 GetEnvironmentVariableW(const unsigned short *, unsigned short *, U32);
IMPORT int SetEnvironmentVariableW(const unsigned short *, const unsigned short *);
IMPORT void *GetModuleHandleW(const unsigned short *);
IMPORT U32 GetModuleFileNameW(void *, unsigned short *, U32);
IMPORT void *GetProcAddress(void *, const char *);
IMPORT void *LoadLibraryW(const unsigned short *);
IMPORT int FreeLibrary(void *);
IMPORT void *GetProcessHeap(void);
IMPORT void *HeapAlloc(void *, U32, U64);
IMPORT int HeapFree(void *, U32, void *);
IMPORT void SetLastError(U32);
IMPORT U32 GetLastError(void);
IMPORT void GetNativeSystemInfo(U32 *);
IMPORT void ExitProcess(U32);
IMPORT int library_attached(void);
IMPORT int library_variable(void);

int _fltused;

static int same(const unsigned short *a, const unsigned short *b) {
    while (*a && *a == *b) a++, b++;
    return *a == *b;
}

static void say(const char *text) {
    U32 size = 0, done;
    while (text[size]) size++;
    WriteFile(GetStdHandle((U32)-11), text, size, &done, 0);
}

static int file(void) {
    static const unsigned short name[] = L"C:\\test\\x64file.txt";
    char data[8] = {0};
    U32 done = 0;
    void *f = CreateFileW(name, 0xc0000000, 0, 0, 2, 0x80, 0);
    if (f == (void *)-1) return 0;
    int good = WriteFile(f, "x64 file", 8, &done, 0) && done == 8 && SetFilePointer(f, 0, 0, 0) == 0 &&
               ReadFile(f, data, 8, &done, 0) && done == 8 && data[0] == 'x' && data[7] == 'e';
    return CloseHandle(f) && good && DeleteFileW(name) && GetFileAttributesW(name) == ~0u && GetLastError() == 2;
}

static int x64_image(const unsigned char *image) {
    return *(const unsigned short *)(image + *(const U32 *)(image + 60) + 4) == 0x8664;
}

static int modules(void) {
    unsigned short path[260];
    void *system = GetModuleHandleW(L"kernel32.dll");
    if (!system || !GetModuleFileNameW(system, path, 260) || !same(path, L"C:\\Windows\\System32\\kernel32.dll")) return 0;
    if (!x64_image(system)) return 0;
    U32 (*last)(void) = (U32(*)(void))GetProcAddress(system, "GetLastError");
    SetLastError(1234);
    return last && last() == 1234 && !GetProcAddress(system, "NoSuchFunction");
}

static int later(void) {
    void *own = LoadLibraryW(L"wxe-x64plugin.dll");
    if (!own || own != GetModuleHandleW(L"wxe-x64plugin.dll")) return 20;
    int (*attached)(void) = (int (*)(void))GetProcAddress(own, "library_attached");
    int (*variable)(void) = (int (*)(void))GetProcAddress(own, "library_variable");
    if (!attached || !variable) return 21;
    if (attached() != 1 || variable() != 7) return 22;
    if (LoadLibraryW(L"wxe-x64plugin.dll") != own || attached() != 1) return 23;
    if (!FreeLibrary(own)) return 24;

    static const unsigned short named[] = L"C:\\Windows\\System32\\winmm.dll";
    unsigned short path[260];
    void *system = LoadLibraryW(named);
    if (!system || !x64_image(system)) return 25;
    if (!GetModuleFileNameW(system, path, 260) || !same(path, named)) return 26;
    if (!GetProcAddress(system, "timeGetTime")) return 27;

    SetLastError(0);
    if (LoadLibraryW(L"wxe-x64refuse.dll") || GetLastError() != 1114) return 28;
    if (LoadLibraryW(L"wxe-arm64.dll") || LoadLibraryW(L"no-such.dll")) return 29;
    return 0;
}

static int memory(void) {
    unsigned char *block = HeapAlloc(GetProcessHeap(), 8, 100000);
    if (!block || block[0] || block[99999]) return 0;
    for (U32 i = 0; i < 100000; i++) block[i] = (unsigned char)i;
    return block[99999] == (unsigned char)99999 && HeapFree(GetProcessHeap(), 0, block);
}

static int environment(void) {
    unsigned short text[64];
    return GetEnvironmentVariableW(L"PROCESSOR_ARCHITECTURE", text, 64) == 5 && same(text, L"AMD64") &&
           SetEnvironmentVariableW(L"X64TEST", L"yes") && GetEnvironmentVariableW(L"X64TEST", text, 64) == 3 && same(text, L"yes");
}

void start(void) {
    U32 info[12] = {0};
    say("wxe-x64libraries: started\r\n");
    if (library_attached() != 1) ExitProcess(1);
    if (library_variable() != 7) ExitProcess(2);
    if (!GetCommandLineW()[0]) ExitProcess(3);
    if (!modules()) ExitProcess(4);
    if (!memory()) ExitProcess(5);
    if (!environment()) ExitProcess(6);
    if (!file()) ExitProcess(7);
    GetNativeSystemInfo(info);
    if ((info[0] & 0xffff) != 9) ExitProcess(8);
    int failed = later();
    if (failed) ExitProcess(failed);
    say("wxe-x64libraries: done\r\n");
    ExitProcess(43);
}
