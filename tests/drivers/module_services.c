/* SPDX-License-Identifier: MIT
 * Guest test of the module services. Prints "MODTEST PASS" at the end. */
#include "anyos_module.h"

static int failed;
static void check(int ok, const char *what)
{
	if (!ok) {
		failed = 1;
		ak_log("MODTEST failed:");
		ak_log(what);
	}
}

static struct ak_semaphore *ping, *pong;
static volatile unsigned rounds;
static void partner(void *arg)
{
	check(arg == (void *)&rounds, "thread argument");
	uint64_t flags;
	__asm__ volatile("pushfq; popq %0" : "=r"(flags));
	check(flags >> 9 & 1, "threads start with interrupts on");
	for (int i = 0; i < 1000; i++) {
		ak_down(ping, AK_FOREVER);
		rounds++;
		ak_up(pong);
	}
}

static void threads(void)
{
	ping = ak_semaphore_new(0);
	pong = ak_semaphore_new(0);
	check(ak_thread(partner, (void *)&rounds), "thread start");
	int taken = 1;
	for (int i = 0; i < 1000 && taken; i++) {
		ak_up(ping);
		taken = ak_down(pong, 1000000);
	}
	check(taken && rounds == 1000, "1000 handovers");
	check(!ak_try_down(pong), "empty semaphore");
	uint64_t start = ak_time_ns();
	check(!ak_down(pong, 20000), "timeout result");
	uint64_t took = ak_time_ns() - start;
	check(took >= 18000000 && took < 500000000, "timeout duration");
	start = ak_time_ns();
	ak_sleep_us(5500);
	check(ak_time_ns() - start >= 5500000, "sleep duration");
	start = ak_time_ns();
	ak_spin_us(300);
	check(ak_time_ns() - start >= 300000, "spin duration");
	check(ak_thread_id() != 0, "thread id");
	check(ak_cpu() < ak_cpus() && ak_cpu_hz() > 100000000, "processor data");
	check(ak_calendar_us() > 1700000000000000, "calendar");
}

static void memory(void)
{
	uint64_t pages[64], run;
	unsigned char *heap = ak_alloc(100000);
	check(heap && !((uintptr_t)heap & 15) && !heap[99999], "heap");
	ak_free(heap);
	check(!ak_alloc(SIZE_MAX), "oversized heap request");
	check(ak_pages_alloc(64, 0, pages), "page list");
	for (int i = 0; i < 64; i++)
		*(uint64_t *)ak_ram(pages[i]) = i;
	void *old = 0;
	for (int caching = AK_CACHED; caching <= AK_UNCACHED; caching++) {
		unsigned char *map = ak_map_pages(pages, 64, caching);
		int same = map != 0;
		for (int i = 0; same && i < 64; i++)
			same = *(uint64_t *)(map + i * 4096) == (uint64_t)i &&
			       ak_physical(map + i * 4096 + 5) == pages[i] + 5;
		check(same, "mapped page list");
		check(!old || old == map, "address range reuse");
		old = map;
		ak_unmap(map, 64 * 4096);
		check(!ak_physical(map), "unmapped range");
	}
	ak_pages_free(64, 0, pages);
	check(ak_pages_alloc(300, AK_PAGES_RUN, &run), "contiguous pages");
	check(ak_physical(ak_ram(run)) == run, "physical address of RAM");
	unsigned char *map = ak_map_range(run + 100, 300 * 4096 - 100, AK_COMBINED);
	check(map && ak_physical(map) == run + 100, "range with offset");
	ak_unmap(map, 300 * 4096 - 100);
	ak_pages_free(300, AK_PAGES_RUN, &run);
}

static void pci(void)
{
	struct ak_pci p;
	int vga = 0;
	uint32_t id, narrow;
	for (unsigned i = 0; ak_pci_at(i, &p); i++) {
		check(ak_pci_read(&p, 0, 4, &id) &&
		      id == ((uint32_t)p.device << 16 | p.vendor), "PCI identity");
		check(ak_pci_read(&p, 2, 2, &narrow) && narrow == p.device, "narrow read");
		check(!ak_pci_read(&p, 1, 4, &narrow), "unaligned read");
		if (p.vendor == 0x1234 && p.device == 0x1111) {
			vga = 1;
			ak_pci_bars(&p);
			/* Bochs registers: the identity is 0xb0c0 and up. */
			check(p.bar[0].bytes >= 1 << 20 && p.bar[2].bytes == 4096, "BAR sizes");
			volatile uint16_t *r = ak_map_range(p.bar[2].address, 4096, AK_UNCACHED);
			check(r && (r[0x500 / 2] & 0xfff0) == 0xb0c0, "device registers");
			ak_unmap((void *)r, 4096);
		}
	}
	check(vga, "standard VGA device");
}

int anyos_module_init(void)
{
	uint64_t random[2] = {0, 0};
	size_t bytes = 0;
	threads();
	memory();
	pci();
	struct ak_screen screen;
	check(ak_screen(&screen) && screen.address && screen.pitch >= screen.width * 4, "screen");
	ak_relax();
	ak_random(random, sizeof random);
	check(random[0] && random[0] != random[1], "random numbers");
	char *file = ak_file("/System/etc/modules.conf", &bytes);
	check(file && bytes > 5, "file");
	ak_free(file);
	check(!ak_file("/missing", &bytes), "missing file");
	check(!ak_from_user(random, (uint64_t)(uintptr_t)&failed, 4), "kernel address as user address");
	ak_log(failed ? "MODTEST FAIL" : "MODTEST PASS");
	return failed;
}
