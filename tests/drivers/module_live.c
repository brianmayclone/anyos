/* SPDX-License-Identifier: MIT
 * A driver for QEMU's teaching device that is loaded and unloaded while the
 * system runs. FAULT builds variants which break one rule. live_console.c
 * loads them all. */
#include "anyos_module.h"

enum { NONE, KEEPS_IRQ, KEEPS_THREAD, KEEPS_DMA, KEEPS_MEMORY, BAD_INIT, BAD_EXIT, HEAP_TABLE, NULL_POINTER };
#ifndef FAULT
#define FAULT NONE
#endif

static struct ak_pci card;
static volatile uint32_t *regs;
static struct ak_semaphore *seen, *ended;
static volatile unsigned interrupts, stop;
static unsigned users;
static uint64_t page;
static uint32_t device;
static int irq;

static void on_interrupt(void *arg)
{
	(void)arg;
	regs[0x64 / 4] = regs[0x24 / 4];
	interrupts++;
	ak_up(seen);
}
/* Raises interrupts as fast as it can, right up to the end. */
static void load(void *arg)
{
	(void)arg;
	while (!stop) {
		regs[0x60 / 4] = 1;
		ak_down(seen, 1000);
	}
	ak_up(ended);
	while (FAULT == KEEPS_THREAD)
		ak_sleep_us(100000);
}

static void file_hold(void *file) { __sync_fetch_and_add((unsigned *)file, 1); }
static void file_close(void *file) { __sync_fetch_and_sub((unsigned *)file, 1); }
static int64_t file_ioctl(void *f, uint32_t r, uint64_t a, int n) { (void)f, (void)r, (void)a, (void)n; return -25; }
static int64_t file_read(void *f, uint64_t u, size_t b, int n) { (void)f, (void)u, (void)b, (void)n; return -22; }
static int64_t file_seek(void *f, int64_t o, int w) { (void)f, (void)o, (void)w; return -29; }
static unsigned file_poll(void *f) { (void)f; return 0; }
static int64_t file_mmap(void *file, struct ak_area *area, uint64_t offset, uint64_t bytes, unsigned access,
    void **context)
{
	(void)file, (void)access;
	*context = area;
	return offset || bytes != 4096 ? -22 : 0;
}
static int file_fault(void *area, uint64_t offset) { return ak_area_page(area, offset, page, AK_CACHED) ? 0 : -14; }
static void file_unmap(void *area) { (void)area; }
static const struct ak_file_ops file_ops = {
	file_hold, file_close, file_ioctl, file_read, file_seek, file_poll, file_mmap, file_fault, file_unmap, NULL,
};
static struct ak_file_ops *heap;
static int64_t file_open(void *context, int flags, void **file)
{
	(void)flags;
	if (FAULT == HEAP_TABLE) { /* a second descriptor, whose table lies on the heap */
		file_hold(context);
		ak_fd_new(heap, context, 0);
	}
	file_hold(*file = context);
	return 0;
}

/* The variants that stay loaded keep their device, so each gets its own. */
static int find(void)
{
	unsigned skip = FAULT == BAD_INIT || FAULT == KEEPS_MEMORY || FAULT == HEAP_TABLE ? 0 : FAULT;
	for (unsigned i = 0; ak_pci_at(i, &card); i++) {
		if (card.vendor == 0x1234 && card.device == 0x11e8 && !skip--)
			return 1;
	}
	return 0;
}
static void dma(int on)
{
	uint32_t command;
	ak_pci_read(&card, 4, 2, &command);
	ak_pci_write(&card, 4, 2, on ? command | 6 : command & ~4u);
}

int anyos_module_init(void)
{
	if (FAULT == BAD_INIT)
		return -7;
	if (FAULT == NULL_POINTER) {
		ak_log("writes to a null pointer");
		volatile int *volatile nothing = 0;
		nothing[2] = 1;
		ak_log("nobody noticed");
		return 0;
	}
	if (!find())
		return -19;
	ak_pci_bars(&card);
	dma(1);
	regs = ak_map_range(card.bar[0].address, 4096, AK_UNCACHED);
	seen = ak_semaphore_new(0);
	ended = ak_semaphore_new(0);
	ak_pages_alloc(1, 0, &page);
	*(uint32_t *)ak_ram(page) = 42;
	heap = ak_alloc(sizeof *heap);
	*heap = file_ops;
	irq = ak_irq_open(&card, on_interrupt, 0);
	ak_thread(load, 0);
	device = ak_device_new("/dev/live", 240, 0, 0600, 0, file_open, &users, &file_ops);
	ak_log("ready");
	return regs && irq > 0 && device ? 0 : -5;
}

int anyos_module_exit(void)
{
	ak_device_free(device);
	/* Closed under load on purpose, the thread stops after it. */
	if (FAULT != KEEPS_IRQ)
		ak_irq_close(&card, irq);
	stop = 1;
	ak_down(ended, AK_FOREVER);
	if (FAULT != KEEPS_DMA)
		dma(0);
	ak_log(interrupts ? "had interrupts" : "had NO interrupts");
	if (FAULT == KEEPS_IRQ)
		return 0;
	ak_unmap((void *)regs, 4096);
	ak_semaphore_free(seen);
	ak_semaphore_free(ended);
	ak_pages_free(1, 0, &page);
	ak_free(heap);
	if (FAULT == KEEPS_MEMORY) {
		ak_alloc(100);
		ak_alloc(100);
	}
	return FAULT == BAD_EXIT ? -3 : 0;
}
