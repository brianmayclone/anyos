/* SPDX-License-Identifier: MIT
 * Link the actual PCI tables and station code to an inert host. The fixture
 * exposes the three drivers to the matcher, independent of boot policy. */
#include "host.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

struct pci_driver;
struct pci_driver *lx_driver_rtw89_8852be_driver(void);
struct pci_driver *lx_driver_rtw89_8852ce_driver(void);
struct pci_driver *lx_driver_rtw89_8922ae_driver(void);

struct pci_driver *lx_driver(int i, const char **name)
{
    static const struct {
        struct pci_driver *(*get)(void);
        const char *name;
    } drivers[] = {
        { lx_driver_rtw89_8852be_driver, "RTL8852BE" },
        { lx_driver_rtw89_8852ce_driver, "RTL8852CE" },
        { lx_driver_rtw89_8922ae_driver, "RTL8922AE" },
    };
    if ((unsigned)i >= sizeof drivers / sizeof drivers[0]) return NULL;
    if (name) *name = drivers[i].name;
    return drivers[i].get();
}

static int allocations, bars, requests;
static const char *firmware;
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
    snprintf(expected, sizeof expected, "rtw89/%s_fw%s.bin", firmware,
             requests == 0 ? "-1" : "");
    if (strcmp(name, expected)) abort();
    requests++;
    *size = 0;
    return NULL;
}
void host_frame(const uint8_t *p, uint32_t n, uint16_t mhz, int8_t dbm, bool decrypted) { abort(); }
void host_scan_done(bool aborted) { abort(); }
void host_sent(uint32_t cookie, bool ack) { abort(); }
void host_link_lost(void) { abort(); }

#define CHECK(x) do { if (!(x)) { printf("FAIL line %d: %s\n", __LINE__, #x); return 1; } } while (0)
int main(void)
{
    // A nonempty low bus range satisfies the DMA mask before pci_iomap.
    // The address is synthetic and the missing BAR prevents any device I/O.
    static _Alignas(64) uint8_t pool[4096];
    wlan_memory(pool, 0x100000, sizeof pool);
    static const struct { uint16_t id; const char *name, *firmware; } cases[] = {
        { 0xb852, "RTL8852BE", "rtw8852b" }, { 0xb85b, "RTL8852BE", "rtw8852b" },
        { 0xc852, "RTL8852CE", "rtw8852c" }, { 0x8922, "RTL8922AE", "rtw8922a" },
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
            int rc = wlan_open(&dev, NULL, mac);
            printf("%04x rc=%d BAR2=%d allocations=%d\n", dev.device, rc, bars, allocations);
            CHECK(rc == -5 && bars == 1 && requests == 2 && !allocations);
        }
        dev.vendor = 0x8086;
        CHECK(!wlan_supported(&dev));
    }
    CHECK(!wlan_supported(&(struct wlan_device){ .vendor = 0x10ec, .device = 0x8852 }));
    puts("PASS");
    return 0;
}
