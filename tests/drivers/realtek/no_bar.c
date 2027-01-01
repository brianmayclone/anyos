/* SPDX-License-Identifier: MIT
 * Link the actual PCI tables and station code to an inert host. The fixture
 * uses the system registry without starting the boot policy. */
#include "host.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static int allocations, bars, requests;
static const char *firmware;
static bool numbered; /* asks for the numbered file format first */
static uint64_t now;
void *host_alloc(size_t n) {
    void *p = calloc(1, n);
    if (p) allocations++;
    return p;
}
void host_free(void *p) { if (p) allocations--; free(p); }
uint64_t host_us(void) { return now++; }
void host_pause(uint64_t us) { now += us; }
void host_log(int level, const char *text) { (void)level; (void)text; }
uint32_t host_random(void) { return 1; }
int host_config_read(int offset, int size, uint32_t *value) { *value = 0; return -5; }
int host_config_write(int offset, int size, uint32_t value) { return -5; }
void *host_bar(int index) { if (index == 2) bars++; return NULL; }
const uint8_t *host_firmware(const char *name, size_t *size)
{
    char expected[64];
    snprintf(expected, sizeof expected, "%s_fw%s.bin", firmware,
             requests == 0 && numbered ? "-1" : "");
    if (strcmp(name, expected)) abort();
    requests++;
    *size = 0;
    return NULL;
}
void host_frame(const uint8_t *p, uint32_t n, uint16_t mhz, int8_t dbm, bool decrypted) { abort(); }
void host_scan_done(bool aborted) { abort(); }
void host_sent(uint32_t cookie, bool ack) { abort(); }
void host_link_lost(bool restart) { abort(); }

#define CHECK(x) do { if (!(x)) { printf("FAIL line %d: %s\n", __LINE__, #x); return 1; } } while (0)
int main(void)
{
    // A nonempty low bus range satisfies the DMA mask before pci_iomap.
    // The address is synthetic and the missing BAR prevents any device I/O.
    static _Alignas(64) uint8_t pool[4096];
    wlan_memory(pool, 0x100000, sizeof pool);
    static const struct { uint16_t id; const char *name, *firmware; } cases[] = {
        { 0xb852, "RTL8852BE", "rtw89/rtw8852b" }, { 0xb85b, "RTL8852BE", "rtw89/rtw8852b" },
        { 0xc852, "RTL8852CE", "rtw89/rtw8852c" }, { 0x8922, "RTL8922AE", "rtw89/rtw8922a" },
        { 0xb821, "RTL8821CE", "rtw88/rtw8821c" }, { 0xc821, "RTL8821CE", "rtw88/rtw8821c" },
        { 0xb822, "RTL8822BE", "rtw88/rtw8822b" }, { 0xc822, "RTL8822CE", "rtw88/rtw8822c" },
        { 0xc82f, "RTL8822CE", "rtw88/rtw8822c" }, { 0xd723, "RTL8723DE", "rtw88/rtw8723d" },
        { 0x8852, "RTL8852AE", "rtw89/rtw8852a" }, { 0xa85a, "RTL8852AE", "rtw89/rtw8852a" },
        { 0xb851, "RTL8851BE", "rtw89/rtw8851b" }, { 0xb520, "RTL8852BTE", "rtw89/rtw8852bt" },
    };
    for (unsigned i = 0; i < sizeof cases / sizeof cases[0]; i++) {
        struct wlan_device dev = { .vendor = 0x10ec, .device = cases[i].id };
        const char *name = wlan_supported(&dev);
        CHECK(name && !strcmp(name, cases[i].name));
        dev.subsystem_vendor = 0x1234;
        dev.subsystem_device = 0x5678;
        name = wlan_supported(&dev);
        CHECK(name && !strcmp(name, cases[i].name));
        uint8_t mac[6] = {0};
        for (int attempt = 0; attempt < 2; attempt++) {
            firmware = cases[i].firmware;
            bars = requests = 0;
            char word[32];
            snprintf(word, sizeof word, "%s ", firmware);
            numbered = !strstr("rtw88/rtw8821c rtw88/rtw8822b rtw88/rtw8822c rtw88/rtw8723d rtw89/rtw8852a rtw89/rtw8851b rtw89/rtw8852bt ", word);
            int rc = wlan_open(&dev, NULL, mac);
            printf("%04x rc=%d BAR2=%d allocations=%d\n", dev.device, rc, bars, allocations);
            bool newer = firmware[4] == '9';
            CHECK(rc == (newer ? -5 : -12) && bars == 1 && requests == (numbered ? 2 : 1) && !allocations);
        }
        dev.vendor = 0x8086;
        CHECK(!wlan_supported(&dev));
    }
    CHECK(!wlan_supported(&(struct wlan_device){ .vendor = 0x10ec, .device = 0x8853 }));
    puts("PASS");
    return 0;
}
