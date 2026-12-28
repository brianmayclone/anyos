// SPDX-License-Identifier: MIT
// CallNamedPipe, and small functions that programs around it use.
#include <stdint.h>
#define API(type) __declspec(dllimport) type __stdcall
typedef uint32_t U;
typedef uint16_t W;
typedef uintptr_t H;
API(__declspec(noreturn) void) ExitProcess(U);
API(U) GetLastError(void);
API(int) CloseHandle(H);
API(H) CreateNamedPipeW(const W *, U, U, U, U, U, U, void *);
API(H) CreateFileW(const W *, U, U, void *, U, U, H);
API(int) ConnectNamedPipe(H, void *);
API(int) DisconnectNamedPipe(H);
API(H) CreateEventW(void *, int, int, const W *);
API(int) ReadFile(H, void *, U, U *, void *);
API(int) WriteFile(H, const void *, U, U *, void *);
API(int) FlushFileBuffers(H);
API(H) CreateThread(void *, uintptr_t, U(__stdcall *)(void *), void *, U, U *);
API(U) WaitForSingleObject(H, U);
API(int) CallNamedPipeW(const W *, const void *, U, void *, U, U *, U);
API(int) CallNamedPipeA(const char *, const void *, U, void *, U, U *, U);
API(int) GetNamedPipeClientComputerNameW(H, W *, U);
API(int) StrTrimW(W *, const W *);
API(int) InitializeSecurityDescriptor(void *, U);
API(int) SetSecurityDescriptorSacl(void *, int, void *, int);
API(int) GetSecurityDescriptorSacl(void *, int *, void **, int *);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)

static const W name[] = L"\\\\.\\pipe\\WXE-call-test";
static const W other[] = L"\\\\?\\pipe\\WXE-call-test"; // the same pipe
static H pipe;
static U __stdcall server(void *unused) {
    (void)unused;
    for (U i = 0; i < 3; ++i) {
        char data[8];
        U n;
        W computer[32];
        if (!ConnectNamedPipe(pipe, 0) && GetLastError() != 535) return __LINE__;
        if (!ReadFile(pipe, data, 8, &n, 0) || n != 3) return __LINE__;
        if (GetNamedPipeClientComputerNameW(pipe, computer, sizeof computer) || GetLastError() != 229) return __LINE__;
        for (U k = 0; k < n; ++k) data[k] -= 32; // upper case
        if (!WriteFile(pipe, data, n, &n, 0) || !FlushFileBuffers(pipe) || !DisconnectNamedPipe(pipe)) return __LINE__;
    }
    return 0;
}

void __stdcall start(void) {
    char out[8] = {0};
    U n = 9;
    CHECK(!CallNamedPipeW(name, "abc", 3, out, 8, &n, 100) && GetLastError() == 2 && !n);
    pipe = CreateNamedPipeW(name, 3, 6, 1, 512, 512, 0, 0);
    CHECK(pipe && pipe != UINTPTR_MAX);
    H client = CreateFileW(other, 0xc0000000, 0, 0, 3, 0, 0);
    CHECK(client != UINTPTR_MAX);
    CHECK(!CallNamedPipeW(name, "abc", 3, out, 8, &n, 1) && GetLastError() == 231); // busy, no wait
    CHECK(CloseHandle(client) && DisconnectNamedPipe(pipe));
    H thread = CreateThread(0, 0, server, 0, 0, 0);
    CHECK(CallNamedPipeW(name, "abc", 3, out, 8, &n, 5000) && n == 3 && out[0] == 'A' && out[2] == 'C');
    CHECK(CallNamedPipeA("\\\\?\\pipe\\WXE-call-test", "xyz", 3, out, 8, &n, 5000) && n == 3 && out[0] == 'X');
    CHECK(!CallNamedPipeW(name, "def", 3, out, 2, &n, 5000) && GetLastError() == 234 && n == 2 && out[1] == 'E');
    CHECK(!WaitForSingleObject(thread, 10000) && CloseHandle(pipe));

    // A request that waits ends with the handle, before CloseHandle returns.
    volatile uintptr_t request[5] = {0}; // OVERLAPPED
    H event = CreateEventW(0, 1, 0, 0);
    request[sizeof(H) == 4 ? 4 : 3] = event;
    pipe = CreateNamedPipeW(other, 0x40000003, 6, 1, 512, 512, 0, 0);
    CHECK(!ConnectNamedPipe(pipe, (void *)request) && GetLastError() == 997 && request[0] == 0x103);
    CHECK(WaitForSingleObject(event, 0) == 258 && CloseHandle(pipe));
    CHECK(request[0] != 0x103 && !WaitForSingleObject(event, 0) && CloseHandle(event));

    W text[] = L"  a b\t ", clean[] = L"ab", blank[] = L" \t";
    CHECK(StrTrimW(text, L" \t") && text[0] == 'a' && text[2] == 'b' && !text[3]);
    CHECK(!StrTrimW(clean, L" ") && clean[1] == 'b' && StrTrimW(blank, L"\t ") && !blank[0]);

    uintptr_t descriptor[5];
    U list[2] = {0x80002, 0};
    void *found = 0;
    int present = 0, inferred = 1;
    CHECK(InitializeSecurityDescriptor(descriptor, 1) && SetSecurityDescriptorSacl(descriptor, 1, list, 0));
    CHECK(GetSecurityDescriptorSacl(descriptor, &present, &found, &inferred) && present && found == list && !inferred);
    CHECK(SetSecurityDescriptorSacl(descriptor, 0, 0, 0) && GetSecurityDescriptorSacl(descriptor, &present, &found, &inferred));
    CHECK(!present);
    ExitProcess(0);
}
