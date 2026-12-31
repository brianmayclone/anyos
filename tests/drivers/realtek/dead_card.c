/* SPDX-License-Identifier: MIT
 * Adapters whose registers read as zero or as all ones, with the DMA area of
 * the kernel. The start has to pass the ring setup and give up in time. */
#include "host.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define AREA (8u << 20) /* DMA_BYTES in drivers/network/wlan/mod.rs */
static int allocations;
static bool exhausted;
static uint64_t now = 1;
static uint8_t *registers;
void *host_alloc(size_t n) { allocations++; return calloc(1, n); }
void host_free(void *p) { if (p) allocations--; free(p); }
uint64_t host_us(void) { return now++; }
void host_pause(uint64_t us) { now += us; }
void host_log(int level, const char *text) { (void)level; exhausted |= !!strstr(text, "DMA area"); }
uint32_t host_random(void) { return 1; }
int host_config_read(int o, int n, uint32_t *v) { (void)o; (void)n; *v = 0; return 0; }
int host_config_write(int o, int n, uint32_t v) { (void)o; (void)n; (void)v; return 0; }
void *host_bar(int i) { return i == 2 ? registers : NULL; }
const uint8_t *host_firmware(const char *name, size_t *n) { (void)name; *n = 0; return NULL; }
void host_frame(const uint8_t *p, uint32_t n, uint16_t mhz, int8_t dbm, bool d) { abort(); }
void host_scan_done(bool aborted) { abort(); }
void host_sent(uint32_t cookie, bool ack) { abort(); }
void host_link_lost(bool restart) { abort(); }

int main(void)
{
    static const uint16_t ids[] = { 0xc821, 0xb822, 0xc822, 0xd723, 0x8852, 0xb851, 0xb520 };
    enum { COUNT = sizeof ids / sizeof ids[0] };
    uint8_t *area = aligned_alloc(4096, AREA);
    registers = aligned_alloc(4096, 1 << 16);
    for (int run = 0; run < 2 * COUNT; run++) {
        struct wlan_device dev = { .vendor = 0x10ec, .device = ids[run / 2] };
        uint8_t mac[6];
        uint64_t start = now;
        memset(registers, run % 2 ? 0xff : 0, 1 << 16);
        wlan_memory(area, 0x1000000, AREA);
        int rc = wlan_open(&dev, NULL, mac);
        if (!rc || exhausted || allocations || now - start > 5000000) {
            printf("FAIL %04x rc=%d allocations=%d exhausted=%d after %lu us\n",
                   dev.device, rc, allocations, exhausted, (unsigned long)(now - start));
            return 1;
        }
    }
    puts("PASS silent adapters fit the DMA area, give up within five seconds and leave nothing behind");
    return 0;
}
