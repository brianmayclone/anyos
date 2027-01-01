// SPDX-License-Identifier: MIT
// Setup programs unpack into a new folder in the temporary folder that only
// administrators can open. Run it as an ordinary account and as an
// administrator with an own account. Exit 0, or the failing line.
typedef unsigned int u32;
typedef unsigned short u16;
#define API(type) __declspec(dllimport) type __stdcall
API(void) ExitProcess(u32);
API(u32) GetLastError(void);
API(u32) GetCurrentProcessId(void);
API(u32) GetTempPathW(u32, u16 *);
API(int) CreateDirectoryW(const u16 *, const void *);
API(int) RemoveDirectoryW(const u16 *);
API(int) DeleteFileW(const u16 *);
API(void *) CreateFileW(const u16 *, u32, u32, const void *, u32, u32, void *);
API(int) WriteFile(void *, const void *, u32, u32 *, void *);
API(int) ReadFile(void *, void *, u32, u32 *, void *);
API(int) CloseHandle(void *);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)

// Full rights for Administrators and SYSTEM, also for what is created inside
static const u32 closed[] = {0x90040001, 0, 0, 0, 20, 52 << 16 | 2, 2,
                             0x180300, 0x10000000, 0x201, 5 << 24, 32, 544,
                             0x140300, 0x10000000, 0x101, 5 << 24, 18};
static u16 folder[600], file[620];

static u32 put(u16 *to, u32 at, const u16 *text) {
    while (*text) to[at++] = *text++;
    to[at] = 0;
    return at;
}

void __stdcall start(void) {
    struct { u32 length; const void *descriptor; int inherit; } private = {sizeof private, closed, 0};
    u32 length = GetTempPathW(512, folder), number = GetCurrentProcessId(), done = 0;
    CHECK(length && length < 512);
    length = put(folder, length, L"OWP");
    for (int shift = 28; shift >= 0; shift -= 4) folder[length++] = (u16)('A' + (number >> shift & 15));
    length = put(folder, length, L".tmp");
    CHECK(CreateDirectoryW(folder, &private));
    CHECK(!CreateDirectoryW(folder, &private) && GetLastError() == 183);
    put(file, put(file, 0, folder), L"\\eula.txt");
    void *handle = CreateFileW(file, 0x40000000, 0, 0, 1, 128, 0);
    CHECK(handle != (void *)-1 && WriteFile(handle, "text", 4, &done, 0) && done == 4 && CloseHandle(handle));
    char text[8];
    handle = CreateFileW(file, 0x80000000, 1, 0, 3, 128, 0);
    CHECK(handle != (void *)-1 && ReadFile(handle, text, 8, &done, 0) && done == 4 && text[3] == 't' && CloseHandle(handle));
    CHECK(DeleteFileW(file) && RemoveDirectoryW(folder));
    ExitProcess(0);
}
