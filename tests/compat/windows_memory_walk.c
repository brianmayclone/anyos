// SPDX-License-Identifier: MIT
// VirtualQuery answers for each address below lpMaximumApplicationAddress.
// Garbage collectors walk the whole address space like this and give up at
// the first address without an answer.
#include <windows.h>
#include <stdio.h>
#include <intrin.h>

static int gaps;
static BYTE *last;
static void look(const char *what, const void *address) {
    MEMORY_BASIC_INFORMATION m;
    if (VirtualQuery(address, &m, sizeof m) == sizeof m && (BYTE *)m.BaseAddress <= (BYTE *)address && (BYTE *)m.BaseAddress + m.RegionSize > (BYTE *)address) return;
    ++gaps;
    printf("no answer for %s %p, error %lu\n", what, address, GetLastError());
}
static void walk(const char *when) {
    MEMORY_BASIC_INFORMATION m;
    int regions = 0, missing = 0;
    BYTE *hole = NULL;
    for (BYTE *p = NULL; p < last; ++regions) {
        if (VirtualQuery(p, &m, sizeof m) == sizeof m && m.RegionSize && (BYTE *)m.BaseAddress == p) {
            if (hole) printf("%s: no answer from %p to %p\n", when, hole, p), hole = NULL;
            if ((UINT_PTR)p + m.RegionSize <= (UINT_PTR)p) break;
            p += m.RegionSize;
            continue;
        }
        if (!hole) hole = p, ++missing;
        p += 4096;
        if (p - hole > 0x4000000) break;
    }
    if (hole) printf("%s: no answer from %p on\n", when, hole);
    printf("%s: %d regions, %d without an answer\n", when, regions, missing);
    gaps += missing;
}
static HANDLE ready, leave;
static DWORD WINAPI worker(void *unused) {
    int here = 0;
    (void)unused;
    look("stack of a thread", &here);
    look("TEB of a thread", NtCurrentTeb());
    SetEvent(ready);
    WaitForSingleObject(leave, INFINITE);
    return 0;
}
int main(void) {
    SYSTEM_INFO s;
    GetSystemInfo(&s);
    last = s.lpMaximumApplicationAddress;
    int here = 0;
    look("null", NULL);
    look("stack", &here);
    look("TEB", NtCurrentTeb());
    look("last address", last);
    look("shared data", (void *)0x7ffe0000);
    look("program", GetModuleHandleW(NULL));
    look("ntdll", GetModuleHandleW(L"ntdll.dll"));
    look("kernel32", GetModuleHandleW(L"kernel32.dll"));
    look("function", (void *)GetProcAddress(GetModuleHandleW(L"kernel32.dll"), "VirtualQuery"));
    walk("start");
    ready = CreateEventW(NULL, FALSE, FALSE, NULL);
    leave = CreateEventW(NULL, TRUE, FALSE, NULL);
    HANDLE t[4];
    for (int i = 0; i < 4; ++i) {
        t[i] = CreateThread(NULL, 0, worker, NULL, 0, NULL);
        WaitForSingleObject(ready, 5000);
    }
    void *reserved = VirtualAlloc(NULL, 0x200000, MEM_RESERVE, PAGE_NOACCESS);
    VirtualAlloc((BYTE *)reserved + 0x10000, 0x3000, MEM_COMMIT, PAGE_READWRITE);
    LoadLibraryW(L"d3d11.dll");
    LoadLibraryW(L"opengl32.dll");
    walk("threads and libraries");
    SetEvent(leave);
    WaitForMultipleObjects(4, t, TRUE, 5000);
    VirtualFree(reserved, 0, MEM_RELEASE);
    walk("end");
    MEMORY_BASIC_INFORMATION m;
    if (VirtualQuery((BYTE *)last + 1, &m, sizeof m)) ++gaps, printf("an answer above the last address\n");
    return gaps ? 1 : 0;
}
