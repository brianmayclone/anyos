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

/* QEMU's teaching device raises an interrupt when asked to. */
struct edu { volatile uint32_t *regs; struct ak_semaphore *seen; volatile uint32_t status; };
static void edu_interrupt(void *arg)
{
	struct edu *e = arg;
	e->status = e->regs[0x24 / 4];
	e->regs[0x64 / 4] = e->status;
	ak_up(e->seen);
}
static void interrupts_and_large_windows(void)
{
	static struct ak_pci p;
	static struct edu e;
	int found = 0;
	for (unsigned i = 0; ak_pci_at(i, &p); i++) {
		uint32_t command;
		if (p.vendor == 0x1234 && p.device == 0x11e8) {
			found |= 1;
			ak_pci_bars(&p);
			ak_pci_read(&p, 4, 2, &command);
			ak_pci_write(&p, 4, 2, command | 6);
			e.regs = ak_map_range(p.bar[0].address, 4096, AK_UNCACHED);
			e.seen = ak_semaphore_new(0);
			int irq = ak_irq_open(&p, edu_interrupt, &e);
			check(e.regs && irq > 0, "interrupt setup");
			if (!e.regs || irq <= 0)
				continue;
			int good = 0;
			for (uint32_t k = 1; k <= 200; k++) {
				e.regs[0x60 / 4] = k;
				good += ak_down(e.seen, 1000000) && e.status == k;
			}
			check(good == 200, "200 interrupts");
			ak_irq_close(&p, irq);
			e.regs[0x60 / 4] = 1;
			check(!ak_down(e.seen, 20000), "closed interrupt stays quiet");
		} else if (p.vendor == 0x1b36 && p.device == 5) {
			ak_pci_bars(&p);
			for (int i = 0; i < 6; i++) {
				uint64_t bytes = p.bar[i].bytes;
				if (bytes != 32ull << 30)
					continue;
				found |= 2;
				check(p.bar[i].address >> 32 && !(p.bar[i].address & (bytes - 1)), "32 GiB window address");
				void *end = ak_map_range(p.bar[i].address + bytes - 4096, 4096, AK_COMBINED);
				check(end != 0, "end of the 32 GiB window");
				if (end)
					ak_unmap(end, 4096);
			}
		}
	}
	check(found == 3, "both test devices");
}

/* ---- a device file, used by files_client.c ---- */

static struct ak_semaphore *guard;
static uint64_t page[2];
static int shown;
static struct ak_area *areas[16];
static unsigned files, mapped;

static void fill(int which, uint32_t value)
{
	volatile uint32_t *p = ak_ram(page[which]);
	for (int i = 0; i < 1024; i++)
		p[i] = value;
}
static void file_hold(void *file) { __sync_fetch_and_add((unsigned *)file, 1); }
static void file_close(void *file) { __sync_fetch_and_sub((unsigned *)file, 1); }
static int64_t file_ioctl(void *file, uint32_t request, uint64_t argument, int nonblock)
{
	(void)argument, (void)nonblock;
	if (request == 2)
		return *(unsigned *)file + 100 * mapped;
	if (request != 1)
		return -25;
	ak_down(guard, AK_FOREVER);
	fill(!shown, !shown + 1);
	shown = !shown;
	for (int i = 0; i < 16; i++) {
		if (areas[i])
			ak_area_revoke(areas[i]);
	}
	fill(!shown, 3);
	ak_up(guard);
	return 0;
}
static int64_t file_read(void *file, uint64_t user, size_t bytes, int nonblock)
{
	(void)file, (void)user, (void)bytes, (void)nonblock;
	return -22;
}
static int64_t file_seek(void *file, int64_t offset, int whence)
{
	(void)file, (void)offset, (void)whence;
	return -29;
}
static unsigned file_poll(void *file)
{
	(void)file;
	return 0;
}
static int64_t file_mmap(void *file, struct ak_area *area, uint64_t offset, uint64_t bytes, unsigned access,
    void **context)
{
	(void)file, (void)access;
	int64_t result = -12;
	if (offset + bytes > 65536)
		return -22;
	ak_down(guard, AK_FOREVER);
	for (int i = 0; i < 16 && result; i++) {
		if (!areas[i]) {
			areas[i] = area;
			*context = &areas[i];
			mapped++;
			result = 0;
		}
	}
	ak_up(guard);
	return result;
}
static int file_fault(void *context, uint64_t offset)
{
	ak_down(guard, AK_FOREVER);
	int ok = ak_area_page(*(struct ak_area **)context, offset, page[shown], AK_CACHED);
	ak_up(guard);
	return ok ? 0 : -14;
}
static void file_unmap(void *context)
{
	ak_down(guard, AK_FOREVER);
	*(struct ak_area **)context = 0;
	mapped--;
	ak_up(guard);
}
static const struct ak_file_ops file_ops = {
	file_hold, file_close, file_ioctl, file_read, file_seek, file_poll, file_mmap, file_fault, file_unmap, NULL,
};
static int64_t file_open(void *context, int flags, void **file)
{
	(void)flags;
	__sync_fetch_and_add((unsigned *)context, 1);
	*file = context;
	return 0;
}
static void device_file(void)
{
	guard = ak_semaphore_new(1);
	check(ak_pages_alloc(1, 0, &page[0]) && ak_pages_alloc(1, 0, &page[1]), "pages of the device");
	fill(0, 1);
	fill(1, 3);
	uint32_t other = ak_device_new("/dev/modgone", 240, 1, 0600, 0, file_open, &files, &file_ops);
	check(other && !ak_device_new("/dev/modgone", 240, 1, 0600, 0, file_open, &files, &file_ops), "names once");
	ak_device_free(other);
	check(ak_device_new("/dev/modtest", 240, 0, 0600, 0, file_open, &files, &file_ops), "device file");
	check(!ak_process(0) && !ak_interrupted() && !ak_user_present(4096, 4, 0), "no program");
}

int anyos_module_init(void)
{
	uint64_t random[2] = {0, 0};
	size_t bytes = 0;
	threads();
	memory();
	pci();
	interrupts_and_large_windows();
	device_file();
	struct ak_screen screen;
	check(ak_screen(&screen) && screen.address && screen.pitch >= screen.width * 4, "screen");
	ak_relax();
	ak_random(random, sizeof random);
	check(random[0] && random[0] != random[1], "random numbers");
	char *file = ak_file("/System/etc/modules.conf", &bytes);
	check(file && bytes > 5, "file");
	ak_free(file);
	check(!ak_file("/missing", &bytes), "missing file");
	uint64_t total, unused;
	ak_memory(&total, &unused);
	check(unused && unused < total && total > 1ull << 30, "memory size");
	char *table = ak_acpi("APIC", 0, &bytes);
	check(table && bytes > 44 && table[0] == 'A' && table[3] == 'C', "ACPI table");
	ak_free(table);
	check(!ak_acpi("APIC", 9, &bytes) && !ak_acpi("NONE", 0, &bytes), "missing ACPI table");
	check(!ak_from_user(random, (uint64_t)(uintptr_t)&failed, 4), "kernel address as user address");
	ak_log(failed ? "MODTEST FAIL" : "MODTEST PASS");
	return failed;
}
