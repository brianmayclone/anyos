/* SPDX-License-Identifier: MIT
 * Services a system provides to the runtime, and the station interface the
 * system uses. No Linux names appear on this side. */
#pragma once
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

/* Provided by the system. Memory from host_alloc is cleared. */
void *host_alloc(size_t bytes);
void host_free(void *);
uint64_t host_us(void);
/* Give up the processor for about this long. */
void host_pause(uint64_t us);
void host_log(int level, const char *text);
uint32_t host_random(void);
int host_config_read(int offset, int size, uint32_t *value);
int host_config_write(int offset, int size, uint32_t value);
void *host_bar(int index);
/* The caller returns the bytes with host_free. */
const uint8_t *host_firmware(const char *name, size_t *size);

/* Calls into the system. They must not start another station operation. */
void host_frame(const uint8_t *mpdu, uint32_t length, uint16_t mhz, int8_t dbm, bool decrypted);
void host_scan_done(bool aborted);
void host_sent(uint32_t cookie, bool acknowledged);
void host_link_lost(bool restart);

struct wlan_device {
	uint16_t vendor, device, subsystem_vendor, subsystem_device;
	uint8_t revision;
};
/* Name of the adapter, or NULL when no compiled driver takes it. */
const char *wlan_supported(const struct wlan_device *);
/* One physically contiguous, device visible area for all DMA. */
void wlan_memory(void *area, uint64_t bus_address, size_t bytes);
int wlan_open(const struct wlan_device *, const uint8_t mac_override[6], uint8_t mac[6]);
void wlan_close(void);
/* Runs interrupts, polling, work and timers that are due. */
void wlan_poll(void);
int wlan_scan(void);
void wlan_scan_cancel(void);

struct wlan_bss {
	uint8_t bssid[6];
	uint16_t mhz, beacon_interval;
	uint8_t dtim_period;
	uint8_t ssid[32], ssid_length;
	uint32_t basic_rates, rates; /* bits in the order 1, 2, 5.5, 11, 6, 9 ... 54 */
};
int wlan_join(const struct wlan_bss *);
int wlan_associated(uint16_t aid);
int wlan_authorized(void);
void wlan_leave(void);
int wlan_send(const uint8_t *mpdu, uint32_t length, uint32_t cookie);
