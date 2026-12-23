/* SPDX-License-Identifier: MIT
 * The nvkms_* functions of NVIDIA's display core on anyOS. One lock guards
 * the core, one queue runs its timers and events. */
#include "gpu.h"
#include "nvidia-modeset-os-interface.h"
#include "nvkms.h"
#include "nvkms-kapi.h"
#include "nvkms-kapi-private.h"

static struct ak_semaphore *core;
static struct queue events;

/* ---- settings, with the defaults of the Linux driver ---- */

NvBool nvkms_test_fail_alloc_core_channel(enum FailAllocCoreChannelMethod m) { return NV_FALSE; }
NvBool nvkms_conceal_vrr_caps(void) { return NV_FALSE; }
NvBool nvkms_output_rounding_fix(void) { return NV_TRUE; }
NvBool nvkms_disable_hdmi_frl(void) { return NV_FALSE; }
NvBool nvkms_disable_vrr_memclk_switch(void) { return NV_FALSE; }
NvBool nvkms_hdmi_deepcolor(void) { return NV_TRUE; }
NvBool nvkms_opportunistic_display_sync(void) { return NV_TRUE; }
enum NvKmsDebugForceColorSpace nvkms_debug_force_color_space(void) { return NVKMS_DEBUG_FORCE_COLOR_SPACE_NONE; }
NvBool nvkms_enable_overlay_layers(void) { return NV_TRUE; }
NvBool nvkms_debug_logging(void) { return NV_FALSE; }
NvBool nvkms_allow_write_combining(void) { return NV_TRUE; }
NvBool nvkms_kernel_supports_syncpts(void) { return NV_FALSE; }
NvBool nvkms_syncpt_op(enum NvKmsSyncPtOp op, NvKmsSyncPtOpParams *p) { return NV_FALSE; }

/* ---- memory, text, time ---- */

void *nvkms_alloc(size_t n, NvBool zero) { return ak_alloc(n); }
void nvkms_free(void *p, size_t n) { ak_free(p); }
void *nvkms_memset(void *p, NvU8 v, size_t n) { return memset(p, v, n); }
void *nvkms_memcpy(void *to, const void *from, size_t n) { return memcpy(to, from, n); }
void *nvkms_memmove(void *to, const void *from, size_t n) { return memmove(to, from, n); }
int nvkms_memcmp(const void *a, const void *b, size_t n) { return memcmp(a, b, n); }
size_t nvkms_strlen(const char *s) { return strlen(s); }
int nvkms_strcmp(const char *a, const char *b) { return strcmp(a, b); }
int nvkms_vsnprintf(char *s, size_t n, const char *f, va_list ap) { return format(s, n, f, ap); }
int nvkms_snprintf(char *s, size_t n, const char *f, ...)
{
	va_list ap;
	va_start(ap, f);
	int r = format(s, n, f, ap);
	va_end(ap);
	return r;
}
void nvkms_log(const int level, const char *card, const char *text)
{
	say("nvidia-modeset: %s%s%s", level == NVKMS_LOG_LEVEL_ERROR ? "ERROR: " :
	    level == NVKMS_LOG_LEVEL_WARN ? "WARNING: " : "", card, text);
}
void nvkms_usleep(NvU64 us) { ak_sleep_us(us); }
NvU64 nvkms_get_usec(void) { return ak_time_ns() / 1000; }
void nvkms_yield(void) { ak_sleep_us(0); }
int nvkms_copyin(void *to, NvU64 user, size_t n) { return ak_from_user(to, user, n) ? 0 : -14; }
int nvkms_copyout(NvU64 user, const void *from, size_t n) { return ak_to_user(user, from, n) ? 0 : -14; }

/* ---- resource manager ---- */

void nvkms_call_rm(void *ops) { rm_kernel_rmapi_op(&any_stack, ops); }
static struct gpu *gpu_by_id(NvU32 id)
{
	struct gpu *g = gpus;
	while (g && g->nv.gpu_id != id)
		g = g->next;
	return g;
}
/* Cards start with the module and stay started. */
NvBool nvkms_open_gpu(NvU32 id, NvBool reset_aware)
{
	struct gpu *g = gpu_by_id(id);
	return g && g->started ? NV_TRUE : NV_FALSE;
}
void nvkms_close_gpu(NvU32 id, NvBool reset_aware) {}
static void describe(const struct gpu *g, nv_gpu_info_t *info)
{
	memset(info, 0, sizeof *info);
	info->gpu_id = g->nv.gpu_id;
	info->pci_info.bus = g->pci->bus;
	info->pci_info.slot = g->pci->slot;
	info->pci_info.function = g->pci->function;
	info->os_device_ptr = g->pci;
}
NvU32 nvkms_enumerate_gpus(nv_gpu_info_t *info)
{
	NvU32 n = 0;
	for (struct gpu *g = gpus; g && n < NV_MAX_GPUS; g = g->next)
		if (g->started)
			describe(g, &info[n++]);
	return n;
}

/* ---- references and timers ---- */

struct nvkms_ref_ptr { int count; void *ptr; };
struct nvkms_ref_ptr *nvkms_alloc_ref_ptr(void *ptr)
{
	struct nvkms_ref_ptr *r = ak_alloc(sizeof *r);
	if (r)
		*r = (struct nvkms_ref_ptr){ 1, ptr };
	return r;
}
void nvkms_inc_ref(struct nvkms_ref_ptr *r) { __atomic_add_fetch(&r->count, 1, __ATOMIC_RELAXED); }
void *nvkms_dec_ref(struct nvkms_ref_ptr *r)
{
	void *ptr = r->ptr;
	if (!__atomic_sub_fetch(&r->count, 1, __ATOMIC_ACQ_REL))
		ak_free(r);
	return ptr;
}
void nvkms_free_ref_ptr(struct nvkms_ref_ptr *r)
{
	if (r) {
		r->ptr = NULL;
		nvkms_dec_ref(r);
	}
}

struct nvkms_timer_t {
	struct timer timer;
	struct item item;
	nvkms_timer_proc_t *run;
	void *data;
	NvU32 number;
	NvBool by_reference, cancelled, complete; /* under the core lock */
};
static void timer_run(void *arg)
{
	struct nvkms_timer_t *t = arg;
	/* The timer thread queued this and does not touch it afterwards. */
	ak_down(core, AK_FOREVER);
	void *data = t->data;
	if (t->by_reference && !(data = nvkms_dec_ref(data)))
		t->cancelled = NV_TRUE;
	if (!t->cancelled) {
		t->run(data, t->number);
		t->complete = NV_TRUE;
	}
	/* The owner frees a completed handle, a cancelled one is ours. */
	if (t->by_reference || t->cancelled)
		ak_free(t);
	ak_up(core);
}
static void timer_due(void *arg)
{
	struct nvkms_timer_t *t = arg;
	queue_put(&events, &t->item);
}
static struct nvkms_timer_t *timer_new(nvkms_timer_proc_t *run, void *data, NvU32 number, NvU64 us, NvBool ref)
{
	struct nvkms_timer_t *t = ak_alloc(sizeof *t);
	if (!t)
		return NULL;
	t->run = run;
	t->data = data;
	t->number = number;
	t->by_reference = ref;
	t->item = (struct item){ .run = timer_run, .arg = t };
	t->timer = (struct timer){ .run = timer_due, .arg = t };
	if (ref)
		nvkms_inc_ref(data);
	if (us)
		timer_start(&t->timer, us * 1000);
	else
		queue_put(&events, &t->item);
	return t;
}
nvkms_timer_handle_t *nvkms_alloc_timer(nvkms_timer_proc_t *run, void *data, NvU32 number, NvU64 us)
{
	return timer_new(run, data, number, us, NV_FALSE);
}
NvBool nvkms_alloc_timer_with_ref_ptr(nvkms_timer_proc_t *run, struct nvkms_ref_ptr *r, NvU32 number, NvU64 us)
{
	return timer_new(run, r, number, us, NV_TRUE) != NULL;
}
void nvkms_free_timer(nvkms_timer_handle_t *t)
{
	if (!t)
		return;
	if (t->complete)
		ak_free(t);
	else
		t->cancelled = NV_TRUE;
}

/* ---- clients ---- */

struct nvkms_per_open { void *data; struct item changed; };
static void client_changed(void *device) { nvKmsKapiHandleEventQueueChange(device); }
void nvkms_event_queue_changed(nvkms_per_open_handle_t *open, NvBool available)
{
	struct nvkms_per_open *o = open;
	if (available)
		queue_put(&events, &o->changed);
}
struct nvkms_per_open *nvkms_open_from_kapi(struct NvKmsKapiDevice *device)
{
	struct nvkms_per_open *o = ak_alloc(sizeof *o);
	if (!o)
		return NULL;
	o->changed = (struct item){ .run = client_changed, .arg = device };
	ak_down(core, AK_FOREVER);
	o->data = nvKmsOpen(1, NVKMS_CLIENT_KERNEL_SPACE, o);
	ak_up(core);
	if (!o->data) {
		ak_free(o);
		o = NULL;
	}
	return o;
}
void nvkms_close_from_kapi(struct nvkms_per_open *o)
{
	ak_down(core, AK_FOREVER);
	nvKmsClose(o->data);
	o->data = NULL;
	ak_up(core);
	queue_flush(&events);
	ak_free(o);
}
NvBool nvkms_ioctl_from_kapi(struct nvkms_per_open *o, NvU32 command, void *data, const size_t bytes)
{
	ak_down(core, AK_FOREVER);
	NvBool ok = o->data && nvKmsIoctl(o->data, command, (uintptr_t)data, bytes);
	ak_up(core);
	return ok;
}
NvBool nvkms_ioctl_from_kapi_try_pmlock(struct nvkms_per_open *o, NvU32 command, void *data, const size_t bytes)
{
	return nvkms_ioctl_from_kapi(o, command, data, bytes);
}
void *nvkms_get_per_open_data(int fd) { return NULL; }
NvBool nvkms_fd_is_nvidia_chardev(int fd) { return NV_FALSE; }

nvkms_sema_handle_t *nvkms_sema_alloc(void) { return (nvkms_sema_handle_t *)ak_semaphore_new(1); }
void nvkms_sema_free(nvkms_sema_handle_t *s) { ak_semaphore_free((struct ak_semaphore *)s); }
void nvkms_sema_down(nvkms_sema_handle_t *s) { ak_down((struct ak_semaphore *)s, AK_FOREVER); }
void nvkms_sema_up(nvkms_sema_handle_t *s) { ak_up((struct ak_semaphore *)s); }

struct nvkms_backlight_device *nvkms_register_backlight(NvU32 card, NvU32 display, void *driver, NvU32 now)
{
	return NULL;
}
void nvkms_unregister_backlight(struct nvkms_backlight_device *b) {}

int modeset_init(void)
{
	core = ak_semaphore_new(1);
	if (!core || !queue_init(&events))
		return 0;
	ak_down(core, AK_FOREVER);
	NvBool ok = nvKmsModuleLoad();
	ak_up(core);
	if (!ok) {
		say("nvidia-modeset: the display core does not start");
		return 0;
	}
	for (struct gpu *g = gpus; g; g = g->next)
		if (g->started) {
			nv_gpu_info_t info;
			describe(g, &info);
			nvKmsKapiProbe(&info);
		}
	say("nvidia-modeset: display core ready");
	picture_show();
	return 1;
}
