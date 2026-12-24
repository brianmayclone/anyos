// SPDX-License-Identifier: MIT
// Working set, processor time, performance figures, power requests, restart
// registration, waiting with a limit, and socket addresses as text.
// Exit code 0 or the number of the first failed check.
#include <stdint.h>
typedef uint32_t U;
typedef uintptr_t H;
typedef uint16_t W;
#define I __declspec(dllimport)
#define CHECK(n, x) do { if (!(x)) ExitProcess(n); } while (0)
I __declspec(noreturn) void ExitProcess(U);
I U GetLastError(void);
I int CloseHandle(H);
I H CreateEventW(void *, int, int, const W *);
I int SetEvent(H);
I H CreateNamedPipeW(const W *, U, U, U, U, U, U, void *);
I H CreateFileW(const W *, U, U, void *, U, U, H);
I int ReadFile(H, void *, U, U *, void *);
I int WriteFile(H, const void *, U, U *, void *);
I int K32EmptyWorkingSet(H);
I int QueryProcessCycleTime(H, uint64_t *);
I int K32GetPerformanceInfo(void *, U);
I H PowerCreateRequest(const void *);
I int PowerSetRequest(H, U);
I int PowerClearRequest(H, U);
I int GetOverlappedResultEx(H, void *, U *, U, int);
I U RegisterApplicationRestart(const W *, U);
I U UnregisterApplicationRestart(void);
I U GetApplicationRestartSettings(H, W *, U *, U *);
I int wcstombs_s(size_t *, char *, size_t, const W *, size_t);
I int WSAAddressToStringW(const void *, U, const void *, W *, U *);
I int WSAStringToAddressW(const W *, int, const void *, void *, int *);
I int WSAGetLastError(void);
#define SELF ((H)-1)

static int same(const W *a, const W *b) {
    while (*a && *a == *b) ++a, ++b;
    return *a == *b;
}
static int round_trip(const W *text, int family, int bytes) {
    uint8_t address[28];
    W back[72];
    int size = 28;
    U room = 72;
    return !WSAStringToAddressW(text, family, 0, address, &size) && size == bytes &&
           !WSAAddressToStringW(address, (U)size, 0, back, &room) && same(text, back);
}

void mainCRTStartup(void) {
    CHECK(1, K32EmptyWorkingSet(SELF) && !K32EmptyWorkingSet(0x7770) && GetLastError() == 6);
    uint64_t before = 0, after = 0;
    CHECK(2, QueryProcessCycleTime(SELF, &before) && !QueryProcessCycleTime(SELF, 0));
    for (volatile U i = 0; i < 300000000; ++i) {}
    CHECK(3, QueryProcessCycleTime(SELF, &after) && after > before);
    struct { U size, pad; uint64_t v[10]; U handles, processes, threads; } info = {0};
    CHECK(4, sizeof info == 104 && !K32GetPerformanceInfo(&info, 40) && K32GetPerformanceInfo(&info, sizeof info));
    CHECK(5, info.size == 104 && info.v[9] == 4096 && info.v[3] > info.v[4] && info.v[4] && info.processes);

    struct { U version, flags; const W *text; uint64_t rest[2]; } reason = {0, 1, L"test", {0}};
    H request = PowerCreateRequest(&reason);
    CHECK(10, request != SELF && PowerSetRequest(request, 1) && PowerClearRequest(request, 1));
    CHECK(11, !PowerSetRequest(request, 9) && GetLastError() == 87 && CloseHandle(request));
    CHECK(12, !PowerSetRequest(request, 1) && GetLastError() == 6);

    W line[16];
    U n = 16, flags = 0;
    CHECK(20, GetApplicationRestartSettings(SELF, line, &n, &flags) == 0x80070490);
    CHECK(21, !RegisterApplicationRestart(L"-again", 2) && !GetApplicationRestartSettings(SELF, line, &n, &flags));
    CHECK(22, n == 7 && flags == 2 && same(line, L"-again"));
    n = 3;
    CHECK(23, GetApplicationRestartSettings(SELF, line, &n, &flags) == 0x8007007a && n == 7);
    CHECK(24, !UnregisterApplicationRestart() && GetApplicationRestartSettings(SELF, line, &n, &flags) == 0x80070490);

    const W name[] = L"\\\\.\\pipe\\WxeProcessState";
    H server = CreateNamedPipeW(name, 0x40000003, 0, 1, 4096, 4096, 0, 0);
    H client = CreateFileW(name, 0xc0000000u, 0, 0, 3, 0, 0);
    uint64_t ov[4] = {0};
    char data[4];
    ov[3] = CreateEventW(0, 1, 0, 0);
    CHECK(30, server != SELF && client != SELF && ov[3]);
    CHECK(31, !ReadFile(server, data, 4, 0, ov) && GetLastError() == 997);
    CHECK(32, !GetOverlappedResultEx(server, ov, &n, 0, 0) && GetLastError() == 996);
    CHECK(33, !GetOverlappedResultEx(server, ov, &n, 50, 0) && GetLastError() == 258);
    CHECK(34, WriteFile(client, "abc", 3, &n, 0) && n == 3);
    n = 0;
    CHECK(35, GetOverlappedResultEx(server, ov, &n, 5000, 0) && n == 3 && data[2] == 'c');
    CHECK(36, CloseHandle(client) && CloseHandle(server) && CloseHandle(ov[3]));

    char text[8];
    size_t used = 0;
    CHECK(40, !wcstombs_s(&used, text, 8, L"abc", 10) && used == 4 && text[2] == 'c' && !text[3]);
    CHECK(41, !wcstombs_s(&used, 0, 0, L"abcdefgh", 0) && used == 9);
    CHECK(42, wcstombs_s(&used, text, 8, L"abcdefgh", ~(size_t)0) == 80 && used == 8 && text[6] == 'g' && !text[7]);
    CHECK(43, !wcstombs_s(&used, text, 8, L"abcdefgh", 2) && used == 3 && text[1] == 'b' && !text[2]);

    CHECK(50, round_trip(L"192.168.1.20:8080", 2, 16) && round_trip(L"10.0.0.1", 2, 16));
    CHECK(51, round_trip(L"[fe80::1%3]:443", 23, 28) && round_trip(L"::1", 23, 28) && round_trip(L"fe80::1%3", 23, 28));
    uint8_t address[28];
    int size = 28;
    CHECK(52, WSAStringToAddressW(L"1.2.3.400", 2, 0, address, &size) == -1 && WSAGetLastError() == 10022);
    CHECK(53, WSAStringToAddressW(L"1.2.3.4:70000", 2, 0, address, &size) == -1);
    size = 8;
    CHECK(54, WSAStringToAddressW(L"1.2.3.4", 2, 0, address, &size) == -1 && WSAGetLastError() == 10014 && size == 16);
    CHECK(55, !WSAStringToAddressW(L"1.2.3.4:80", 2, 0, address, &size) && address[0] == 2 && address[3] == 80 && address[7] == 4);
    n = 4;
    CHECK(56, WSAAddressToStringW(address, 16, 0, line, &n) == -1 && WSAGetLastError() == 10014 && n == 11);
    ExitProcess(0);
}
