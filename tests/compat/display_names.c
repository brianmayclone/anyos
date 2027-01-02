// SPDX-License-Identifier: MIT
// A card opened by the name of its device interface, against a kernel that exists only here.
// clang -fshort-wchar -fdeclspec -fms-extensions -Wall -Wextra -Wno-ignored-attributes
//     tests/compat/display_names.c -o build/display_names && build/display_names
#include "../../libs/libwxecore/win32/display_driver.c"
#include <stdio.h>
#include <string.h>
#define KIND L"#{1ca05180-a699-450a-9a0c-de4fbe3ddd89}"
#define RTX L"PCI#VEN_10DE&DEV_2B85&SUBSYS_12345678&REV_A1"
static const Card cards[] = {{{0, 2, 0}, 0x1234, 0x1111}, {{1, 0, 0}, 0x10de, 0x2b85}, {{2, 3, 1}, 0x10de, 0x2b85}};
static int opened, failed;
u32 wxe_display_registry(const Card *card, void *data, u32 bytes) { return (void)card, (void)data, bytes; }
u32 wxe_display_library(const Card *card, u32 type, void *data, u32 bytes, const void *caller) { return (void)caller, (void)card, (void)type, (void)data, bytes; }
u32 WxeDisplayDriver(u32 call, void *data) {
    if (call == CALL_CloseAdapter) return opened--, 0;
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
int main(void) {
    expect(L"\\\\?\\" RTX L"#4&1&0&0000" KIND, 0x80);
    expect(L"\\\\?\\pci#ven_10de&dev_2b85&subsys_12345678&rev_a1#4&2&0&0019" KIND, 0xc0);
    expect(L"\\\\?\\" RTX L"#4&0&0&0010" KIND, 0); // Another card is there.
    expect(L"\\\\?\\" RTX L"#4&1&0&0000", 0);
    expect(L"\\\\?\\" RTX, 0);
    expect(L"\\\\.\\DISPLAY1", 0);
    expect(L"", 0);
    expect(0, 0);
    puts(failed ? "FAILED" : "display names: all right");
    return failed != 0;
}
