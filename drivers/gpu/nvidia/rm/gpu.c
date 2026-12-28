/* SPDX-License-Identifier: MIT
 * NVIDIA open kernel modules: build_nvidia_module.sh builds nvidia.mod for gpu=nvidia-open.
 * The nv_* functions of NVIDIA's resource manager on anyOS: cards, their
 * memory, interrupts, timers and firmware. */
#define NV_FIRMWARE_FOR_NAME(name) "/System/Drivers/nvidia/" name ".bin"
#include "gpu.h"
#include "os-interface.h"
#include "nvstatus.h"
#define NV_DEFINE_REGISTRY_KEY_TABLE
#include "nv-reg.h"

nvidia_stack_t any_stack;
struct queue common_queue;
struct gpu *gpus;
static nv_state_t control = { .flags = NV_FLAG_CONTROL };

static struct ak_pci functions[256];
struct ak_pci *pci_find(unsigned bus, unsigned slot, unsigned function)
{
	for (struct ak_pci *p = functions; p < functions + 256 && p->vendor; p++)
		if (p->bus == bus && p->slot == slot && p->function == function)
			return p;
	return NULL;
}

nv_state_t *nv_get_ctl_state(void) { return &control; }
nv_state_t *nv_get_adapter_state(NvU32 domain, NvU8 bus, NvU8 slot)
{
	for (struct gpu *g = gpus; g; g = g->next)
		if (!domain && g->pci->bus == bus && g->pci->slot == slot)
			return &g->nv;
	return NULL;
}
NvU32 nv_get_dev_minor(nv_state_t *nv) { return ((struct gpu *)nv)->index; }
NvBool nv_is_gpu_accessible(nv_state_t *nv) { return NV_TRUE; }
NvBool nv_match_gpu_os_info(nv_state_t *nv, void *info) { return nv->os_state == info; }

/* ---- memory ---- */

struct pages {
	NvU64 count;
	int run, owned, caching;
	uint64_t at[]; /* one entry for a run */
};
static NvU64 page_at(struct pages *p, NvU64 i)
{
	return p->run ? p->at[0] + i * 4096 : p->at[i];
}
static struct pages *pages_new(NvU64 count, int run, NvU32 cache)
{
	if (!count || count > 1ull << 28)
		return NULL;
	struct pages *p = ak_alloc(sizeof *p + (run ? 1 : count) * sizeof p->at[0]);
	if (p) {
		p->count = count;
		p->run = run;
		p->caching = map_kind(cache);
	}
	return p;
}
/* Naturally aligned like the page allocator of Linux, up to 2 MiB. */
static uint64_t take_run(uint64_t count)
{
	uint64_t at, align = 1;
	while (align < count && align < 512)
		align *= 2;
	if (!ak_pages_alloc(count, AK_PAGES_RUN, &at))
		return 0;
	if (!(at / 4096 % align))
		return at;
	ak_pages_free(count, AK_PAGES_RUN, &at);
	if (!ak_pages_alloc(count + align - 1, AK_PAGES_RUN, &at))
		return 0;
	uint64_t head = -(at / 4096) % align, tail = align - 1 - head;
	uint64_t use = at + head * 4096, rest = use + count * 4096;
	if (head)
		ak_pages_free(head, AK_PAGES_RUN, &at);
	if (tail)
		ak_pages_free(tail, AK_PAGES_RUN, &rest);
	return use;
}
static void write_back(void *start, NvU64 bytes)
{
	for (char *p = start, *end = p + bytes; p < end; p += 64)
		__asm__ volatile("clflush %0" : "+m"(*p));
	__asm__ volatile("mfence" ::: "memory");
}
static void pages_give_back(struct pages *p, NvU64 have, NvU64 chunk)
{
	for (NvU64 i = 0; i < have; i += chunk)
		ak_pages_free(chunk, AK_PAGES_RUN, &p->at[i]);
}

NV_STATUS nv_alloc_pages(nv_state_t *nv, NvU32 count, NvU64 page_size, NvBool contiguous,
			 NvU32 cache, NvBool zeroed, NvBool unencrypted, NvS32 node,
			 NvU64 *addresses, void **handle)
{
	struct pages *p = pages_new(count, contiguous, cache);
	if (!p)
		return NV_ERR_NO_MEMORY;
	p->owned = 1;
	NvU64 chunk = contiguous ? count : page_size / 4096;
	if (!chunk || (!contiguous && count % chunk)) {
		ak_free(p);
		return NV_ERR_INVALID_ARGUMENT;
	}
	for (NvU64 i = 0; i < count; i += chunk) {
		NvU64 at = take_run(chunk);
		if (!at) {
			pages_give_back(p, i, chunk);
			ak_free(p);
			return NV_ERR_NO_MEMORY;
		}
		/* The card may read past the caches. */
		if (p->caching != AK_CACHED)
			write_back(ak_ram(at), chunk * 4096);
		for (NvU64 k = 0; k < (contiguous ? 1 : chunk); k++)
			addresses[i + k] = p->at[i + k] = at + k * 4096;
	}
	*handle = p;
	return NV_OK;
}
NV_STATUS nv_free_pages(nv_state_t *nv, NvU32 count, NvBool contiguous, NvU32 cache, void *handle)
{
	struct pages *p = handle;
	if (p->owned)
		pages_give_back(p, p->count, p->run ? p->count : 1);
	ak_free(p);
	return NV_OK;
}
/* Memory that belongs to somebody else. */
static NV_STATUS adopt(NvU64 *addresses, NvU64 count, int run, NvU32 cache, void **handle)
{
	struct pages *p = pages_new(count, run, cache);
	if (!p)
		return NV_ERR_NO_MEMORY;
	memcpy(p->at, addresses, (run ? 1 : count) * sizeof p->at[0]);
	*handle = p;
	return NV_OK;
}
NV_STATUS nv_alias_pages(nv_state_t *nv, NvU32 count, NvU64 page_size, NvU32 contiguous, NvU32 cache,
			 NvU64 guest, NvU64 *addresses, NvBool carveout, void **handle)
{
	return adopt(addresses, count, contiguous != 0, cache, handle);
}
NV_STATUS nv_register_phys_pages(nv_state_t *nv, NvU64 *addresses, NvU64 count, NvU32 cache, void **handle)
{
	return adopt(addresses, count, 0, cache, handle);
}
void nv_unregister_phys_pages(nv_state_t *nv, void *handle) { ak_free(handle); }
NV_STATUS nv_register_peer_io_mem(nv_state_t *nv, NvU64 *addresses, NvU64 count, void **handle)
{
	return adopt(addresses, count, 1, NV_MEMORY_UNCACHED, handle);
}
void nv_unregister_peer_io_mem(nv_state_t *nv, void *handle) { ak_free(handle); }

void *nv_alloc_kernel_mapping(nv_state_t *nv, void *handle, NvU64 page, NvU32 offset, NvU64 bytes, void **private)
{
	struct pages *p = handle;
	NvU64 n = (bytes + offset + 4095) / 4096;
	if (page >= p->count || n > p->count - page)
		return NULL;
	*private = NULL;
	if (p->caching == AK_CACHED && (n == 1 || p->run)) {
		char *ram = ak_ram(page_at(p, page));
		if (ram)
			return ram + offset;
	}
	char *map = p->run ? ak_map_range(page_at(p, page), n * 4096, p->caching)
			   : ak_map_pages(&p->at[page], n, p->caching);
	*private = (void *)(uintptr_t)n;
	return map ? map + offset : NULL;
}
void nv_free_kernel_mapping(nv_state_t *nv, void *handle, void *address, void *private)
{
	if (private)
		ak_unmap((void *)((uintptr_t)address & ~4095ull), (uintptr_t)private * 4096);
}
NV_STATUS nv_alloc_user_mapping(nv_state_t *nv, void *handle, NvU64 page, NvU32 offset, NvU64 bytes,
				NvU32 protection, NvU64 *address, void **private)
{
	struct pages *p = handle;
	if (page >= p->count)
		return NV_ERR_INVALID_ARGUMENT;
	*address = page_at(p, page) + offset;
	return NV_OK;
}
void nv_free_user_mapping(nv_state_t *nv, void *handle, NvU64 address, void *private) {}
NV_STATUS nv_get_num_phys_pages(void *handle, NvU32 *count)
{
	*count = (NvU32)((struct pages *)handle)->count;
	return NV_OK;
}

/* Without an address translation unit in between, the card uses physical
 * addresses. The arrays already hold them. */
NvBool nv_requires_dma_remap(nv_state_t *nv) { return NV_FALSE; }
void nv_set_dma_address_size(nv_state_t *nv, NvU32 bits)
{
	if (bits < 36)
		say("NVRM: card addresses only %u bits", bits);
}
NV_STATUS nv_dma_map_alloc(nv_dma_device_t *d, NvU64 count, NvU64 *addresses, NvBool contiguous,
			   NvBool read_only, void **private)
{
	struct pages *p = *private;
	if (p)
		for (NvU64 i = 0; i < (contiguous ? 1 : count); i++)
			addresses[i] = page_at(p, i);
	return NV_OK;
}
NV_STATUS nv_dma_unmap_alloc(nv_dma_device_t *d, NvU64 count, NvU64 *addresses, void **private)
{
	return NV_OK;
}
NV_STATUS nv_dma_map_peer(nv_dma_device_t *d, nv_dma_device_t *peer, NvU8 bar, NvU64 count, NvU64 *address)
{
	return NV_OK;
}
void nv_dma_unmap_peer(nv_dma_device_t *d, NvU64 count, NvU64 address) {}
NV_STATUS nv_dma_map_mmio(nv_dma_device_t *d, NvU64 count, NvU64 *address) { return NV_OK; }
void nv_dma_unmap_mmio(nv_dma_device_t *d, NvU64 count, NvU64 address) {}
void nv_dma_cache_invalidate(nv_dma_device_t *d, void *private) {}
NvBool nv_grdma_pci_topology_supported(nv_state_t *nv, nv_dma_device_t *d) { return NV_FALSE; }
void nv_flush_coherent_cpu_cache_range(nv_state_t *nv, NvU64 start, NvU64 bytes)
{
	write_back((void *)start, bytes);
}

/* No process maps card memory yet. */
NV_STATUS nv_revoke_gpu_mappings(nv_state_t *nv) { return NV_OK; }
void nv_acquire_mmap_lock(nv_state_t *nv) {}
void nv_release_mmap_lock(nv_state_t *nv) {}
NvBool nv_get_all_mappings_revoked_locked(nv_state_t *nv) { return NV_TRUE; }
void nv_set_safe_to_mmap_locked(nv_state_t *nv, NvBool safe) {}
nv_file_private_t *nv_get_file_private(NvS32 fd, NvBool ctl, void **private) { return NULL; }
void nv_put_file_private(void *private) {}
void nv_post_event(nv_event_t *e, NvHandle object, NvU32 index, NvU32 a, NvU16 b, NvBool valid) {}
NvS32 nv_get_event(nv_file_private_t *f, nv_event_t *e, NvU32 *pending) { return NV_ERR_GENERIC; }

/* ---- timers ---- */

static void recovery_tick(void *arg)
{
	struct gpu *g = arg;
	if (g->nv.rc_timer_enabled && rm_run_rc_callback(&any_stack, &g->nv) == NV_OK)
		timer_start(&g->recovery, 1000000000);
}
NvS32 nv_start_rc_timer(nv_state_t *nv)
{
	struct gpu *g = (struct gpu *)nv;
	if (nv->rc_timer_enabled)
		return -1;
	nv->rc_timer_enabled = 1;
	g->recovery.run = recovery_tick;
	g->recovery.arg = g;
	timer_start(&g->recovery, 1000000000);
	return 0;
}
NvS32 nv_stop_rc_timer(nv_state_t *nv)
{
	if (!nv->rc_timer_enabled)
		return -1;
	nv->rc_timer_enabled = 0;
	timer_stop(&((struct gpu *)nv)->recovery);
	return 0;
}

struct nv_nano_timer { struct timer timer; nv_state_t *nv; void *event; };
static void nano_tick(void *arg)
{
	nv_nano_timer_t *t = arg;
	rm_run_nano_timer_callback(&any_stack, t->nv, t->event);
}
void nv_create_nano_timer(nv_state_t *nv, void *event, nv_nano_timer_t **out)
{
	nv_nano_timer_t *t = ak_alloc(sizeof *t);
	if (t)
		*t = (nv_nano_timer_t){ .timer = { .run = nano_tick, .arg = t }, .nv = nv, .event = event };
	*out = t;
}
void nv_start_nano_timer(nv_state_t *nv, nv_nano_timer_t *t, NvU64 ns) { timer_start(&t->timer, ns); }
void nv_cancel_nano_timer(nv_state_t *nv, nv_nano_timer_t *t) { timer_stop(&t->timer); }
void nv_destroy_nano_timer(nv_state_t *nv, nv_nano_timer_t *t)
{
	timer_stop(&t->timer);
	ak_free(t);
}

/* ---- interrupts ---- */

static void interrupt(void *arg)
{
	struct gpu *g = arg;
	NvU32 late = 0, faults = 0;
	isr_enter();
	rm_gpu_handle_mmu_faults(&any_stack, &g->nv, &faults);
	rm_isr(&any_stack, &g->nv, &late);
	isr_leave();
	if (late)
		ak_up(g->late);
	else if (faults)
		ak_up(g->fault);
}
static void late_thread(void *arg)
{
	struct gpu *g = arg;
	for (;;) {
		ak_down(g->late, AK_FOREVER);
		rm_isr_bh(&any_stack, &g->nv);
	}
}
static void fault_thread(void *arg)
{
	struct gpu *g = arg;
	for (;;) {
		ak_down(g->fault, AK_FOREVER);
		rm_isr_bh_unlocked(&any_stack, &g->nv);
	}
}

/* ---- firmware, screen, messages ---- */

const void *nv_get_firmware(nv_state_t *nv, nv_firmware_type_t type, nv_firmware_chip_family_t family,
			    const void **data, NvU32 *bytes)
{
	const char *path = nv_firmware_for_chip_family(type, family);
	size_t n = 0;
	void *file = ak_file(path, &n);
	if (!file) {
		say("NVRM: firmware %s is missing", path);
		return NULL;
	}
	*data = file;
	*bytes = (NvU32)n;
	return file;
}
void nv_put_firmware(const void *file) { ak_free((void *)(uintptr_t)file); }

void nv_get_screen_info(nv_state_t *nv, NvU64 *address, NvU32 *width, NvU32 *height,
			NvU32 *depth, NvU32 *pitch, NvU64 *bytes)
{
	struct ak_screen s;
	*address = *bytes = 0;
	*width = *height = *depth = *pitch = 0;
	if (!ak_screen(&s) || !NV_IS_CONSOLE_MAPPED(nv, s.address))
		return;
	*address = s.address;
	*width = s.width;
	*height = s.height;
	*depth = s.depth;
	*pitch = s.pitch;
	*bytes = (NvU64)s.height * s.pitch;
}
NV_STATUS nv_set_primary_vga_status(nv_state_t *nv)
{
	struct ak_screen s;
	nv->primary_vga = ak_screen(&s) && NV_IS_CONSOLE_MAPPED(nv, s.address);
	return NV_OK;
}
void nv_get_updated_emu_seg(NvU32 *start, NvU32 *end) {}
NV_STATUS nv_log_error(nv_state_t *nv, NvU32 code, const char *f, va_list ap)
{
	char text[400];
	format(text, sizeof text, f, ap);
	say("NVRM: Xid %u: %s", code, text);
	return NV_OK;
}

/* Power stays with the card and its firmware. */
NV_STATUS nv_indicate_idle(nv_state_t *nv) { return NV_ERR_NOT_SUPPORTED; }
NV_STATUS nv_indicate_not_idle(nv_state_t *nv) { return NV_ERR_NOT_SUPPORTED; }
void nv_idle_holdoff(nv_state_t *nv) {}
NvBool nv_dynamic_power_available(nv_state_t *nv) { return NV_FALSE; }
void nv_audio_dynamic_power(nv_state_t *nv) {}
void nv_allow_runtime_suspend(nv_state_t *nv) {}
void nv_disallow_runtime_suspend(nv_state_t *nv) {}
NvBool nv_platform_supports_s0ix(void) { return NV_FALSE; }
NvBool nv_s2idle_pm_configured(void) { return NV_FALSE; }
NvBool nv_is_chassis_notebook(void) { return NV_FALSE; }
NvBool nv_pci_tegra_pm_init(nv_state_t *nv) { return NV_FALSE; }
void nv_pci_tegra_pm_deinit(nv_state_t *nv) {}

/* The cores work without these methods on desktop boards. */
void nv_acpi_methods_init(NvU32 *present) { *present = 0; }
void nv_acpi_methods_uninit(void) {}
NvBool nv_acpi_is_battery_present(void) { return NV_FALSE; }

/* ---- cards ---- */

static struct gpu *probe(struct ak_pci *p)
{
	if (!rm_wait_for_bar_firewall(&any_stack, 0, p->bus, p->slot, p->function,
				      p->device, p->subsystem_device) ||
	    !rm_is_supported_pci_device(p->class_code >> 16, p->class_code >> 8 & 0xff, p->vendor, p->device,
					p->subsystem_vendor, p->subsystem_device, NV_FALSE)) {
		say("NVRM: %02x:%02x.%x (%04x) is not supported", p->bus, p->slot, p->function, p->device);
		return NULL;
	}
	ak_pci_bars(p);
	uint32_t command;
	ak_pci_read(p, 4, 2, &command);
	ak_pci_write(p, 4, 2, command | 2);

	struct gpu *g = ak_alloc(sizeof *g);
	if (!g)
		return NULL;
	nv_state_t *nv = &g->nv;
	g->pci = p;
	memcpy(nv->cached_gpu_info.vbios_version, "??.??.??.??.??", 15);
	/* The first window is the registers, the next ones follow in order. */
	for (int i = 0, k = 0; i < 6 && k < NV_GPU_NUM_BARS; i++)
		if (p->bar[i].bytes) {
			nv->bars[k].offset = NVRM_PCICFG_BAR_OFFSET(i);
			nv->bars[k].cpu_address = p->bar[i].address;
			nv->bars[k++].size = p->bar[i].bytes;
		}
	if (!nv->bars[NV_GPU_BAR_INDEX_REGS].size || !nv->bars[NV_GPU_BAR_INDEX_FB].size) {
		say("NVRM: %02x:%02x.%x has no usable windows", p->bus, p->slot, p->function);
		goto fail;
	}
	nv->regs = &nv->bars[NV_GPU_BAR_INDEX_REGS];
	nv->pci_info.vendor_id = p->vendor;
	nv->pci_info.device_id = p->device;
	nv->pci_info.bus = p->bus;
	nv->pci_info.slot = p->slot;
	nv->pci_info.function = p->function;
	nv->subsystem_id = p->subsystem_device;
	nv->subsystem_vendor = p->subsystem_vendor;
	nv->os_state = g;
	nv->dma_dev = &g->dma;
	nv->handle = p;
	nv->cpu_numa_node_id = -1;
	if (!rm_init_event_locks(&any_stack, nv))
		goto fail;
	if (rm_is_supported_device(&any_stack, nv) != NV_OK || !rm_init_private_state(&any_stack, nv)) {
		say("NVRM: %02x:%02x.%x (%04x) is not supported", p->bus, p->slot, p->function, p->device);
		rm_destroy_event_locks(&any_stack, nv);
		goto fail;
	}
	nv->fb = &nv->bars[NV_GPU_BAR_INDEX_FB];
	ak_pci_write(p, 4, 2, command | 6);
	rm_init_dynamic_power_management(&any_stack, nv, NV_FALSE);
	rm_get_gpu_uuid_raw(&any_stack, nv);
	rm_set_rm_firmware_requested(&any_stack, nv);
	return g;
fail:
	ak_free(g);
	return NULL;
}

static int start(struct gpu *g)
{
	nv_state_t *nv = &g->nv;
	rm_ref_dynamic_power(&any_stack, nv, NV_DYNAMIC_PM_COARSE);
	g->late = ak_semaphore_new(0);
	g->fault = ak_semaphore_new(0);
	if (!g->late || !g->fault || !ak_thread(late_thread, g) || !ak_thread(fault_thread, g) ||
	    !queue_init(&g->work.queue))
		return 0;
	nv->queue = &g->work;
	nv->flags |= NV_FLAG_USES_MSI;
	g->irq = ak_irq_open(g->pci, interrupt, g);
	if (!g->irq) {
		say("NVRM: no interrupt for the card");
		return 0;
	}
	nv->interrupt_line = g->irq;
	if (!rm_init_adapter(&any_stack, nv)) {
		say("NVRM: the card does not start");
		ak_irq_close(g->pci, g->irq);
		return 0;
	}
	rm_get_gpu_uuid_raw(&any_stack, nv);
	nv->flags |= NV_FLAG_INITIALIZED;
	rm_request_dnotifier_state(&any_stack, nv);
	rm_unref_dynamic_power(&any_stack, nv, NV_DYNAMIC_PM_FINE);
	g->started = 1;
	return 1;
}

int gpu_init(void)
{
	control.os_state = &control;
	if (!queue_init(&common_queue) || !timers_init())
		return 0;
	for (unsigned i = 0; i < 255 && ak_pci_at(i, &functions[i]); i++)
		;
	if (!rm_init_rm(&any_stack)) {
		say("NVRM: the resource manager does not start");
		return 0;
	}
	if (!rm_init_event_locks(&any_stack, &control))
		return 0;
	unsigned count = 0;
	struct gpu **last = &gpus;
	for (struct ak_pci *p = functions; p->vendor; p++) {
		/* Display controllers only, not their sound or USB functions. */
		if (p->vendor != 0x10de || p->class_code >> 16 != 3)
			continue;
		struct gpu *g = probe(p);
		if (!g)
			continue;
		g->index = count++;
		*last = g;
		last = &g->next;
		say("NVRM: card %u at %02x:%02x.%x (%04x) %s", g->index, p->bus, p->slot, p->function,
		    p->device, start(g) ? "started" : "failed");
	}
	say("NVRM: resource manager ready, %u cards", count);
	return 1;
}

int anyos_module_init(void)
{
	return gpu_init() && modeset_init() ? 0 : 1;
}
