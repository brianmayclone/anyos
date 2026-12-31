// SPDX-License-Identifier: MIT
// One call writes and reads more than 256 MiB, as an installer does that
// unpacks its payload from a resource. Both the Win32 and the NT functions.
typedef unsigned int u32;
typedef void *Handle;
#define OS __declspec(dllimport)
OS __declspec(noreturn) void __stdcall ExitProcess(u32);
OS Handle __stdcall CreateFileW(const unsigned short *, u32, u32, void *, u32, u32, Handle);
OS int __stdcall WriteFile(Handle, const void *, u32, u32 *, void *);
OS int __stdcall ReadFile(Handle, void *, u32, u32 *, void *);
OS int __stdcall SetFilePointerEx(Handle, long long, long long *, u32);
OS int __stdcall GetFileSizeEx(Handle, long long *);
OS int __stdcall CloseHandle(Handle);
OS void *__stdcall VirtualAlloc(void *, __SIZE_TYPE__, u32, u32);
OS u32 __stdcall NtWriteFile(Handle, Handle, void *, void *, void **, const void *, u32, const long long *, const u32 *);
OS u32 __stdcall NtReadFile(Handle, Handle, void *, void *, void **, void *, u32, const long long *, const u32 *);

enum { SIZE = (256 << 20) + 8193, WORDS = SIZE / 4 };
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
static u32 value(u32 i, u32 seed) { return (i + seed) * 2654435761u; }

static void fill(u32 *p, u32 seed) {
    for (u32 i = 0; i < WORDS; ++i) p[i] = value(i, seed);
    ((unsigned char *)p)[SIZE - 1] = (unsigned char)seed;
}
static int same(const u32 *p, u32 seed) {
    for (u32 i = 0; i < WORDS; ++i) if (p[i] != value(i, seed)) return 0;
    return ((const unsigned char *)p)[SIZE - 1] == (unsigned char)seed;
}

void mainCRTStartup(void) {
    static const unsigned short name[] = L"C:\\wxe-large-io.tmp";
    u32 *data = VirtualAlloc(0, SIZE, 0x3000, 4), done = 0;
    CHECK(data);
    // DELETE_ON_CLOSE leaves nothing behind.
    Handle file = CreateFileW(name, 0xc0000000, 0, 0, 2, 0x04000000, 0);
    CHECK(file != (Handle)-1);

    fill(data, 7);
    CHECK(WriteFile(file, data, SIZE, &done, 0) && done == SIZE);
    long long size = 0, start = 0;
    CHECK(GetFileSizeEx(file, &size) && size == SIZE);
    fill(data, 9);
    CHECK(SetFilePointerEx(file, 0, 0, 0));
    CHECK(ReadFile(file, data, SIZE, &done, 0) && done == SIZE && same(data, 7));

    void *io[2] = {0, 0};
    fill(data, 11);
    CHECK(NtWriteFile(file, 0, 0, 0, io, data, SIZE, &start, 0) == 0 && io[1] == (void *)(__SIZE_TYPE__)SIZE);
    fill(data, 13);
    CHECK(NtReadFile(file, 0, 0, 0, io, data, SIZE, &start, 0) == 0 && io[1] == (void *)(__SIZE_TYPE__)SIZE);
    CHECK(same(data, 11));
    CHECK(GetFileSizeEx(file, &size) && size == SIZE);

    // A buffer outside of the program changes nothing in the file.
    CHECK(NtWriteFile(file, 0, 0, 0, io, (void *)~(__SIZE_TYPE__)0xffff, SIZE, &start, 0) >> 30 == 3);
    CHECK(NtReadFile(file, 0, 0, 0, io, data, SIZE, &start, 0) == 0 && same(data, 11));
    CHECK(CloseHandle(file));
    ExitProcess(0);
}
