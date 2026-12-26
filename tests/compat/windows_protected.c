// SPDX-License-Identifier: MIT
// CREATE_PROTECTED_PROCESS. Only a program that Microsoft signed for this runs
// so, and then others, its creator too, cannot reach into it. PE32+ only.
// .NET Framework 4.8 has such a program, the worker of ngen. Without it only the
// refusals are checked (exit code 2).
#include <stdint.h>
#include <stddef.h>
typedef uint32_t U;
typedef uint16_t W;
typedef uintptr_t H;
#define API __declspec(dllimport) __stdcall
API void ExitProcess(U);
API U GetLastError(void);
API U GetModuleFileNameW(H, W *, U);
API int CreateProcessW(const W *, W *, void *, void *, int, U, void *, const W *, void *, void *);
API int ReadProcessMemory(H, const void *, void *, size_t, size_t *);
API int WriteProcessMemory(H, void *, const void *, size_t, size_t *);
API void *VirtualAllocEx(H, void *, size_t, U, U);
API H CreateRemoteThread(H, void *, size_t, void *, void *, U, U *);
API H OpenProcess(U, int, U);
API H OpenThread(U, int, U);
API int DuplicateHandle(H, H, H, H *, U, int, U);
API int GetThreadContext(H, void *);
API int TerminateProcess(H, U);
API U WaitForSingleObject(H, U);
API int GetExitCodeProcess(H, U *);
API int CloseHandle(H);
API int CopyFileW(const W *, const W *, int);
API int DeleteFileW(const W *);
API H CreateFileW(const W *, U, U, void *, U, U, H);
API int SetFilePointerEx(H, int64_t, int64_t *, U);
API int ReadFile(H, void *, U, U *, void *);
API int WriteFile(H, const void *, U, U *, void *);
API U GetTempPathW(U, W *);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
#define REFUSED(x, code) CHECK(!(x) && GetLastError() == (code))
typedef struct { H process, thread; U pid, tid; } Result;
enum { SUSPENDED = 4, PROTECTED = 0x40000, NOT_SIGNED = 577, DENIED = 5 };
#define SELF ((H)-1)

static U startup[26];
static int start(const W *path, U flags, Result *out) {
    startup[0] = sizeof startup;
    return CreateProcessW(path, NULL, NULL, NULL, 0, flags, NULL, NULL, startup, out);
}
static _Alignas(16) unsigned char context[1232];
static W path[600];

void mainCRTStartup(void) {
    static const W worker[] = L"C:\\Windows\\Microsoft.NET\\Framework64\\v4.0.30319\\mscorsvw.exe";
    static const W ngen[] = L"C:\\Windows\\Microsoft.NET\\Framework64\\v4.0.30319\\ngen.exe";
    Result p;
    // This program has no signature.
    CHECK(GetModuleFileNameW(0, path, 600));
    REFUSED(start(path, PROTECTED | SUSPENDED, &p), NOT_SIGNED);
    H file = CreateFileW(worker, 0x80000000u, 7, NULL, 3, 0, 0);
    if (file == SELF) ExitProcess(2);
    CloseHandle(file);
    // Signed by Microsoft, but for nothing beyond code.
    REFUSED(start(ngen, PROTECTED | SUSPENDED, &p), NOT_SIGNED);
    // A changed copy
    static const W name[] = L"protected-test.exe";
    U n = GetTempPathW(500, path), got;
    for (U i = 0; i < sizeof name / 2; ++i) path[n + i] = name[i];
    CHECK(CopyFileW(worker, path, 0));
    file = CreateFileW(path, 0xc0000000u, 0, NULL, 3, 0, 0);
    unsigned char byte = 0;
    CHECK(file != SELF && SetFilePointerEx(file, 0x1500, NULL, 0) && ReadFile(file, &byte, 1, &got, NULL) && got == 1);
    byte ^= 1;
    CHECK(SetFilePointerEx(file, 0x1500, NULL, 0) && WriteFile(file, &byte, 1, &got, NULL) && CloseHandle(file));
    REFUSED(start(path, PROTECTED | SUSPENDED, &p), NOT_SIGNED);
    CHECK(DeleteFileW(path));

    // Without protection its creator has all rights, with it nearly none.
    U word = 0;
    CHECK(start(worker, SUSPENDED, &p));
    CHECK(VirtualAllocEx(p.process, NULL, 4096, 0x3000, 4));
    CHECK(TerminateProcess(p.process, 3) && CloseHandle(p.thread) && CloseHandle(p.process));
    CHECK(start(worker, PROTECTED | SUSPENDED, &p));
    REFUSED(ReadProcessMemory(p.process, (void *)0x140000000, &word, 4, NULL), DENIED);
    REFUSED(WriteProcessMemory(p.process, (void *)0x140000000, &word, 4, NULL), DENIED);
    REFUSED(VirtualAllocEx(p.process, NULL, 4096, 0x3000, 4), DENIED);
    REFUSED(CreateRemoteThread(p.process, NULL, 0, (void *)0x140001000, NULL, 0, NULL), DENIED);
    *(U *)(context + 48) = 0x10000b;
    CHECK(!GetThreadContext(p.thread, context));
    static const U rights[] = {0x1fffff, 0x10, 0x20, 0x8, 0x2, 0x40, 0x200, 0x400, 0x40000, 0x80000, 0x80000000u, 0x10000000};
    for (U i = 0; i < sizeof rights / 4; ++i) REFUSED(OpenProcess(rights[i], 0, p.pid), DENIED);
    static const U thread_rights[] = {0x1fffff, 0x1, 0x8, 0x10, 0x200, 0x40000};
    for (U i = 0; i < sizeof thread_rights / 4; ++i) CHECK(!OpenThread(thread_rights[i], 0, p.tid));
    // A copy of the handle has no more than the handle itself.
    H copy = 0;
    if (DuplicateHandle(SELF, p.process, SELF, &copy, 0x1fffff, 0, 0))
        REFUSED(ReadProcessMemory(copy, (void *)0x140000000, &word, 4, NULL), DENIED);
    // Wait, ask and end stay.
    H limited = OpenProcess(0x101001, 0, p.pid);
    CHECK(limited && WaitForSingleObject(limited, 0) == 258);
    CHECK(TerminateProcess(limited, 9) && WaitForSingleObject(p.process, 10000) == 0);
    CHECK(GetExitCodeProcess(p.process, &word) && word == 9);
    ExitProcess(0);
}
