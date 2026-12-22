/* SPDX-License-Identifier: MIT
 * Kernel services for relocatable driver modules on x86-64.
 *
 * A module is one `ld -r -d` object. It defines `int anyos_module_init(void)`,
 * which runs in its own kernel thread, returns 0 on success and must have
 * released everything it registered before it returns an error. Modules stay
 * loaded until power-off. Functions marked [irq] are safe in interrupts and
 * with interrupts disabled, all others need a thread that may block. */
#pragma once
#include <stddef.h>
#include <stdint.h>

int anyos_module_init(void);

/* One line of text without format characters. [irq] */
void ak_log(const char *text);

/* Cleared heap memory, aligned to 16 bytes. NULL on failure. [irq] */
void *ak_alloc(size_t bytes);
void ak_free(void *);

/* Physical pages of 4 KiB, cleared. AK_PAGES_RUN asks for one contiguous
 * range, of which only the first address is written. 1 on success. */
enum { AK_PAGES_RUN = 1 };
int ak_pages_alloc(size_t pages, unsigned flags, uint64_t *addresses);
void ak_pages_free(size_t pages, unsigned flags, const uint64_t *addresses);
/* Permanent cached mapping of RAM, NULL for device memory. [irq] */
void *ak_ram(uint64_t physical);
/* 0 when the address is not mapped. [irq] */
uint64_t ak_physical(const void *);

enum { AK_CACHED, AK_COMBINED, AK_UNCACHED };
/* Contiguous kernel mapping of a page list or of one physical range. */
void *ak_map_pages(const uint64_t *addresses, size_t pages, int caching);
void *ak_map_range(uint64_t physical, uint64_t bytes, int caching);
void ak_unmap(void *, uint64_t bytes);

/* Monotonic and calendar time, busy wait. [irq] */
uint64_t ak_time_ns(void);
uint64_t ak_calendar_us(void);
void ak_spin_us(uint32_t us);
/* Call this in every loop that waits with interrupts disabled. [irq] */
void ak_relax(void);
/* Give up the processor for at least this long, 0 only yields. */
void ak_sleep_us(uint64_t us);

int ak_thread(void (*entry)(void *), void *arg);
uint32_t ak_thread_id(void); /* [irq] */
unsigned ak_cpu(void);       /* [irq] */
unsigned ak_cpus(void);      /* [irq] */
uint64_t ak_cpu_hz(void);    /* [irq] */

/* Counting semaphore. ak_up and ak_try_down are [irq]. */
struct ak_semaphore;
struct ak_semaphore *ak_semaphore_new(unsigned count);
void ak_semaphore_free(struct ak_semaphore *);
#define AK_FOREVER UINT64_MAX
int ak_down(struct ak_semaphore *, uint64_t timeout_us); /* 1 when taken */
int ak_try_down(struct ak_semaphore *);
void ak_up(struct ak_semaphore *);

struct ak_pci {
	uint8_t bus, slot, function, revision;
	uint16_t vendor, device, subsystem_vendor, subsystem_device;
	uint32_t class_code; /* class, subclass and interface */
	struct { uint64_t address, bytes; } bar[6]; /* memory only, else 0 */
};
/* Functions in scan order, 0 past the last one. Does not size the BARs. */
int ak_pci_at(unsigned index, struct ak_pci *);
/* Fills in the BARs. Decoding is off meanwhile, so only for owned devices. */
void ak_pci_bars(struct ak_pci *);
/* Widths 1, 2 and 4 at naturally aligned offsets, 1 on success. */
int ak_pci_read(const struct ak_pci *, unsigned offset, unsigned width, uint32_t *);
int ak_pci_write(const struct ak_pci *, unsigned offset, unsigned width, uint32_t);
/* One message signalled interrupt, 0 on failure. The handler runs with
 * interrupts disabled. */
int ak_irq_open(const struct ak_pci *, void (*handler)(void *), void *arg);
void ak_irq_close(const struct ak_pci *, int irq);

/* The linear framebuffer in use, 0 without one. */
struct ak_screen {
	uint64_t address;
	uint32_t width, height, pitch, depth; /* pitch in bytes, depth in bits */
};
int ak_screen(struct ak_screen *);

/* Whole file, released with ak_free. */
void *ak_file(const char *path, size_t *bytes);

void ak_random(void *, size_t);
/* 1 on success. The current process owns the user address. */
int ak_from_user(void *, uint64_t user, size_t);
int ak_to_user(uint64_t user, const void *, size_t);

/* All and unused RAM in bytes. */
void ak_memory(uint64_t *total, uint64_t *unused);
/* A copy of the n-th ACPI table with this signature, released with ak_free. */
void *ak_acpi(const char signature[4], unsigned n, size_t *bytes);

/* The driver sets the brightness of the built-in display, in percent, 0 is
 * dark. get must not sleep, set may. NULL gives the brightness back. */
void ak_backlight(uint32_t (*get)(void), int (*set)(uint32_t percent));
