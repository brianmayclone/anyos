/* SPDX-License-Identifier: MIT
 * Runs a compiled wireless driver against a physical PCI function through
 * Linux VFIO. Reports counts and signal levels only, never network names
 * or addresses. Usage: wlan_vfio BDF GROUP FIRMWARE_DIR [seconds] */
#include "../../../drivers/compat/linux/host.h"
#include <execinfo.h>
#include <fcntl.h>
#include <linux/vfio.h>
#include <stdio.h>
#include <stdlib.h>
#include <signal.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/mman.h>
#include <time.h>
#include <unistd.h>

static int device, verbose;
static const char *firmware;
static uint64_t config;
#ifndef STATION
static bool scanning;
static unsigned frames, beacons;
static struct { uint8_t bssid[6]; uint16_t mhz; int8_t dbm; } seen[256];
static unsigned count;
#endif

void *host_alloc(size_t n) { return calloc(1, n); }
void host_free(void *p) { free(p); }
uint64_t host_us(void) { struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t); return t.tv_sec * 1000000ull + t.tv_nsec / 1000; }
void host_pause(uint64_t us) { usleep(us); }
void host_log(int level, const char *s) { if (level <= 1 || verbose) fprintf(stderr, "[%d] %s", level, s); }
uint32_t host_random(void) { uint32_t v; return getentropy(&v, 4) ? 0 : v; }
/* Kernels without ECAM access reach only the first 256 bytes. */
int host_config_read(int o, int n, uint32_t *v) { *v = 0; if (o > 255 && !getenv("WLAN_ECAM")) return -5; return pread(device, v, n, config + o) == n ? 0 : -5; }
int host_config_write(int o, int n, uint32_t v) { if (o > 255 && !getenv("WLAN_ECAM")) return -5; return pwrite(device, &v, n, config + o) == n ? 0 : -5; }
void *host_bar(int i)
{
	struct vfio_region_info r = { .argsz = sizeof(r), .index = i };
	if (ioctl(device, VFIO_DEVICE_GET_REGION_INFO, &r)) return NULL;
	void *p = mmap(0, r.size, PROT_READ | PROT_WRITE, MAP_SHARED, device, r.offset);
	return p == MAP_FAILED ? NULL : p;
}
const uint8_t *host_firmware(const char *name, size_t *n)
{
	char path[512]; const char *base = strrchr(name, '/');
	snprintf(path, sizeof(path), "%s/%s", firmware, base ? base + 1 : name);
	FILE *f = fopen(path, "rb");
	if (!f) return NULL;
	fseek(f, 0, SEEK_END); *n = ftell(f); rewind(f);
	uint8_t *p = malloc(*n);
	if (fread(p, 1, *n, f) != *n) p = NULL;
	fclose(f);
	return p;
}
#ifndef STATION
void host_frame(const uint8_t *m, uint32_t n, uint16_t mhz, int8_t dbm, bool dec)
{
	frames++;
	if (n < 36 || (m[0] != 0x80 && m[0] != 0x50)) return;
	beacons++;
	for (unsigned i = 0; i < count; i++)
		if (!memcmp(seen[i].bssid, m + 16, 6)) return;
	if (count < 256) { memcpy(seen[count].bssid, m + 16, 6); seen[count].mhz = mhz; seen[count++].dbm = dbm; }
}
void host_scan_done(bool aborted) { scanning = false; printf("scan %s\n", aborted ? "aborted" : "complete"); }
void host_sent(uint32_t c, bool ok) { }
void host_link_lost(bool restart) { }

#endif
static void stuck(int signal) { void *at[24]; int n = backtrace(at, 24); backtrace_symbols_fd(at, n, 2); _exit(3); }

int vfio_open(const char *bdf, const char *group, const char *directory, struct wlan_device *out)
{
	verbose = getenv("WLAN_VERBOSE") != NULL;
	signal(SIGALRM, stuck); signal(SIGSEGV, stuck); signal(SIGILL, stuck);
	alarm(getenv("WLAN_ALARM") ? atoi(getenv("WLAN_ALARM")) : 60);
	char path[64]; snprintf(path, sizeof(path), "/dev/vfio/%s", group);
	firmware = directory;
	int c = open("/dev/vfio/vfio", O_RDWR), g = open(path, O_RDWR);
	if (c < 0 || g < 0 || ioctl(g, VFIO_GROUP_SET_CONTAINER, &c) || ioctl(c, VFIO_SET_IOMMU, VFIO_TYPE1v2_IOMMU)) { perror("vfio"); return -1; }
	device = ioctl(g, VFIO_GROUP_GET_DEVICE_FD, bdf);
	if (device < 0) { perror("device"); return -1; }
	ioctl(device, VFIO_DEVICE_RESET);
	size_t bytes = getenv("WLAN_DMA_KB") ? atoi(getenv("WLAN_DMA_KB")) * 1024ul : 32 << 20;
	void *area = mmap(0, bytes, PROT_READ | PROT_WRITE, MAP_SHARED | MAP_ANONYMOUS, -1, 0);
	/* Buffers above 4 GiB test the long descriptor form. */
	uint64_t bus = getenv("WLAN_HIGH_DMA") ? 0x540000000 : 0x10000000;
	struct vfio_iommu_type1_dma_map m = { .argsz = sizeof(m), .flags = 3, .vaddr = (uintptr_t)area, .iova = bus, .size = bytes };
	if (ioctl(c, VFIO_IOMMU_MAP_DMA, &m)) { perror("map"); return -1; }
	struct vfio_region_info r = { .argsz = sizeof(r), .index = VFIO_PCI_CONFIG_REGION_INDEX };
	ioctl(device, VFIO_DEVICE_GET_REGION_INFO, &r); config = r.offset;
	host_config_write(4, 2, 6);
	uint32_t id, sub, rev; host_config_read(0, 4, &id); host_config_read(0x2c, 4, &sub); host_config_read(8, 1, &rev);
	*out = (struct wlan_device){ id, id >> 16, sub, sub >> 16, rev };
	wlan_memory(area, bus, bytes);
	return 0;
}
void vfio_reset(void) { ioctl(device, VFIO_DEVICE_RESET); }

#ifndef STATION
int main(int argc, char **argv)
{
	struct wlan_device d;
	if (argc < 4) return 2;
	setvbuf(stdout, NULL, _IONBF, 0);
	if (vfio_open(argv[1], argv[2], argv[3], &d)) return 2;
	uint8_t mac[6]; uint64_t t = host_us();
	int e = wlan_open(&d, NULL, mac);
	printf("open %d after %llu ms\n", e, (unsigned long long)(host_us() - t) / 1000);
	if (!e) {
		e = wlan_scan(); printf("scan start %d\n", e);
		scanning = !e;
		for (uint64_t end = host_us() + (argc > 4 ? atoi(argv[4]) : 15) * 1000000ull; scanning && host_us() < end; usleep(500)) wlan_poll();
		if (scanning) { puts("scan timeout"); e = 1; }
		unsigned two = 0; int best = -128;
		for (unsigned i = 0; i < count; i++) { two += seen[i].mhz < 3000; if (seen[i].dbm > best) best = seen[i].dbm; }
		printf("frames %u beacons %u access points %u (2.4 GHz %u, 5 GHz %u) strongest %d dBm\n", frames, beacons, count, two, count - two, best);
		wlan_close();
	}
	vfio_reset();
	return e != 0;
}
#endif
