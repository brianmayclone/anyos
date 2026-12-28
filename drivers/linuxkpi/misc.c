/* SPDX-License-Identifier: MIT
 * Text, settings, firmware files, processor data, floating point and the
 * start of the module. */
#include "glue.h"
#include <sys/bus.h>
#include <sys/firmware.h>
#include <sys/module.h>
#include <sys/power.h>
#include <sys/priv.h>
#include <sys/random.h>
#include <sys/reboot.h>
#include <sys/sbuf.h>
#include <sys/sysctl.h>
#include <machine/fpu.h>
#include <machine/md_var.h>
#include <machine/specialreg.h>
#include <contrib/dev/acpica/include/acpi.h>
#include <linux/debugfs.h>
#include <linux/sched.h>
#include <linux/suspend.h>
#include <linux/backlight.h>
#include <linux/err.h>
#include <linux/shmem_fs.h>
#include <sys/conf.h>
#include <sys/domainset.h>
#include <sys/gtaskqueue.h>
#include <sys/linker.h>
#include <linux/uuid.h>
#include <acpi/acpi_bus.h>
#include <machine/metadata.h>
#undef firmware

/* ---- text ---- */

static struct raw_lock text_lock;
static char line[1024];
static size_t used;

static void put(int c, void *arg)
{
	if (c != '\n' && c != '\r')
		line[used++] = c == '\t' ? ' ' : c;
	if ((c == '\n' && used != 0) || used == sizeof(line) - 1) {
		line[used] = 0;
		used = 0;
		ak_log(line);
	}
}
int vprintf(const char *fmt, va_list ap)
{
	/* Linux puts the level in front, as in "<6>text". */
	if (fmt[0] == '<' && fmt[1] >= '0' && fmt[1] <= '9' && fmt[2] == '>')
		fmt += 3;
	raw_lock(&text_lock);
	int n = kvprintf(fmt, put, NULL, 10, ap);
	raw_unlock(&text_lock);
	return n;
}
int printf(const char *fmt, ...)
{
	va_list ap;
	va_start(ap, fmt);
	int n = vprintf(fmt, ap);
	va_end(ap);
	return n;
}
void log(int level, const char *fmt, ...)
{
	va_list ap;
	va_start(ap, fmt);
	vprintf(fmt, ap);
	va_end(ap);
}
/* The thread stops here. The rest of the system goes on, only this driver is
 * unusable from then on. */
void panic(const char *fmt, ...)
{
	char text[400];
	va_list ap;
	va_start(ap, fmt);
	vsnprintf(text, sizeof(text), fmt, ap);
	va_end(ap);
	text_lock.taken = 0;
	printf("\ndriver stopped: %s (thread %u, called from %p)\n", text, ak_thread_id(),
	    __builtin_return_address(0));
	for (;;)
		ak_sleep_us(1000000);
}
const char *panicstr;
u_char __read_frequently kdb_active;
bool scheduler_stopped;
int doadump(boolean_t textdump) { return ENXIO; }
void shutdown_nice(int how) { panic("the driver asked for a restart"); }
const char osrelease[] = "15.0";
int bootverbose;

/* ---- settings ----
 * Nobody can change them, drivers run with their defaults. */

struct sysctl_oid sysctl___compat, sysctl___dev, sysctl___hw, sysctl___kern;
struct sysctl_oid_list sysctl__children;
static struct sysctl_oid any_setting;

struct sysctl_oid *sysctl_add_oid(struct sysctl_ctx_list *list, struct sysctl_oid_list *parent, int number,
    const char *name, int kind, void *arg1, intmax_t arg2, int (*handler)(SYSCTL_HANDLER_ARGS),
    const char *fmt, const char *text, const char *label)
{
	return &any_setting;
}
int sysctl_remove_oid(struct sysctl_oid *oid, int del, int recurse) { return 0; }
int sysctl_remove_name(struct sysctl_oid *parent, const char *name, int del, int recurse) { return 0; }
int sysctl_ctx_init(struct sysctl_ctx_list *list)
{
	TAILQ_INIT(list);
	return 0;
}
int sysctl_ctx_free(struct sysctl_ctx_list *list) { return 0; }
struct sysctl_oid *sysctl_oid_list_RB_MINMAX(struct sysctl_oid_list *list, int which) { return NULL; }
struct sysctl_oid *sysctl_oid_list_RB_NEXT(struct sysctl_oid *oid) { return NULL; }
#define HANDLER(name) int name(SYSCTL_HANDLER_ARGS) { return ENOENT; }
HANDLER(sysctl_handle_64)
HANDLER(sysctl_handle_bool)
HANDLER(sysctl_handle_int)
HANDLER(sysctl_handle_long)
HANDLER(sysctl_handle_opaque)
HANDLER(sysctl_handle_string)

char *kern_getenv(const char *name) { return NULL; }
int kern_setenv(const char *name, const char *value) { return 0; }
int testenv(const char *name) { return 0; }
int getenv_int(const char *name, int *value) { return 0; }
int getenv_long(const char *name, long *value) { return 0; }
/* Programs need root for what the drivers reserve, the drivers do not. */
int priv_check(struct thread *td, int what)
{
	return ak_process(NULL) == 0 || ak_privileged() ? 0 : EPERM;
}
void devctl_notify(const char *system, const char *subsystem, const char *type, const char *text) {}

struct dentry *debugfs_create_dir(const char *name, struct dentry *parent) { return NULL; }
struct dentry *debugfs_create_file(const char *name, umode_t mode, struct dentry *parent, void *data,
    const struct file_operations *fops)
{
	return NULL;
}
struct dentry *debugfs_create_file_size(const char *name, umode_t mode, struct dentry *parent, void *data,
    const struct file_operations *fops, loff_t bytes)
{
	return NULL;
}
struct dentry *debugfs_create_file_unsafe(const char *name, umode_t mode, struct dentry *parent, void *data,
    const struct file_operations *fops)
{
	return NULL;
}
struct dentry *debugfs_create_symlink(const char *name, struct dentry *parent, const char *to) { return NULL; }
struct dentry *debugfs_create_blob(const char *name, umode_t mode, struct dentry *parent,
    struct debugfs_blob_wrapper *value)
{
	return NULL;
}
struct dentry *debugfs_lookup(const char *name, struct dentry *parent) { return NULL; }
void debugfs_create_bool(const char *name, umode_t mode, struct dentry *parent, bool *value) {}
void debugfs_create_u32(const char *name, umode_t mode, struct dentry *parent, uint32_t *value) {}
void debugfs_create_x32(const char *name, umode_t mode, struct dentry *parent, uint32_t *value) {}
void debugfs_create_atomic_t(const char *name, umode_t mode, struct dentry *parent, atomic_t *value) {}
void debugfs_remove(struct dentry *entry) {}
void debugfs_remove_recursive(struct dentry *entry) {}

/* ---- firmware, tables, random numbers, power ---- */

const struct firmware *firmware_get_flags(const char *name, uint32_t flags)
{
	/* The caller also tries shortened names, only the full one is a file. */
	if (strchr(name, '/') == NULL)
		return NULL;
	char path[160];
	snprintf(path, sizeof(path), "/System/Drivers/firmware/%s", name);
	struct firmware *file = malloc(sizeof(*file), M_TEMP, M_WAITOK | M_ZERO);
	file->data = ak_file(path, &file->datasize);
	if (file->data == NULL) {
		free(file, M_TEMP);
		return NULL;
	}
	return file;
}
void firmware_put(const struct firmware *file, int flags)
{
	ak_free(__DECONST(void *, file->data));
	free(__DECONST(void *, file), M_TEMP);
}
/* The copy stays allocated, callers keep pointers into it. */
ACPI_STATUS AcpiGetTable(char *signature, UINT32 instance, ACPI_TABLE_HEADER **out)
{
	size_t bytes;
	*out = ak_acpi(signature, instance - 1, &bytes);
	return *out != NULL ? AE_OK : AE_NOT_FOUND;
}
void arc4random_buf(void *p, size_t bytes) { ak_random(p, bytes); }
uint32_t arc4random_uniform(uint32_t limit)
{
	uint64_t v;
	ak_random(&v, sizeof(v));
	return limit != 0 ? v % limit : 0;
}
/* Callers take the slow way through copyin and copyout then. */
/* For callers that hold locks which resolving a page fault needs as well. */
int copyin_nofault(const void *user, void *to, size_t bytes)
{
	return ak_user_present((uintptr_t)user, bytes, 0) ? copyin(user, to, bytes) : EFAULT;
}
int copyout_nofault(const void *from, void *user, size_t bytes)
{
	return ak_user_present((uintptr_t)user, bytes, 1) ? copyout(from, user, bytes) : EFAULT;
}
int vm_fault_disable_pagefaults(void)
{
	int old = curthread->td_pflags & TDP_NOFAULTING;
	curthread->td_pflags |= TDP_NOFAULTING;
	return old;
}
void vm_fault_enable_pagefaults(int old) { curthread->td_pflags = (curthread->td_pflags & ~TDP_NOFAULTING) | old; }
static bool may_touch(uintptr_t user, size_t bytes, int write)
{
	return (curthread->td_pflags & TDP_NOFAULTING) == 0 || ak_user_present(user, bytes, write);
}
uint64_t tsc_freq;
int power_profile_get_state(void) { return POWER_PROFILE_PERFORMANCE; }
suspend_state_t pm_suspend_target_state = PM_SUSPEND_ON;
uint32_t acpi_target_system_state(void)
{
	return pm_suspend_target_state == PM_SUSPEND_MEM ? ACPI_STATE_S3 : ACPI_STATE_S0;
}

/* Without AML the firmware offers no methods for the card. */
ACPI_HANDLE bsd_acpi_get_handle(device_t dev) { return NULL; }
ACPI_STATUS AcpiGetHandle(ACPI_HANDLE parent, const char *path, ACPI_HANDLE *out) { return AE_NOT_FOUND; }
int register_acpi_notifier(struct notifier_block *nb) { return 0; }
int unregister_acpi_notifier(struct notifier_block *nb) { return 0; }
struct acpi_device *lkpi_acpi_dev_get_first_match_dev(const char *hid, const char *uid, int64_t hrv)
{
	return NULL;
}
ACPI_TABLE_FADT AcpiGbl_FADT;
linker_file_t __this_linker_file;

/* The picture the firmware left on the screen, drivers keep its memory. */
caddr_t preload_kmdp;
caddr_t preload_search_info(caddr_t module, int what)
{
	static struct efi_fb fb;
	struct ak_screen screen;
	if (what != (MODINFO_METADATA | MODINFOMD_EFI_FB) || !ak_screen(&screen))
		return NULL;
	fb.fb_addr = screen.address;
	fb.fb_size = (uint64_t)screen.pitch * screen.height;
	fb.fb_width = screen.width;
	fb.fb_height = screen.height;
	fb.fb_stride = screen.pitch / 4;
	return (caddr_t)&fb;
}
const char *video_get_options(const char *connector) { return NULL; }
int aperture_remove_conflicting_devices(uint64_t base, uint64_t bytes, const char *name) { return 0; }
int aperture_remove_conflicting_pci_devices(struct pci_dev *dev, const char *name) { return 0; }
void vt_freeze_main_vd(unsigned long base, unsigned long bytes) {}
void vt_unfreeze_main_vd(void) {}
struct drm_device;
bool drm_panic_is_enabled(struct drm_device *dev) { return false; }
void drm_panic_register(struct drm_device *dev) {}
void drm_panic_unregister(struct drm_device *dev) {}
void drm_panic_init(void) {}
void drm_panic_exit(void) {}
/* The first display that comes is the built-in one. */
static struct backlight_device *built_in;
static struct sx backlight_lock;
SX_SYSINIT(backlight, &backlight_lock, "brightness");

static uint32_t get_level(void)
{
	struct backlight_device *b = READ_ONCE(built_in);
	if (b == NULL || b->props.max_brightness <= 0)
		return UINT32_MAX;
	return DIV_ROUND_CLOSEST((uint64_t)b->props.brightness * 100, b->props.max_brightness);
}
static int set_level(uint32_t percent)
{
	int error = -ENODEV;
	linux_set_current(curthread);
	sx_xlock(&backlight_lock);
	struct backlight_device *b = built_in;
	if (b != NULL) {
		b->props.brightness = (uint64_t)b->props.max_brightness * MIN(percent, 100) / 100;
		if (percent != 0 && b->props.brightness == 0)
			b->props.brightness = 1;
		error = b->ops->update_status(b);
	}
	sx_xunlock(&backlight_lock);
	return error == 0;
}
struct backlight_device *linux_backlight_device_register(const char *name, struct device *dev, void *data,
    const struct backlight_ops *ops, struct backlight_properties *props)
{
	struct backlight_device *b = malloc(sizeof(*b), M_TEMP, M_WAITOK | M_ZERO);
	*b = (struct backlight_device){ ops, *props, data, dev, NULL };
	sx_xlock(&backlight_lock);
	bool first = built_in == NULL;
	if (first)
		built_in = b;
	sx_xunlock(&backlight_lock);
	if (first) {
		printf("brightness: %s, %u%%\n", name, get_level());
		/* The driver keeps what it finds. A display that was off at the start
		 * would come up dark, and nobody could see how to change that. */
		if (get_level() == 0 && set_level(80))
			printf("brightness: was off, now %u%%\n", get_level());
		ak_backlight(get_level, set_level);
	}
	return b;
}
/* The memory stays: the kernel may just be reading the level. */
void linux_backlight_device_unregister(struct backlight_device *b)
{
	if (IS_ERR_OR_NULL(b))
		return;
	sx_xlock(&backlight_lock);
	bool ours = built_in == b;
	if (ours)
		built_in = NULL;
	sx_xunlock(&backlight_lock);
	if (ours)
		ak_backlight(NULL, NULL);
	else
		free(b, M_TEMP);
}

struct domainset domainset_prefer[MAXMEMDOM], domainset_roundrobin;

/* Device nodes, files.c gives them names. */
void make_dev_args_init_impl(struct make_dev_args *args, size_t bytes)
{
	memset(args, 0, bytes);
	args->mda_size = bytes;
}
static struct mtx device_lock;
MTX_SYSINIT(device_lock, &device_lock, "devices", MTX_DEF);
void dev_lock(void) { mtx_lock(&device_lock); }
void dev_unlock(void) { mtx_unlock(&device_lock); }
int make_dev_s(struct make_dev_args *args, struct cdev **out, const char *fmt, ...)
{
	va_list ap;
	*out = malloc(sizeof(**out), M_TEMP, M_WAITOK | M_ZERO);
	(*out)->si_devsw = args->mda_devsw;
	(*out)->si_drv1 = args->mda_si_drv1;
	(*out)->si_drv2 = args->mda_si_drv2;
	va_start(ap, fmt);
	vsnprintf((*out)->si_name, sizeof((*out)->si_name), fmt, ap);
	va_end(ap);
	dev_lock();
	LIST_INSERT_HEAD(&args->mda_devsw->d_devs, *out, si_list);
	dev_unlock();
	return 0;
}
void destroy_dev(struct cdev *dev)
{
	dev_lock();
	if (dev->si_devsw != NULL)
		LIST_REMOVE(dev, si_list);
	dev_unlock();
	if (dev->si_devsw == NULL)
		ak_device_free((uintptr_t)dev->si_drv2);
	free(dev, M_TEMP);
}
const char *devtoname(struct cdev *dev) { return dev->si_name; }

/* ---- tasklets ----
 * One thread runs all of them. */

struct taskqgroup *qgroup_softirq;
static struct raw_lock tasklet_lock;
static STAILQ_HEAD(, gtask) tasklets = STAILQ_HEAD_INITIALIZER(tasklets);
static struct ak_semaphore *tasklet_queued;
static struct gtask *volatile tasklet_running;

static void run_tasklets(void *arg)
{
	for (;;) {
		raw_lock(&tasklet_lock);
		struct gtask *t = STAILQ_FIRST(&tasklets);
		if (t != NULL) {
			STAILQ_REMOVE_HEAD(&tasklets, ta_link);
			t->ta_flags = 0;
		}
		tasklet_running = t;
		raw_unlock(&tasklet_lock);
		if (t != NULL)
			t->ta_func(t->ta_context);
		else
			ak_down(tasklet_queued, AK_FOREVER);
	}
}
int grouptaskqueue_enqueue(struct gtaskqueue *queue, struct gtask *t)
{
	raw_lock(&tasklet_lock);
	if (t->ta_flags == 0) {
		t->ta_flags = 1;
		STAILQ_INSERT_TAIL(&tasklets, t, ta_link);
	}
	raw_unlock(&tasklet_lock);
	ak_up(tasklet_queued);
	return 0;
}
int taskqgroup_attach_cpu(struct taskqgroup *group, struct grouptask *t, void *unique, int cpu,
    device_t dev, struct resource *irq, const char *name)
{
	if (tasklet_queued != NULL)
		return 0;
	tasklet_queued = ak_semaphore_new(0);
	struct thread *td = thread_new("tasklets");
	if (td == NULL || !thread_start(td, run_tasklets, NULL))
		panic("no thread for tasklets");
	return 0;
}
void taskqgroup_detach(struct taskqgroup *group, struct grouptask *t) {}
void taskqgroup_drain_all(struct taskqgroup *group)
{
	while (!STAILQ_EMPTY(&tasklets) || tasklet_running != NULL)
		ak_sleep_us(1000);
}

/* ---- memory of programs ---- */

int copyin(const void *user, void *to, size_t bytes)
{
	return may_touch((uintptr_t)user, bytes, 0) && ak_from_user(to, (uintptr_t)user, bytes) ? 0 : EFAULT;
}
int copyout(const void *from, void *user, size_t bytes)
{
	return may_touch((uintptr_t)user, bytes, 1) && ak_to_user((uintptr_t)user, from, bytes) ? 0 : EFAULT;
}

void absent_call(const char *name)
{
	printf("linuxkpi: %s is not implemented (thread %u)\n", name, ak_thread_id());
}

/* ---- processor ---- */

u_int cpu_feature, cpu_feature2, cpu_stdext_feature, cpu_id, cpu_vendor_id, cpu_clflush_line_size;

static void read_processor(void)
{
	u_int r[4];
	do_cpuid(0, r);
	cpu_vendor_id = r[1];
	u_int last = r[0];
	do_cpuid(1, r);
	cpu_id = r[0];
	cpu_clflush_line_size = (r[1] >> 8 & 0xff) * 8;
	cpu_feature2 = r[2];
	cpu_feature = r[3];
	if (last >= 7) {
		cpuid_count(7, 0, r);
		cpu_stdext_feature = r[1];
	}
}

/* Drivers use SSE only between begin and end. A thread of a program may have
 * live registers then, and the kernel switches them like any others. */
void lkpi_kernel_fpu_begin(void)
{
	struct task_struct *task = current;
	if (task->fpu_ctx_level++ != 0)
		return;
	struct thread *td = curthread;
	if (td->td_md.md_usr_fpu_save == NULL)
		td->td_md.md_usr_fpu_save = contigmalloc(PAGE_SIZE, M_TEMP, M_WAITOK, 0, -1ul, PAGE_SIZE, 0);
	uint32_t defaults = 0x1f80;
	__asm __volatile("fxsave64 %0" : "=m"(*(char (*)[512])td->td_md.md_usr_fpu_save));
	__asm __volatile("fninit; ldmxcsr %0" : : "m"(defaults));
}
void lkpi_kernel_fpu_end(void)
{
	if (--current->fpu_ctx_level == 0)
		__asm __volatile("fxrstor64 %0" : : "m"(*(char (*)[512])curthread->td_md.md_usr_fpu_save));
}
void lkpi_fpu_safe_exec(fpu_safe_exec_cb_t func, void *arg) { func(arg); }

/* ---- start ---- */

void module_register_init(const void *arg)
{
	const moduledata_t *m = arg;
	if (m->evhand != NULL && m->evhand(NULL, MOD_LOAD, m->priv) != 0)
		printf("%s: start failed\n", m->name);
}

SET_DECLARE(sysinit_set, struct sysinit);

/* Tests hand a card back before their machine is switched off. */
static void give_back(void)
{
	bus_remove();
	printf("linuxkpi: devices released\n");
}
/* After the last program: no node was open for five seconds. A test that does
 * not use the card gives it back after a minute, one that never ends after five. */
static void give_back_later(void *unused)
{
	for (int second = 0, quiet = 0; second < 300 && quiet < 5; second++) {
		ak_sleep_us(1000000);
		quiet = programs_done(second >= 60) ? quiet + 1 : 0;
	}
	give_back();
}

int anyos_module_init(void)
{
	tsc_freq = ak_cpu_hz();
	memory_start();
	sync_start();
	timer_start();
	read_processor();
	bus_start();
	/* Start functions run by subsystem and order, equal ones as linked. */
	struct sysinit **item;
	uint64_t last = 0;
	for (;;) {
		uint64_t next = UINT64_MAX;
		SET_FOREACH(item, sysinit_set) {
			uint64_t key = (uint64_t)(*item)->subsystem << 32 | (uint32_t)(*item)->order;
			if (key >= last && key < next)
				next = key;
		}
		if (next == UINT64_MAX)
			break;
		SET_FOREACH(item, sysinit_set) {
			if (((uint64_t)(*item)->subsystem << 32 | (uint32_t)(*item)->order) == next)
				(*item)->func((*item)->udata);
		}
		last = next + 1;
	}
	bus_probe();
	printf("linuxkpi: started\n");
	size_t bytes;
	char *wait = ak_file("/System/etc/linuxkpi-unload", &bytes);
	if (wait != NULL && bytes != 0 && wait[0] == 'p') {
		thread_start(thread_new("give back"), give_back_later, NULL);
	} else if (wait != NULL && bytes != 0) {
		ak_sleep_us((wait[0] - '0') * 1000000);
		give_back();
	}
	ak_free(wait);
	return 0;
}
