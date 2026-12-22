/* SPDX-License-Identifier: MIT
 * Checks the Linux functions of drivers/linuxkpi inside a guest:
 *   scripts/build_drm_module.py --test tests/drivers/linuxkpi.c
 *   tests/drivers/module_boot.py --module build/amdgpu/linuxkpi.mod --log FILE */
#include <sys/param.h>
#include <sys/kernel.h>
#include <vm/vm.h>
#include <vm/pmap.h>
#include <linux/completion.h>
#include <linux/delay.h>
#include <linux/dma-mapping.h>
#include <linux/firmware.h>
#include <linux/hrtimer.h>
#include <linux/idr.h>
#include <linux/io.h>
#include <linux/jiffies.h>
#include <linux/kref.h>
#include <linux/kthread.h>
#include <linux/ktime.h>
#include <linux/mm.h>
#include <linux/mutex.h>
#include <linux/pci.h>
#include <linux/rcupdate.h>
#include <linux/rwsem.h>
#include <linux/scatterlist.h>
#include <linux/shmem_fs.h>
#include <linux/fs.h>
#include <linux/slab.h>
#include <linux/timer.h>
#include <linux/vmalloc.h>
#include <linux/wait.h>
#include <linux/workqueue.h>
#include <linux/ww_mutex.h>
#include <linux/xarray.h>
#include <asm/fpu/api.h>
#include <asm/processor.h>
#include <anyos_module.h>

static int failures;
#define CHECK(what) do { \
	if (!(what)) { \
		failures++; \
		printf("MODTEST wrong in line %d: %s\n", __LINE__, #what); \
	} \
} while (0)

/* ---- memory ---- */

/* Items of a cache are empty, aligned, and none reaches into another. */
static void caches(void)
{
	enum { ITEMS = 400 };
	static uint8_t *items[ITEMS];
	static void *between[ITEMS]; /* 32 bytes in the kernel, so items get to all places in a page */
	static const unsigned sizes[] = { 72, 640, 1240, 2000 };
	unsigned dirty = 0, shared = 0, askew = 0;
	for (unsigned round = 0; round < 4 * ARRAY_SIZE(sizes); round++) {
		unsigned bytes = sizes[round % ARRAY_SIZE(sizes)];
		struct kmem_cache *cache = kmem_cache_create("test", bytes, 0, SLAB_HWCACHE_ALIGN, NULL);
		for (unsigned i = 0; i < ITEMS; i++) {
			between[i] = ak_alloc(8);
			items[i] = kmem_cache_zalloc(cache, GFP_KERNEL);
			askew += ((uintptr_t)items[i] & 63) != 0;
			dirty += memchr_inv(items[i], 0, bytes) != NULL;
			memset(items[i], i | 1, bytes);
		}
		for (unsigned i = 0; i < ITEMS; i++) {
			shared += memchr_inv(items[i], i | 1, bytes) != NULL;
			kmem_cache_free(cache, items[i]);
			ak_free(between[i]);
		}
		kmem_cache_destroy(cache);
	}
	printf("MODTEST caches: %u not empty, %u overwritten, %u not aligned\n", dirty, shared, askew);
	CHECK(dirty == 0 && shared == 0 && askew == 0);
}

static void memory(void)
{
	static const size_t sizes[] = { 1, 24, 4080, 4096, 5000, 65536, 262144, 3 << 20, 40 << 20 };
	for (size_t i = 0; i < ARRAY_SIZE(sizes); i++) {
		char *p = kvzalloc(sizes[i], GFP_KERNEL);
		CHECK(p != NULL && ksize(p) >= sizes[i]);
		CHECK(p[0] == 0 && p[sizes[i] - 1] == 0);
		memset(p, 0x5a, sizes[i]);
		p = krealloc(p, sizes[i] + 100, GFP_KERNEL);
		CHECK(p[0] == 0x5a && p[sizes[i] - 1] == 0x5a);
		kvfree(p);
	}
	/* The kernel's heap may grow meanwhile, and the system is still starting.
	 * A leak would show in every round. */
	uint64_t total, before, after;
	long lost = LONG_MAX;
	for (int round = 0; round < 6 && lost >= 256 << 10; round++) {
		ak_memory(&total, &before);
		for (int n = 0; n < 50; n++) {
			void *a = kmalloc(300000, GFP_KERNEL), *b = vmalloc(20 << 20), *c = kmalloc(8192, GFP_KERNEL);
			CHECK(a != NULL && b != NULL && c != NULL && vtophys(c) % PAGE_SIZE == 0);
			kfree(c);
			vfree(b);
			kfree(a);
		}
		ak_memory(&total, &after);
		lost = MIN(lost, (long)before - (long)after);
	}
	CHECK(lost < 256 << 10);

	for (int order = 0; order <= 10; order++) {
		struct page *page = alloc_pages(GFP_KERNEL | __GFP_ZERO, order);
		CHECK(page != NULL && page_to_phys(page) % (PAGE_SIZE << order) == 0);
		CHECK(page_to_phys(page + (1 << order) - 1) == page_to_phys(page) + (PAGE_SIZE << order) - PAGE_SIZE);
		CHECK(virt_to_page(page_address(page)) == page);
		__free_pages(page, order);
	}
	struct page *pages[5];
	for (int i = 0; i < 5; i++) {
		pages[i] = alloc_page(GFP_KERNEL);
		*(int *)page_address(pages[i]) = i;
	}
	char *joined = vmap(pages, 5, VM_MAP, PAGE_KERNEL);
	CHECK(joined != NULL);
	for (int i = 0; joined != NULL && i < 5; i++)
		CHECK(*(int *)(joined + i * PAGE_SIZE) == i);
	vunmap(joined);
	for (int i = 0; i < 5; i++)
		__free_page(pages[i]);

	struct device dev = { 0 };
	dma_addr_t address;
	void *p = dma_alloc_coherent(&dev, 3 * PAGE_SIZE, &address, GFP_KERNEL);
	CHECK(p != NULL && address == vtophys(p));
	dma_free_coherent(&dev, 3 * PAGE_SIZE, p, address);
}

/* ---- threads, locks and waiting ---- */

static DEFINE_MUTEX(mutex);
static DECLARE_RWSEM(rwsem);
static DEFINE_SPINLOCK(spin);
static int plain[3];
static atomic_t done;
static DECLARE_WAIT_QUEUE_HEAD(queue);

static int contend(void *arg)
{
	for (int i = 0; i < 20000; i++) {
		mutex_lock(&mutex);
		plain[0]++;
		mutex_unlock(&mutex);
		spin_lock(&spin);
		plain[1]++;
		spin_unlock(&spin);
		if (i % 4 == 0) {
			down_write(&rwsem);
			plain[2]++;
			up_write(&rwsem);
		} else {
			down_read(&rwsem);
			up_read(&rwsem);
		}
	}
	atomic_inc(&done);
	wake_up(&queue);
	return 0;
}
/* Two threads that want the same lock, one always waits for the other. */
static struct ww_class contended_class = { "contended" };
static struct ww_mutex contended;
static int contend_ww(void *arg)
{
	for (int i = 0; i < 20; i++) {
		ww_mutex_lock(&contended, NULL);
		msleep(1);
		ww_mutex_unlock(&contended);
	}
	atomic_inc(&done);
	return 0;
}
static int until_stopped(void *arg)
{
	while (!kthread_should_stop()) {
		set_current_state(TASK_INTERRUPTIBLE);
		if (!kthread_should_stop())
			schedule();
		__set_current_state(TASK_RUNNING);
	}
	return 42;
}
static void threads(void)
{
	for (int i = 0; i < 6; i++)
		CHECK(!IS_ERR(kthread_run(contend, NULL, "contend%d", i)));
	CHECK(wait_event_timeout(queue, atomic_read(&done) == 6, 20 * HZ) != 0);
	CHECK(plain[0] == 120000 && plain[1] == 120000 && plain[2] == 30000);

	struct task_struct *task = kthread_run(until_stopped, NULL, "stop me");
	msleep(5);
	CHECK(kthread_stop(task) == 42);

	unsigned long start = jiffies;
	CHECK(wait_event_timeout(queue, false, msecs_to_jiffies(50)) == 0);
	CHECK(jiffies - start >= 45 && jiffies - start < 500);
	start = jiffies;
	schedule_timeout_uninterruptible(20);
	CHECK(jiffies - start >= 18);
	uint64_t before = ktime_get_raw_ns(), between = local_clock();
	CHECK(before <= between && between <= ktime_get_raw_ns());

	ww_mutex_init(&contended, &contended_class);
	atomic_set(&done, 0);
	for (int i = 0; i < 2; i++)
		kthread_run(contend_ww, NULL, "contend-ww");
	for (int i = 0; i < 200 && atomic_read(&done) != 2; i++)
		msleep(10);
	CHECK(atomic_read(&done) == 2);

	static struct ww_class class = { "test" };
	struct ww_mutex a, b;
	struct ww_acquire_ctx order;
	ww_mutex_init(&a, &class);
	ww_mutex_init(&b, &class);
	ww_acquire_init(&order, &class);
	CHECK(ww_mutex_lock(&a, &order) == 0 && ww_mutex_lock(&b, &order) == 0);
	CHECK(ww_mutex_lock(&a, &order) == -EALREADY);
	ww_mutex_unlock(&a);
	ww_mutex_unlock(&b);
	ww_acquire_fini(&order);
}

/* ---- work and timers ---- */

static struct completion finished;
static atomic_t runs, rcu_runs, timer_runs, hr_runs;

static void work_function(struct work_struct *work) { atomic_inc(&runs); }
static void last_work(struct work_struct *work)
{
	atomic_inc(&runs);
	complete(&finished);
}
static void timer_function(struct timer_list *t)
{
	if (atomic_inc_return(&timer_runs) < 5)
		mod_timer(t, jiffies + 2);
}
static enum hrtimer_restart hr_function(struct hrtimer *t)
{
	if (atomic_inc_return(&hr_runs) >= 5)
		return HRTIMER_NORESTART;
	hrtimer_forward_now(t, ms_to_ktime(2));
	return HRTIMER_RESTART;
}
static void rcu_function(struct rcu_head *head) { atomic_inc(&rcu_runs); }

static void work(void)
{
	static struct work_struct many[32];
	struct delayed_work later, never;
	struct workqueue_struct *ordered = alloc_ordered_workqueue("test", 0);
	CHECK(ordered != NULL);
	for (int i = 0; i < 32; i++) {
		INIT_WORK(&many[i], work_function);
		CHECK(queue_work(i & 1 ? ordered : system_wq, &many[i]));
	}
	for (int i = 0; i < 32; i++)
		flush_work(&many[i]);
	CHECK(atomic_read(&runs) == 32);
	unsigned long start = jiffies;
	init_completion(&finished);
	INIT_DELAYED_WORK(&later, last_work);
	INIT_DELAYED_WORK(&never, last_work);
	queue_delayed_work(ordered, &later, 30);
	queue_delayed_work(ordered, &never, 100000);
	CHECK(wait_for_completion_timeout(&finished, 5 * HZ) != 0);
	CHECK(jiffies - start >= 28 && jiffies - start < 1000);
	CHECK(cancel_delayed_work_sync(&never));
	CHECK(!cancel_delayed_work_sync(&later));
	destroy_workqueue(ordered);
	CHECK(atomic_read(&runs) == 33);

	struct timer_list timer, unused;
	timer_setup(&timer, timer_function, 0);
	timer_setup(&unused, timer_function, 0);
	mod_timer(&timer, jiffies + 2);
	mod_timer(&unused, jiffies + 100000);
	CHECK(timer_pending(&unused) && del_timer_sync(&unused) && !timer_pending(&unused));
	struct hrtimer hr;
	hrtimer_init(&hr, CLOCK_MONOTONIC, HRTIMER_MODE_REL);
	hr.function = hr_function;
	hrtimer_start(&hr, ms_to_ktime(2), HRTIMER_MODE_REL);
	msleep(100);
	CHECK(atomic_read(&timer_runs) == 5 && atomic_read(&hr_runs) == 5);
	del_timer_sync(&timer);
	hrtimer_cancel(&hr);

	struct rcu_head head;
	rcu_read_lock();
	rcu_read_unlock();
	call_rcu(&head, rcu_function);
	rcu_barrier();
	CHECK(atomic_read(&rcu_runs) == 1);
	synchronize_rcu();
}

/* ---- the rest ---- */

static void others(void)
{
	struct xarray array;
	xa_init_flags(&array, XA_FLAGS_ALLOC);
	u32 id;
	for (unsigned long i = 0; i < 1000; i++)
		CHECK(xa_err(xa_store(&array, i * 77, (void *)(i * 16 + 16), GFP_KERNEL)) == 0);
	CHECK(xa_load(&array, 77 * 500) == (void *)(500 * 16 + 16) && xa_load(&array, 5) == NULL);
	CHECK(xa_alloc(&array, &id, &array, xa_limit_32b, GFP_KERNEL) == 0 && id == 1);
	xa_destroy(&array);
	struct idr idr;
	idr_init(&idr);
	CHECK(idr_alloc(&idr, &idr, 5, 10, GFP_KERNEL) == 5 && idr_find(&idr, 5) == &idr);
	idr_destroy(&idr);

	char text[80];
	snprintf(text, sizeof(text), "%s %5d %#x %llu %pM", "text", -42, 255, 1ull << 40, "\1\2\3\4\5\6");
	CHECK(strncmp(text, "text   -42 0xff 1099511627776", 29) == 0);

	/* The bus numbers of the guest are known: a host bridge at 00:00.0. */
	struct pci_dev *bridge = pci_get_domain_bus_and_slot(0, 0, 0);
	u32 id_register = 0;
	CHECK(bridge != NULL && bridge->vendor == 0x8086);
	if (bridge != NULL) {
		CHECK(pci_read_config_dword(bridge, 0, &id_register) == 0);
		CHECK(id_register == ((u32)bridge->device << 16 | bridge->vendor));
		const struct firmware *fw;
		CHECK(request_firmware(&fw, "amdgpu/none.bin", &bridge->dev) == -ENOENT);
		pci_dev_put(bridge);
	}

	struct pci_dev *screen = pci_get_base_class(PCI_BASE_CLASS_DISPLAY, NULL);
	CHECK(screen != NULL && pci_resource_len(screen, 0) != 0);
	size_t bytes = 0;
	const uint8_t *rom = screen != NULL ? pci_map_rom(screen, &bytes) : NULL;
	printf("MODTEST ROM %p, %zu bytes\n", rom, bytes);
	if (rom != NULL) {
		CHECK(rom[0] == 0x55 && rom[1] == 0xaa && bytes >= 32768);
		pci_unmap_rom(screen, (void *)rom);
	}

	ktime_t start = ktime_get();
	udelay(200);
	CHECK(ktime_us_delta(ktime_get(), start) >= 199);

	CHECK(boot_cpu_has(X86_FEATURE_HYPERVISOR)); /* amdgpu has to notice */
	uint32_t rounding = 0;
	kernel_fpu_begin();
	__asm __volatile("cvtsi2sd %0, %%xmm3; sqrtsd %%xmm3, %%xmm3" : : "r"(144));
	ak_sleep_us(3000); /* registers have to survive a switch */
	__asm __volatile("cvtsd2si %%xmm3, %0" : "=r"(rounding));
	kernel_fpu_end();
	CHECK(rounding == 12);
}

/* The first round also lets the kernel's heap grow, the second gives all back. */
static void shared_memory(int round)
{
	uint64_t total, before, after;
	ak_memory(&total, &before);
	struct file *f = shmem_file_setup("test", 1000 * PAGE_SIZE - 5, 0);
	CHECK(!IS_ERR(f));
	bool zero = true, same = true;
	for (int i = 0; i < 1000; i++) {
		struct page *page = shmem_read_mapping_page(f->f_shmem, i);
		CHECK(!IS_ERR(page));
		u32 *p = page_address(page);
		zero &= p[0] == 0 && p[1023] == 0;
		p[7] = i;
		put_page(page);
	}
	for (int i = 0; i < 1000; i++) {
		struct page *page = shmem_read_mapping_page(f->f_shmem, i);
		same &= ((u32 *)page_address(page))[7] == i;
		put_page(page);
	}
	CHECK(zero && same);
	CHECK(IS_ERR(shmem_read_mapping_page(f->f_shmem, 1000)));

	/* A page in use outlives its place in the file. */
	struct page *held = shmem_read_mapping_page(f->f_shmem, 500), *kept = shmem_read_mapping_page(f->f_shmem, 499);
	shmem_truncate_range(f->f_shmem, 500 * PAGE_SIZE, (loff_t)-1);
	struct page *fresh = shmem_read_mapping_page(f->f_shmem, 500);
	CHECK(fresh != held && ((u32 *)page_address(fresh))[7] == 0 && ((u32 *)page_address(held))[7] == 500);
	put_page(kept);
	kept = shmem_read_mapping_page(f->f_shmem, 499);
	CHECK(((u32 *)page_address(kept))[7] == 499);

	/* The same pages under one address, by number */
	unsigned long numbers[2] = { page_to_pfn(kept), page_to_pfn(held) };
	u32 *both = vmap_pfn(numbers, 2, PAGE_KERNEL);
	CHECK(both != NULL && is_vmalloc_addr(both) && both[7] == 499 && both[1024 + 7] == 500);
	vunmap(both);
	CHECK(!is_vmalloc_addr(both));
	put_page(kept);
	put_page(fresh);
	fput(f);
	CHECK(((u32 *)page_address(held))[7] == 500);
	put_page(held);
	rcu_barrier();
	msleep(50);
	ak_memory(&total, &after);
	CHECK(round == 0 || before < after + (1 << 20));
}

static void test(void *arg)
{
	memory();
	for (int round = 0; round < 2; round++)
		shared_memory(round);
	caches();
	printf("MODTEST memory checked\n");
	threads();
	printf("MODTEST threads checked\n");
	work();
	printf("MODTEST work checked\n");
	others();
	printf(failures == 0 ? "MODTEST PASS\n" : "MODTEST FAIL, %d errors\n", failures);
}
SYSINIT(linuxkpi_test, SI_SUB_LAST, SI_ORDER_ANY, test, NULL);
