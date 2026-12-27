// SPDX-License-Identifier: MIT
// BeginUpdateResource and its companions: a copy of this program gets new
// resources, loses some again, still runs and keeps the data behind its
// sections. Exit code 0, or the number of the line.
#include <stddef.h>
#include <stdint.h>
#define API(type) __declspec(dllimport) type __stdcall
typedef uintptr_t Handle;
API(unsigned) GetModuleFileNameW(Handle, wchar_t *, unsigned);
API(int) CopyFileW(const wchar_t *, const wchar_t *, int);
API(int) DeleteFileW(const wchar_t *);
API(Handle) CreateFileW(const wchar_t *, unsigned, unsigned, void *, unsigned, unsigned, Handle);
API(int) ReadFile(Handle, void *, unsigned, unsigned *, void *);
API(int) WriteFile(Handle, const void *, unsigned, unsigned *, void *);
API(unsigned) SetFilePointer(Handle, int, int *, unsigned);
API(unsigned) GetFileSize(Handle, unsigned *);
API(int) CloseHandle(Handle);
API(Handle) BeginUpdateResourceW(const wchar_t *, int);
API(int) UpdateResourceW(Handle, const wchar_t *, const wchar_t *, uint16_t, void *, unsigned);
API(int) UpdateResourceA(Handle, const char *, const char *, uint16_t, void *, unsigned);
API(int) EndUpdateResourceW(Handle, int);
API(Handle) LoadLibraryExW(const wchar_t *, Handle, unsigned);
API(int) FreeLibrary(Handle);
API(Handle) FindResourceExW(Handle, const wchar_t *, const wchar_t *, uint16_t);
API(unsigned) SizeofResource(Handle, Handle);
API(Handle) LoadResource(Handle, Handle);
API(void *) LockResource(Handle);
API(int) CreateProcessW(const wchar_t *, wchar_t *, void *, void *, int, unsigned, void *, const wchar_t *, void *, Handle *);
API(unsigned) WaitForSingleObject(Handle, unsigned);
API(int) GetExitCodeProcess(Handle, unsigned *);
API(unsigned) GetLastError(void);
API(void) SetLastError(unsigned);
API(const wchar_t *) GetCommandLineW(void);
__declspec(dllimport) __declspec(noreturn) void __stdcall ExitProcess(unsigned);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
#define ID(n) ((const wchar_t *)(uintptr_t)(n))
static const wchar_t path[] = L"C:\\resource-update.exe";
static uint8_t large[70000];
static wchar_t own[260], line[] = L"again run";
static unsigned startup[32];

static int holds(const wchar_t *type, const wchar_t *name, uint16_t language, unsigned size, uint8_t last) {
    Handle file = LoadLibraryExW(path, 0, 2);
    CHECK(file);
    Handle found = FindResourceExW(file, type, name, language);
    const uint8_t *data = found ? LockResource(LoadResource(file, found)) : NULL;
    int same = data && SizeofResource(file, found) == size && data[size - 1] == last;
    CHECK(FreeLibrary(file));
    return same;
}
static void runs(void) {
    Handle process[4];
    unsigned code = 0;
    startup[0] = sizeof(void *) == 8 ? 104 : 68;
    CHECK(CreateProcessW(path, line, 0, 0, 0, 0, 0, 0, startup, process));
    CHECK(!WaitForSingleObject(process[0], 20000) && GetExitCodeProcess(process[0], &code) && code == 77);
    CHECK(CloseHandle(process[0]) && CloseHandle(process[1]));
}
static int has_tail(void) {
    char tail[5];
    unsigned n;
    Handle file = CreateFileW(path, 0x80000000, 1, 0, 3, 0, 0);
    CHECK(file != (Handle)-1 && SetFilePointer(file, -4, 0, 2) != ~0u && ReadFile(file, tail, 4, &n, 0) && n == 4 && CloseHandle(file));
    return tail[0] == 'T' && tail[3] == 'L';
}
void mainCRTStartup(void) {
    const wchar_t *end = GetCommandLineW();
    unsigned n;
    while (*end) ++end;
    if (end[-1] == 'n') ExitProcess(77); // the copy
    CHECK(GetModuleFileNameW(0, own, 260) && CopyFileW(own, path, 0));
    Handle file = CreateFileW(path, 0x40000000, 0, 0, 3, 0, 0);
    CHECK(file != (Handle)-1 && SetFilePointer(file, 0, 0, 2) != ~0u && WriteFile(file, "TAIL", 4, &n, 0) && CloseHandle(file));
    // New ones, by number, by name and by "#number"
    Handle update = BeginUpdateResourceW(path, 0);
    CHECK(update && UpdateResourceW(update, ID(10), ID(7), 1033, "seven", 5));
    CHECK(UpdateResourceW(update, L"mine", L"Name", 0, "text", 4) && UpdateResourceA(update, "#10", "#8", 1031, "acht", 4));
    CHECK(EndUpdateResourceW(update, 0));
    CHECK(holds(ID(10), ID(7), 1033, 5, 'n') && holds(L"MINE", L"NAME", 0, 4, 't') && holds(ID(10), ID(8), 1031, 4, 't') && has_tail());
    runs();
    // One is replaced by much more, one goes, the others stay
    for (unsigned i = 0; i < sizeof large; ++i) large[i] = (uint8_t)i;
    update = BeginUpdateResourceW(path, 0);
    CHECK(update && UpdateResourceW(update, ID(10), ID(7), 1033, large, sizeof large) && UpdateResourceW(update, ID(10), ID(8), 1031, 0, 0));
    CHECK(!UpdateResourceW(update, ID(10), ID(99), 0, 0, 0) && EndUpdateResourceW(update, 0));
    CHECK(holds(ID(10), ID(7), 1033, sizeof large, (uint8_t)(sizeof large - 1)) && holds(L"mine", L"name", 0, 4, 't') && !holds(ID(10), ID(8), 1031, 4, 't'));
    CHECK(has_tail());
    runs();
    // Discarded, then everything replaced
    update = BeginUpdateResourceW(path, 0);
    CHECK(update && UpdateResourceW(update, ID(10), ID(7), 1033, "x", 1) && EndUpdateResourceW(update, 1));
    CHECK(holds(ID(10), ID(7), 1033, sizeof large, (uint8_t)(sizeof large - 1)));
    update = BeginUpdateResourceW(path, 1);
    CHECK(update && UpdateResourceW(update, ID(16), ID(1), 0, "only", 4) && EndUpdateResourceW(update, 0));
    CHECK(holds(ID(16), ID(1), 0, 4, 'y') && !holds(L"mine", L"name", 0, 4, 't') && has_tail());
    runs();
    // No program, no file
    file = CreateFileW(L"C:\\resource-update.txt", 0x40000000, 0, 0, 2, 0, 0);
    CHECK(file != (Handle)-1 && WriteFile(file, large, 1000, &n, 0) && CloseHandle(file));
    SetLastError(0);
    CHECK(!BeginUpdateResourceW(L"C:\\resource-update.txt", 0) && GetLastError() == 193);
    CHECK(!BeginUpdateResourceW(L"C:\\no-such-file.exe", 0) && GetLastError() == 2);
    CHECK(DeleteFileW(L"C:\\resource-update.txt") && DeleteFileW(path));
    ExitProcess(0);
}
