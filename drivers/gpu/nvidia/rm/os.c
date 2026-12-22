/* SPDX-License-Identifier: MIT
 * The os_* functions of NVIDIA's resource manager on anyOS. */
#include "port.h"
#include "os-interface.h"
#include "nv.h"
#include "nvstatus.h"
#include "gpu.h"

NvU64 os_page_size = 4096, os_max_page_size = 4096, os_page_mask = ~(NvU64)4095;
NvU8 os_page_shift = 12;
NvBool os_cc_enabled, os_cc_sev_snp_enabled, os_cc_sme_enabled, os_cc_snp_vtom_enabled;
NvBool os_cc_tdx_enabled, os_dma_buf_enabled, os_imex_channel_is_supported;
const NvBool nv_is_rm_firmware_supported_os = NV_TRUE;
/* Capability files are a Linux interface. Their handles only must exist. */
static int capability;
nv_cap_t *nvidia_caps_root = (nv_cap_t *)&capability;

/* ---- text ---- */

/* The cores print parts of a line. Keep them until the line is complete. */
static struct spin line_lock;
static char line[1024];
static size_t line_used;
void out_string(const char *s)
{
	uint64_t flags = spin_lock(&line_lock);
	for (; *s; s++) {
		if (*s != '\n')
			line[line_used++] = *s;
		if (*s == '\n' || line_used == sizeof line - 1) {
			line[line_used] = 0;
			if (line_used)
				ak_log(line);
			line_used = 0;
		}
	}
	spin_unlock(&line_lock, flags);
}
int nv_printf(NvU32 level, const char *f, ...)
{
	char text[512];
	va_list ap;
	if (level < NV_DBG_WARNINGS)
		return 0;
	va_start(ap, f);
	int n = format(text, sizeof text, f, ap);
	va_end(ap);
	out_string(text);
	return n;
}
NvS32 os_snprintf(char *s, NvU32 n, const char *f, ...)
{
	va_list ap;
	va_start(ap, f);
	int r = format(s, n, f, ap);
	va_end(ap);
	return r;
}
NvS32 os_vsnprintf(char *s, NvU32 n, const char *f, va_list ap) { return format(s, n, f, ap); }
void os_log_error(const char *f, va_list ap)
{
	char text[512];
	format(text, sizeof text, f, ap);
	say("%s", text);
}
char *os_string_copy(char *to, const char *from)
{
	return memcpy(to, from, strlen(from) + 1);
}
NvU32 os_string_length(const char *s) { return (NvU32)strlen(s); }
NvS32 os_string_compare(const char *a, const char *b) { return strcmp(a, b); }
NvU32 os_strtoul(const char *s, char **end, NvU32 base)
{
	NvU32 v = 0;
	if ((base == 0 || base == 16) && s[0] == '0' && (s[1] | 32) == 'x') {
		s += 2;
		base = 16;
	} else if (!base)
		base = *s == '0' ? 8 : 10;
	for (;; s++) {
		NvU32 d = *s >= '0' && *s <= '9' ? (NvU32)(*s - '0') :
			  (*s | 32) >= 'a' && (*s | 32) <= 'z' ? (NvU32)((*s | 32) - 'a' + 10) : 99;
		if (d >= base)
			break;
		v = v * base + d;
	}
	if (end)
		*end = (char *)(uintptr_t)s;
	return v;
}

/* ---- memory ---- */

void *os_mem_copy(void *to, const void *from, NvU32 n) { return memcpy(to, from, n); }
void *os_mem_set(void *to, NvU8 v, NvU32 n) { return memset(to, v, n); }
NvS32 os_mem_cmp(const NvU8 *a, const NvU8 *b, NvU32 n) { return memcmp(a, b, n); }
NV_STATUS os_memcpy_from_user(void *to, const void *from, NvU32 n)
{
	return ak_from_user(to, (uintptr_t)from, n) ? NV_OK : NV_ERR_INVALID_ADDRESS;
}
NV_STATUS os_memcpy_to_user(void *to, const void *from, NvU32 n)
{
	return ak_to_user((uintptr_t)to, from, n) ? NV_OK : NV_ERR_INVALID_ADDRESS;
}
NV_STATUS os_alloc_mem(void **p, NvU64 n)
{
	if (!p)
		return NV_ERR_INVALID_ARGUMENT;
	*p = ak_alloc(n);
	return *p ? NV_OK : NV_ERR_NO_MEMORY;
}
void os_free_mem(void *p) { ak_free(p); }
NvU64 os_get_max_user_va(void) { return 1ull << 47; }

int map_kind(NvU32 cache)
{
	switch (cache) {
	case NV_MEMORY_CACHED: return AK_CACHED;
	case NV_MEMORY_WRITECOMBINED: return AK_COMBINED;
	default: return AK_UNCACHED;
	}
}
void *os_map_kernel_space(NvU64 start, NvU64 bytes, NvU32 cache)
{
	if (!start || !may_sleep()) {
		say("NVRM: cannot map 0x%llx here", (unsigned long long)start);
		return NULL;
	}
	return ak_map_range(start, bytes, map_kind(cache));
}
void os_unmap_kernel_space(void *p, NvU64 bytes) { ak_unmap(p, bytes); }
static void write_back_all(void *unused)
{
	(void)unused;
	__asm__ volatile("wbinvd" ::: "memory");
}
NV_STATUS os_flush_cpu_cache_all(void)
{
	/* Only this processor. The cores need it on incoherent platforms. */
	write_back_all(0);
	return NV_OK;
}
NV_STATUS os_flush_user_cache(void) { return NV_ERR_NOT_SUPPORTED; }
void os_flush_cpu_write_combine_buffer(void) { __asm__ volatile("sfence" ::: "memory"); }
NvBool os_pat_supported(void) { return NV_TRUE; }

/* ---- time, threads, processors ---- */

NV_STATUS os_get_system_time(NvU32 *seconds, NvU32 *us)
{
	uint64_t now = ak_calendar_us();
	*seconds = (NvU32)(now / 1000000);
	*us = (NvU32)(now % 1000000);
	return NV_OK;
}
NvU64 os_get_monotonic_time_ns(void) { return ak_time_ns(); }
NvU64 os_get_monotonic_time_ns_hr(void) { return ak_time_ns(); }
NvU64 os_get_monotonic_tick_resolution_ns(void) { return 100; }
NV_STATUS os_delay_us(NvU32 us)
{
	ak_spin_us(us);
	return NV_OK;
}
NV_STATUS os_delay(NvU32 ms)
{
	if (may_sleep())
		ak_sleep_us(ms * 1000ull);
	else
		while (ms--)
			ak_spin_us(1000);
	return NV_OK;
}
NV_STATUS os_schedule(void)
{
	if (!may_sleep())
		return NV_ERR_ILLEGAL_ACTION;
	ak_sleep_us(0);
	return NV_OK;
}
NvU64 os_get_cpu_frequency(void) { return ak_cpu_hz(); }
NvU32 os_get_cpu_count(void) { return ak_cpus(); }
NvU32 os_get_cpu_number(void) { return ak_cpu(); }
/* So far only the kernel itself is a client. */
NvU32 os_get_current_process(void) { return 1; }
void os_get_current_process_name(char *to, NvU32 n) { print(to, n, "anyos"); }
NvU32 os_get_current_process_flags(void) { return OS_CURRENT_PROCESS_FLAG_KERNEL_THREAD; }
NV_STATUS os_get_current_thread(NvU64 *id)
{
	*id = in_isr() ? 0 : ak_thread_id();
	return NV_OK;
}
NvBool os_is_administrator(void) { return NV_TRUE; }
NvBool os_check_access(RsAccessRight right) { return right == RS_ACCESS_PERFMON || right == RS_ACCESS_NICE; }
NV_STATUS os_get_euid(NvU32 *id)
{
	*id = 0;
	return NV_OK;
}
NvBool os_is_init_ns(void) { return NV_TRUE; }
void *os_get_pid_info(void) { return NULL; }
void os_put_pid_info(void *info) { (void)info; }
NV_STATUS os_find_ns_pid(void *info, NvU32 *id)
{
	(void)info;
	*id = 0;
	return NV_ERR_OBJECT_NOT_FOUND;
}
NV_STATUS os_get_random_bytes(NvU8 *to, NvU16 n)
{
	ak_random(to, n);
	return NV_OK;
}

/* ---- locks ---- */

NvBool os_is_isr(void) { return in_isr() ? NV_TRUE : NV_FALSE; }
NvBool os_semaphore_may_sleep(void) { return may_sleep() ? NV_TRUE : NV_FALSE; }

NV_STATUS os_alloc_spinlock(void **p) { return os_alloc_mem(p, sizeof(struct spin)); }
void os_free_spinlock(void *p) { ak_free(p); }
NvU64 os_acquire_spinlock(void *p) { return spin_lock(p); }
void os_release_spinlock(void *p, NvU64 flags) { spin_unlock(p, flags); }

void *os_alloc_semaphore(NvU32 n) { return ak_semaphore_new(n); }
void os_free_semaphore(void *p) { ak_semaphore_free(p); }
NV_STATUS os_acquire_semaphore(void *p)
{
	if (!may_sleep())
		return NV_ERR_INVALID_REQUEST;
	ak_down(p, AK_FOREVER);
	return NV_OK;
}
NV_STATUS os_cond_acquire_semaphore(void *p)
{
	/* Allowed in interrupts, unlike the mutex. */
	return ak_try_down(p) ? NV_OK : NV_ERR_TIMEOUT_RETRY;
}
NV_STATUS os_release_semaphore(void *p)
{
	ak_up(p);
	return NV_OK;
}
NV_STATUS os_alloc_mutex(void **p)
{
	*p = ak_semaphore_new(1);
	return *p ? NV_OK : NV_ERR_NO_MEMORY;
}
void os_free_mutex(void *p) { ak_semaphore_free(p); }
NV_STATUS os_acquire_mutex(void *p) { return os_acquire_semaphore(p); }
NV_STATUS os_cond_acquire_mutex(void *p)
{
	return may_sleep() ? os_cond_acquire_semaphore(p) : NV_ERR_INVALID_REQUEST;
}
void os_release_mutex(void *p) { ak_up(p); }

void *os_alloc_rwlock(void)
{
	struct rwlock *l = ak_alloc(sizeof *l);
	if (l && !rw_init(l)) {
		rw_exit(l);
		ak_free(l);
		l = NULL;
	}
	return l;
}
void os_free_rwlock(void *p)
{
	rw_exit(p);
	ak_free(p);
}
static NV_STATUS rw_take(struct rwlock *l, int (*take)(struct rwlock *, int), int wait)
{
	if (!may_sleep())
		return NV_ERR_INVALID_REQUEST;
	return take(l, wait) ? NV_OK : NV_ERR_TIMEOUT_RETRY;
}
NV_STATUS os_acquire_rwlock_read(void *p) { return rw_take(p, rw_read, 1); }
NV_STATUS os_acquire_rwlock_write(void *p) { return rw_take(p, rw_write, 1); }
NV_STATUS os_cond_acquire_rwlock_read(void *p) { return rw_take(p, rw_read, 0); }
NV_STATUS os_cond_acquire_rwlock_write(void *p) { return rw_take(p, rw_write, 0); }
void os_release_rwlock_read(void *p) { rw_read_done(p); }
void os_release_rwlock_write(void *p) { rw_write_done(p); }

struct os_wait_queue { struct ak_semaphore *done; };
NV_STATUS os_alloc_wait_queue(os_wait_queue **p)
{
	NV_STATUS s = os_alloc_mem((void **)p, sizeof **p);
	if (s == NV_OK && !((*p)->done = ak_semaphore_new(0))) {
		ak_free(*p);
		*p = NULL;
		s = NV_ERR_NO_MEMORY;
	}
	return s;
}
void os_free_wait_queue(os_wait_queue *q)
{
	if (q)
		ak_semaphore_free(q->done);
	ak_free(q);
}
/* The wake-up stays valid for all present and later waiters. */
void os_wait_uninterruptible(os_wait_queue *q)
{
	ak_down(q->done, AK_FOREVER);
	ak_up(q->done);
}
void os_wait_interruptible(os_wait_queue *q) { os_wait_uninterruptible(q); }
void os_wake_up(os_wait_queue *q) { ak_up(q->done); }

struct work { struct item item; void *data; };
static void run_work(void *arg)
{
	struct work *w = arg;
	rm_execute_work_item(&any_stack, w->data);
	ak_free(w);
}
NV_STATUS os_queue_work_item(struct os_work_queue *q, void *data)
{
	struct work *w = ak_alloc(sizeof *w);
	if (!w)
		return NV_ERR_NO_MEMORY;
	*w = (struct work){ .item = { .run = run_work, .arg = w }, .data = data };
	queue_put(q ? &q->queue : &common_queue, &w->item);
	return NV_OK;
}
NV_STATUS os_flush_work_queue(struct os_work_queue *q, NvBool unload)
{
	(void)unload;
	if (!may_sleep())
		return NV_ERR_ILLEGAL_ACTION;
	queue_flush(q ? &q->queue : &common_queue);
	return NV_OK;
}
NvBool os_is_queue_flush_ongoing(struct os_work_queue *q)
{
	(void)q;
	return NV_FALSE;
}

/* ---- PCI and ports ---- */

void *os_pci_init_handle(NvU32 domain, NvU8 bus, NvU8 slot, NvU8 function, NvU16 *vendor, NvU16 *device)
{
	struct ak_pci *p = domain ? NULL : pci_find(bus, slot, function);
	if (p) {
		if (vendor) *vendor = p->vendor;
		if (device) *device = p->device;
	}
	return p;
}
#define READ(name, type, width)                                          \
	NV_STATUS name(void *h, NvU32 at, type *to)                      \
	{                                                                \
		uint32_t v = ~0u;                                        \
		int ok = h && ak_pci_read(h, at, width, &v);             \
		*to = (type)v;                                           \
		return ok ? NV_OK : NV_ERR_NOT_SUPPORTED;                \
	}
#define WRITE(name, type, width)                                         \
	NV_STATUS name(void *h, NvU32 at, type v)                        \
	{                                                                \
		return h && ak_pci_write(h, at, width, v) ? NV_OK : NV_ERR_NOT_SUPPORTED; \
	}
READ(os_pci_read_byte, NvU8, 1)
READ(os_pci_read_word, NvU16, 2)
READ(os_pci_read_dword, NvU32, 4)
WRITE(os_pci_write_byte, NvU8, 1)
WRITE(os_pci_write_word, NvU16, 2)
WRITE(os_pci_write_dword, NvU32, 4)
NvBool os_pci_remove_supported(void) { return NV_FALSE; }
void os_pci_remove(void *h) { (void)h; }
NV_STATUS os_enable_pci_req_atomics(void *h, enum os_pci_req_atomics_type type)
{
	(void)h;
	(void)type;
	return NV_ERR_NOT_SUPPORTED;
}
#define PORT(suffix, type, letter)                                       \
	type os_io_read_##suffix(NvU32 port)                             \
	{                                                                \
		type v;                                                  \
		__asm__ volatile("in" letter " %w1, %0" : "=a"(v) : "Nd"(port)); \
		return v;                                                \
	}                                                                \
	void os_io_write_##suffix(NvU32 port, type v)                    \
	{                                                                \
		__asm__ volatile("out" letter " %0, %w1" :: "a"(v), "Nd"(port)); \
	}
PORT(byte, NvU8, "b")
PORT(word, NvU16, "w")
PORT(dword, NvU32, "l")

/* ---- system ---- */

NV_STATUS os_registry_init(void)
{
	for (nv_parm_t *p = nv_parms; p->name; p++)
		rm_write_registry_dword(&any_stack, NULL, p->name, *p->data);
	return NV_OK;
}
NV_STATUS os_get_version_info(os_version_info *v)
{
	v->os_major_version = 1;
	v->os_minor_version = 0;
	v->os_build_number = 0;
	v->os_build_version_str = "anyOS";
	v->os_build_date_plus_str = "anyOS";
	return NV_OK;
}
NV_STATUS os_get_is_openrm(NvBool *open)
{
	*open = NV_TRUE;
	return NV_OK;
}
NvBool os_is_bif_reset_supported(void *gpu)
{
	(void)gpu;
	return NV_FALSE;
}
NvBool os_is_efi_enabled(void) { return NV_TRUE; }
NvBool os_is_xen_dom0(void) { return NV_FALSE; }
NvBool os_is_vgx_hyper(void) { return NV_FALSE; }
NvBool os_is_grid_supported(void) { return NV_FALSE; }
NvU32 os_get_grid_csp_support(void) { return 0; }
NvBool os_is_nvswitch_present(void) { return NV_FALSE; }
NvBool os_supports_kernel_suspend_notifiers(void) { return NV_FALSE; }
void os_dbg_init(void) {}
void os_dbg_set_level(NvU32 level) { (void)level; }
void os_dbg_breakpoint(void) {}
void os_dump_stack(void) {}
void os_disable_console_access(void) {}
void os_enable_console_access(void) {}
void os_add_record_for_crashLog(void *p, NvU32 n)
{
	(void)p;
	(void)n;
}
void os_delete_record_for_crashLog(void *p) { (void)p; }
void os_bug_check(NvU32 code, const char *why)
{
	say("NVRM: stopped after error 0x%x: %s", code, why);
	/* The state of the core is undefined from here on. */
	for (;;)
		if (may_sleep())
			ak_sleep_us(1000000);
		else
			ak_relax();
}
NvU64 os_get_reclaimable_memory_usage(void) { return 0; }
NvS32 os_imex_channel_get(NvU64 id)
{
	(void)id;
	return -1;
}
NvS32 os_imex_channel_count(void) { return 0; }
nv_cap_t *os_nv_cap_create_dir_entry(nv_cap_t *up, const char *name, int mode)
{
	(void)up;
	(void)name;
	(void)mode;
	return (nv_cap_t *)&capability;
}
nv_cap_t *os_nv_cap_create_file_entry(nv_cap_t *up, const char *name, int mode)
{
	return os_nv_cap_create_dir_entry(up, name, mode);
}
void os_nv_cap_destroy_entry(nv_cap_t *cap) { (void)cap; }
int os_nv_cap_validate_and_dup_fd(const nv_cap_t *cap, int fd)
{
	(void)cap;
	(void)fd;
	return -1;
}
void os_nv_cap_close_fd(int fd) { (void)fd; }

unsigned long absent_call(const char *name, unsigned long result)
{
	say("NVRM: %s is not available", name);
	return result;
}
