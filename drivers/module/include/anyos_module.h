/* SPDX-License-Identifier: MIT
 * Kernel services for relocatable driver modules on x86-64.
 *
 * A module is one `ld -r -d` object. It defines `int anyos_module_init(void)`,
 * which runs in its own kernel thread, returns 0 on success and must have
 * released everything it registered before it returns an error. Modules stay
 * loaded until power-off, unless they define anyos_module_exit. Functions marked [irq] are safe in interrupts and
 * with interrupts disabled, all others need a thread that may block. */
#pragma once
#include <stddef.h>
#include <stdint.h>

int anyos_module_init(void);

/* Optional. The kernel calls it in a thread to unload the module, when no
 * program uses its files. It returns 0 after it has stopped its devices, closed
 * its interrupts, ended its threads and released everything else. Otherwise, or
 * if something is left, the module stays in memory and cannot be used again. */
int anyos_module_exit(void);

/* The interface may change with every kernel. ANYOS_KERNEL is the commit that
 * this file belongs to, as printed by /System/bin/uname -v. A module without
 * it, or with another one, can only be loaded at start. */
#ifdef ANYOS_KERNEL
extern const char anyos_module_kernel[];
__attribute__((weak, used)) const char anyos_module_kernel[] = ANYOS_KERNEL;
#endif

/* One line of text without format characters. [irq] */
void ak_log(const char *text);
/* With ANYOS_MODULE, the module's name, every line begins with it. [irq] */
void ak_log_from(const char *module, const char *text);
#ifdef ANYOS_MODULE
#define ak_log(text) ak_log_from(ANYOS_MODULE, text)
#endif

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
 * interrupts disabled. After ak_irq_close it does not run any more, if
 * that was called with interrupts enabled. */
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
int ak_program_32bit(void); /* the calling program is an i386 one */
int ak_from_user(void *, uint64_t user, size_t);
int ak_to_user(uint64_t user, const void *, size_t);

/* Keeps writable pages of the calling program, but not mappings of devices, so
 * that a device can use them. user is the start of a page. Returns how many
 * were taken from the start on. The pages stay allocated until ak_user_release,
 * also when the program unmaps them or ends. */
size_t ak_user_hold(uint64_t user, size_t pages, uint64_t *addresses);
void ak_user_release(size_t pages, const uint64_t *addresses);
/* Whether the calling program still has the same pages there. */
int ak_user_same(uint64_t user, size_t pages, const uint64_t *addresses);

/* Whether this memory can be used right now without a page fault. [irq] */
int ak_user_present(uint64_t user, size_t, int write);
/* Whether the program has to leave the kernel soon, 0 for kernel threads. */
enum { AK_KILLED = 2 };
int ak_interrupted(void);
int ak_privileged(void); /* the program runs as root */
/* The calling process and its name, 0 for kernel threads. */
uint32_t ak_process(char name[32]);

/* Files that programs use through Linux system calls. Results below zero are
 * Linux error numbers. The functions run in the program's own thread and may
 * block, except hold, and close and unmap may also run in a kernel thread.
 * Only close is needed. Without the others the call fails, and poll reports
 * that reading and writing are possible. */
struct ak_area;
struct ak_file_ops {
	void (*hold)(void *file); /* one more reference, for ak_fd_file */
	void (*close)(void *file); /* one less */
	/* ak_program_32bit tells which layout the argument has. */
	int64_t (*ioctl)(void *file, uint32_t request, uint64_t argument, int nonblock);
	int64_t (*read)(void *file, uint64_t user, size_t bytes, int nonblock);
	int64_t (*seek)(void *file, int64_t offset, int whence);
	unsigned (*poll)(void *file); /* what is possible now, as in poll */
	/* Accepts a shared mapping. access has 1 for reading and 2 for writing.
	 * fault is called with context for a missing page and puts it there with
	 * ak_area_page. unmap follows when the last process gave it up. */
	int64_t (*mmap)(void *file, struct ak_area *, uint64_t offset, uint64_t bytes, unsigned access,
	    void **context);
	int (*fault)(void *context, uint64_t offset);
	void (*unmap)(void *context);
	/* Returns how many bytes it took. */
	int64_t (*write)(void *file, uint64_t user, size_t bytes, int nonblock);
};
/* A name below /dev, 0 on failure. Below /dev/dri, /sys describes the card, if
 * given. open gives a file with one reference. */
uint32_t ak_device_new(const char *path, unsigned major, unsigned minor, unsigned mode,
    const struct ak_pci *card, int64_t (*open)(void *context, int flags, void **file), void *context,
    const struct ak_file_ops *);
void ak_device_free(uint32_t device);
/* Descriptors of the calling process. ak_fd_new takes over a reference, also
 * when it fails, and ak_fd_file returns one, NULL for files of others. */
int ak_fd_new(const struct ak_file_ops *, void *file, int close_on_exec);
void *ak_fd_file(const struct ak_file_ops *, int fd);
void ak_fd_close(int fd);
/* 1 when the page is there. For use in fault only. */
int ak_area_page(struct ak_area *, uint64_t offset, uint64_t physical, int caching);
/* Takes all pages back, in every process. The next access calls fault. */
void ak_area_revoke(struct ak_area *);

/* All and unused RAM in bytes. */
void ak_memory(uint64_t *total, uint64_t *unused);
/* A copy of the n-th ACPI table with this signature, released with ak_free. */
void *ak_acpi(const char signature[4], unsigned n, size_t *bytes);

/* The driver sets the brightness of the built-in display, in percent, 0 is
 * dark. get must not sleep, set may. NULL gives the brightness back, but a call
 * can still be running then. */
void ak_backlight(uint32_t (*get)(void), int (*set)(uint32_t percent));

/* The temperature of a graphics card in 0.1 degrees Celsius, edge or whole
 * chip, no hot spot. pci is domain << 16 | bus << 8 | slot << 3 | function.
 * Never sleeps. The value is dropped if it is not plausible and forgotten after
 * 20 seconds, so report again before that. Do not wake a sleeping card for it. */
void ak_gpu_temperature(uint32_t pci, int32_t decicelsius);

/* The driver can bring this card back after the computer has slept without
 * power (S3). Both may sleep. Applications stand still. suspend returns 0 when
 * the card is ready for it. resume always follows, also when suspend failed or
 * the power was never gone. NULL for both takes it back. A resume
 * that is due still follows. */
int ak_power(const struct ak_pci *, int (*suspend)(void *), void (*resume)(void *), void *context);

/* Offers a picture for the desktop, which covers a screen already. picture is a
 * write-combining mapping of all of it, 32 bits per pixel, and what is written
 * there shows up without another call. The memory has to stay as long as the
 * module. name is a constant of the module. 1 when the desktop takes it. That is
 * so only once, and only if the start menu asked for this module's picture.
 *
 * ak_display_begin comes first, before the module changes the screen: 1 when the
 * desktop waits for the picture, 0 when nobody asked for one, -1 when it is too
 * late. The desktop then draws on the screen as it is, so leave that alone. */
int ak_display_begin(void);
struct ak_display {
	const char *name;
	void *picture;
	uint32_t width, height, pitch; /* pitch in bytes */
	const struct ak_pci *card;
};
int ak_display(const struct ak_display *);

/* Before ak_display, if the card can copy to that picture from the computer's
 * memory. Both functions may sleep, are never called at the same time and return
 * 1 for success. They stay in use as long as the picture.
 *
 * source names the pages of the desktop's finished frame, 32 bits per pixel and
 * as wide and high as the picture, the first pixel offset bytes into the first
 * page. The list is only valid during the call. NULL takes the frame away, 1
 * means that the card no longer reads there.
 *
 * copy brings a rectangle, in pixels, to the same place in the picture and
 * returns when it is there. It must not wait longer than about a second. After a
 * failure it is not called again, and the processor copies from then on. */
struct ak_display_copy {
	int (*source)(void *context, const uint64_t *pages, size_t count, uint32_t offset, uint32_t pitch);
	int (*copy)(void *context, uint32_t x, uint32_t y, uint32_t width, uint32_t height);
	void *context;
};
void ak_display_copy(const struct ak_display_copy *);

/* Before ak_display, if the screen can show other sizes too. sizes names width
 * and height of each, the one the monitor prefers first.
 * edid is the monitor's own description, or NULL. The list is only valid during
 * the call. The picture's memory then has to be large enough for all of them and
 * keeps its place and pitch, the screen shows its upper left corner.
 *
 * set may sleep, is never called together with the functions above and returns 1
 * once the new size is on the screen. Otherwise the old one has to stay.
 *
 * Once more later, from a thread that holds no lock which set waits for, when
 * a monitor was plugged in. If it is not the one from before, or if it cannot show
 * the present size, the desktop asks for the size that it prefers. */
struct ak_display_modes {
	const uint32_t (*sizes)[2];
	size_t count;
	const uint8_t *edid;
	size_t edid_size;
	int (*set)(void *context, uint32_t width, uint32_t height);
	void *context;
};
void ak_display_modes(const struct ak_display_modes *);
