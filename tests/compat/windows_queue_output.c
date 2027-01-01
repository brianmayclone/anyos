// SPDX-License-Identifier: MIT
// Each operation writes a different previously untouched page of a
// private file view and the program image. Bits 1/2/4 flag file failures,
// bits 8/16/32 the same failures in the image. For WriteFile the pipe
// and mailslot use bits 64/128 (file) and 256/512 (constant image data).
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
typedef uintptr_t H;
#define API __declspec(dllimport) __stdcall
API __declspec(noreturn) void ExitProcess(U);
API U GetTempPathW(U, W *);
API U GetTempFileNameW(const W *, const W *, U, W *);
API H CreateFileW(const W *, U, U, void *, U, U, H);
API H CreateFileMappingW(H, void *, U, U, U, const W *);
API char *MapViewOfFile(H, U, U, U, H);
API int UnmapViewOfFile(const void *);
API int CloseHandle(H);
API int DeleteFileW(const W *);
API int ReadFile(H, void *, U, U *, void *);
API int WriteFile(H, const void *, U, U *, void *);
API H CreateMailslotW(const W *, U, U, void *);
API H CreateNamedPipeW(const W *, U, U, U, U, U, U, void *);
API int PeekNamedPipe(H, void *, U, U *, U *, U *);
API U GetLastError(void);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
#define INVALID ((H)-1)
// Keep initialized bytes in the program image, away from imports and
// relocations. The program itself does not touch them before the read.
__attribute__((section(".queued"))) static char image[768 * 1024] = {1, [768 * 1024 - 1] = 2};

// No imports or relocations in this read-only section. Separate the two
// sources by a full read-ahead block, even for a private file view.
enum { BLOCK = 256 * 1024 };
__attribute__((section(".source"))) static const char source[2 * BLOCK] = {
    [4096] = 'P', [BLOCK + 4096] = 'M'
};

static U send_cold(const char *data) {
    U failures = 0;
    for (U mail = 0; mail < 2; ++mail) {
        const W *name = mail ? L"\\\\.\\mailslot\\Input3161" : L"\\\\.\\pipe\\Input3161";
        H server = mail ? CreateMailslotW(name, 4, 0, 0) : CreateNamedPipeW(name, 3, 0, 1, 4096, 4096, 0, 0);
        CHECK(server != INVALID);
        H client = CreateFileW(name, mail ? 0x40000000 : 0xc0000000, mail, 0, 3, mail ? 0x80 : 0, 0);
        CHECK(client != INVALID);
        U n = 0;
        char value;
        if (!WriteFile(client, data + mail * BLOCK, 1, &n, 0)) {
            CHECK(GetLastError() == 998 && n == 0);
            failures |= 1u << mail;
        } else {
            CHECK(n == 1 && ReadFile(server, &value, 1, &n, 0) && n == 1);
            CHECK(value == (mail ? 'M' : 'P'));
        }
        CHECK(CloseHandle(client) && CloseHandle(server));
    }
    return failures;
}

static U receive(char *view) {
    U n, failures = 0;
    const W pipe[] = L"\\\\.\\pipe\\Queue3161";
    H server = CreateNamedPipeW(pipe, 3, 0, 1, 4096, 4096, 0, 0);
    CHECK(server != INVALID);
    H client = CreateFileW(pipe, 0xc0000000, 0, 0, 3, 0, 0);
    CHECK(client != INVALID && WriteFile(client, "p", 1, &n, 0) && n == 1);
    if (!PeekNamedPipe(server, view, 1, &n, 0, 0)) {
        CHECK(GetLastError() == 998);
        failures |= 1;
    } else CHECK(n == 1 && *view == 'p');
    view += 262144;
    if (!ReadFile(server, view, 1, &n, 0)) {
        CHECK(GetLastError() == 998);
        failures |= 2;
    } else CHECK(n == 1 && *view == 'p');
    CHECK(CloseHandle(client) && CloseHandle(server));
    const W mail[] = L"\\\\.\\mailslot\\Queue3161";
    server = CreateMailslotW(mail, 4, 0, 0);
    CHECK(server != INVALID);
    client = CreateFileW(mail, 0x40000000, 1, 0, 3, 0x80, 0);
    CHECK(client != INVALID && WriteFile(client, "m", 1, &n, 0) && n == 1);
    view += 262144;
    if (!ReadFile(server, view, 1, &n, 0)) {
        CHECK(GetLastError() == 998);
        failures |= 4;
    } else CHECK(n == 1 && *view == 'm');
    CHECK(CloseHandle(client) && CloseHandle(server));
    return failures;
}

void entry(void) {
    W dir[261], path[261];
    U n = GetTempPathW(261, dir);
    CHECK(n && n < 261 && GetTempFileNameW(dir, L"QUE", 0, path));
    H file = CreateFileW(path, 0xc0000000, 0, 0, 3, 0, 0);
    CHECK(file != INVALID);
    static char block[16384];
    for (U i = 0; i < 80; ++i) {
        block[0] = i == 48 ? 'P' : i == 64 ? 'M' : 0;
        CHECK(WriteFile(file, block, sizeof block, &n, 0) && n == sizeof block);
    }
    // A live writable file handle forces an eager snapshot. Reopen for
    // reading so the private view can fault pages on first access.
    CHECK(CloseHandle(file));
    file = CreateFileW(path, 0x80000000, 1, 0, 3, 0, 0);
    CHECK(file != INVALID);
    H map = CreateFileMappingW(file, 0, 8, 0, 0, 0); // PAGE_WRITECOPY
    CHECK(map);
    char *view = MapViewOfFile(map, 1, 0, 0, 0); // FILE_MAP_COPY
    CHECK(view);
    U failures = send_cold(source + 4096) << 8;
    failures |= send_cold(view + 3 * BLOCK) << 6;
    failures |= receive(view);
    CHECK(UnmapViewOfFile(view) && CloseHandle(map) && CloseHandle(file));
    CHECK(DeleteFileW(path));
    ExitProcess(failures | (receive(image + 4096) << 3));
}
