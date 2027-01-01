// SPDX-License-Identifier: MIT
// A card opened by the name of its device interface, and a wait with an event, against a kernel that exists only here.
// clang -fshort-wchar -fdeclspec -fms-extensions -Wall -Wextra -Wno-ignored-attributes
//     tests/compat/display_names.c -o build/display_names && build/display_names
#include "../../libs/libwxecore/win32/display_driver.c"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#define KIND L"#{1ca05180-a699-450a-9a0c-de4fbe3ddd89}"
#define RTX L"PCI#VEN_10DE&DEV_2B85&SUBSYS_12345678&REV_A1"
static const Card cards[] = {{{0, 2, 0}, 0x1234, 0x1111}, {{1, 0, 0}, 0x10de, 0x2b85}, {{2, 3, 1}, 0x10de, 0x2b85}};
static int opened, failed, handles, blocks, rung, no_thread;
static uint64_t heard;
uintptr_t GetProcessHeap(void) { return 1; }
void *HeapAlloc(uintptr_t heap, u32 flags, size_t bytes) { return (void)heap, (void)flags, blocks++, malloc(bytes); }
int HeapFree(uintptr_t heap, u32 flags, void *data) { return (void)heap, (void)flags, blocks--, free(data), 1; }
uintptr_t GetCurrentProcess(void) { return ~(uintptr_t)0; }
int DuplicateHandle(uintptr_t a, uintptr_t from, uintptr_t b, uintptr_t *to, u32 c, int d, u32 e) {
    (void)a, (void)b, (void)c, (void)d, (void)e;
    return from == 0x44 ? *to = 0x48, handles++, 1 : 0;
}
int CloseHandle(uintptr_t handle) { return (void)handle, handles--, 1; }
int SetEvent(uintptr_t event) { return rung += event == 0x48, 1; }
uintptr_t CreateThread(void *a, size_t b, u32 (*run)(void *), void *data, u32 c, u32 *d) {
    (void)a, (void)b, (void)c, (void)d;
    return no_thread ? 0 : (handles++, run(data), 0x50);
}
u32 wxe_display_registry(const Card *card, void *data, u32 bytes) { return (void)card, (void)data, bytes; }
u32 WxeDisplayDriver(u32 call, void *data) {
    if (call == CALL_CloseAdapter) return opened--, 0;
    if (call == CALL_WaitForSynchronizationObjectFromCpu) {
        const Waiting *w = data;
        for (u32 i = heard = 0; i < w->count; i++) heard += w->fences[i] * w->values[i];
        return w->event ? NOT_SUPPORTED : w->device == 9 ? INVALID_PARAMETER : 0;
    }
    if (call == CALL_EnumAdapters2) {
        Cards *all = data;
        for (u32 i = 0; i < 3; i++) all->list[i] = (Found){0x40 * (i + 1), {i + 7, 0}, 1, 0}, opened++;
        return all->count = 3, 0;
    }
    Question *q = data;
    const Card *card = &cards[q->adapter / 0x40 - 1];
    if (q->type == PLACE) return memcpy(q->data, card->place, q->bytes), 0;
    ((u32 *)q->data)[1] = card->vendor, ((u32 *)q->data)[2] = card->device;
    return 0;
}
static void expect(const u16 *name, u32 adapter) {
    OpenFromName open = {name, 0, {0, 0}};
    opened = 0;
    u32 status = D3DKMTOpenAdapterFromDeviceName(&open);
    int good = adapter ? !status && open.adapter == adapter && open.luid[0] == adapter / 0x40 + 6 && opened == 1
                       : status == INVALID_PARAMETER && !open.adapter && !opened;
    if (!good) failed++, printf("wrong: card %x, status %x, %d open\n", adapter, status, opened);
}
static u32 device = 1;
static void wait(uintptr_t event, u32 count, u32 status, uint64_t sum, int rings) {
    static const u32 fences[] = {3, 5};
    static const uint64_t values[] = {1ull << 40, 7};
    Waiting w = {device, count, fences, values, event, 0};
    heard = rung = 0;
    u32 got = D3DKMTWaitForSynchronizationObjectFromCpu(&w);
    if (got != status || heard != sum || rung != rings || handles || blocks)
        failed++, printf("wrong: wait %x, status %x, %d rings, %d handles, %d blocks\n", (u32)event, got, rung, handles, blocks);
}
int main(void) {
    wait(0, 2, 0, 3 * (1ull << 40) + 35, 0);
    wait(0x44, 2, 0, 3 * (1ull << 40) + 35, 1);
    wait(0x99, 2, BAD_HANDLE, 0, 0);
    wait(0x44, 0, INVALID_PARAMETER, 0, 0);
    wait(0x44, 2000, INVALID_PARAMETER, 0, 0);
    device = 9, wait(0x44, 2, INVALID_PARAMETER, 0, 0), device = 1; // A wrong fence rings nothing.
    no_thread = 1, wait(0x44, 2, NO_MEMORY, 0, 0);
    expect(L"\\\\?\\" RTX L"#4&1&0&0000" KIND, 0x80);
    expect(L"\\\\?\\pci#ven_10de&dev_2b85&subsys_12345678&rev_a1#4&2&0&0019" KIND, 0xc0);
    expect(L"\\\\?\\" RTX L"#4&0&0&0010" KIND, 0); // Another card is there.
    expect(L"\\\\?\\" RTX L"#4&1&0&0000", 0);
    expect(L"\\\\?\\" RTX, 0);
    expect(L"\\\\.\\DISPLAY1", 0);
    expect(L"", 0);
    expect(0, 0);
    puts(failed ? "FAILED" : "display names and waits: all right");
    return failed != 0;
}
