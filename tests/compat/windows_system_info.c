// SPDX-License-Identifier: MIT
// NtQuerySystemInformation: basic information, processor times and the process
// list with this process and its threads. PE32 and PE32+.
#include <stdint.h>
#include <stddef.h>
typedef uint32_t U;
typedef uint16_t W;
typedef uintptr_t H;
#define API __declspec(dllimport) __stdcall
API void ExitProcess(U);
API U GetCurrentProcessId(void);
API U GetCurrentThreadId(void);
API U NtQuerySystemInformation(U, void *, U, U *);
API H CreateThread(void *, size_t, U(__stdcall *)(void *), void *, U, U *);
API void Sleep(U);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
static U __stdcall idle(void *arg) {
    (void)arg;
    Sleep(60000);
    return 0;
}
void mainCRTStartup(void) {
    enum { P = sizeof(void *), BASIC = P == 4 ? 44 : 64, PROCESS = P == 4 ? 184 : 256, THREAD = P == 4 ? 64 : 80 };
    static __declspec(align(8)) unsigned char data[262144];
    U need = 0, worker = 0, *u = (U *)data;
    CHECK(NtQuerySystemInformation(0, data, BASIC - 4, &need) == 0xc0000004 && need == BASIC);
    CHECK(!NtQuerySystemInformation(0, data, BASIC, &need) && u[2] == 4096 && u[3] && u[6] == 65536 && data[P == 4 ? 40 : 56]);
    CHECK(CreateThread(0, 0, idle, 0, 0, &worker));
    CHECK(NtQuerySystemInformation(5, 0, 0, &need) == 0xc0000004 && need >= PROCESS + 2 * THREAD);
    CHECK(!NtQuerySystemInformation(5, data, sizeof data, &need));
    int own = 0, main_thread = 0, second = 0;
    for (unsigned char *p = data;;) {
        U next = *(U *)p, threads = *(U *)(p + 4);
        const uintptr_t *ids = (const uintptr_t *)(p + (P == 4 ? 68 : 80));
        const W *name = *(const W *const *)(p + (P == 4 ? 60 : 64));
        U length = *(W *)(p + 56);
        CHECK(threads && p + PROCESS + threads * THREAD <= data + need && length && !name[length / 2]);
        if (ids[0] == GetCurrentProcessId()) {
            ++own;
            CHECK(*(uint64_t *)(p + 32) && name[length / 2 - 1] == 'e'); // Creation time, .exe
            for (U i = 0; i < threads; ++i) {
                const uintptr_t *t = (const uintptr_t *)(p + PROCESS + i * THREAD + (P == 4 ? 32 : 40));
                CHECK(t[0] == ids[0]);
                main_thread += t[1] == GetCurrentThreadId();
                second += t[1] == worker;
            }
        }
        if (!next) break;
        p += next;
    }
    CHECK(own == 1 && main_thread == 1 && second == 1);
    // Times of every processor, which os.cpus() of Node.js reads. Idle time is part of kernel time.
    U count = 0;
    CHECK(!NtQuerySystemInformation(0, data, BASIC, &need) && (count = data[P == 4 ? 40 : 56]) && count <= 64);
    CHECK(NtQuerySystemInformation(8, data, 47, &need) == 0xc0000004 && need == 48 * count);
    CHECK(!NtQuerySystemInformation(8, data, 48 * count, &need) && need == 48 * count);
    uint64_t *times = (uint64_t *)data, all = 0;
    for (U i = 0; i < count; ++i) {
        CHECK(times[6 * i + 1] >= times[6 * i]);
        all += times[6 * i + 1] + times[6 * i + 2];
    }
    CHECK(all);
    CHECK(NtQuerySystemInformation(0x7fff, data, sizeof data, &need) == 0xc0000003);
    ExitProcess(0);
}
