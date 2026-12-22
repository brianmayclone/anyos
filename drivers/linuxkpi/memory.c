/* SPDX-License-Identifier: MIT
 * Heap, zones, pages, kernel mappings and device addresses. Devices see
 * physical addresses, there is no translation in between. */
#include "glue.h"
#include <vm/vm.h>
#include <vm/pmap.h>
#include <vm/uma.h>
#include <vm/vm_object.h>
#include <vm/vm_page.h>
#include <vm/vm_phys.h>
#include <vm/swap_pager.h>
#include <machine/md_var.h>
#include <linux/dma-mapping.h>
#include <linux/gfp.h>
#include <linux/io.h>
#include <linux/mm.h>
#include <linux/page.h>
#include <linux/scatterlist.h>
#include <linux/shmem_fs.h>
#include <linux/slab.h>
#include <linux/vmalloc.h>
#undef malloc
/* Linux means the other bits by it. */
#undef PAGE_MASK
#define PAGE_MASK (PAGE_SIZE - 1)

MALLOC_DEFINE(M_TEMP, "temp", "");
MALLOC_DEFINE(M_DEVBUF, "devbuf", "");

/* ---- kernel mappings ---- */

struct mapping {
	LIST_ENTRY(mapping) next;
	void *address;
	size_t bytes;
};
static struct { struct mapping *lh_first; } mappings[256]; /* Linux redefines LIST_HEAD */
static struct raw_lock mappings_lock;

static unsigned place(const void *p) { return (uintptr_t)p >> PAGE_SHIFT & 255; }
static void *remember(void *address, size_t bytes)
{
	if (address == NULL)
		return NULL;
	struct mapping *m = ak_alloc(sizeof(*m));
	if (m == NULL) {
		ak_unmap(address, bytes);
		return NULL;
	}
	m->address = address;
	m->bytes = bytes;
	raw_lock(&mappings_lock);
	LIST_INSERT_HEAD(&mappings[place(address)], m, next);
	raw_unlock(&mappings_lock);
	return address;
}
static struct mapping *find(const void *address, bool take)
{
	struct mapping *m;
	raw_lock(&mappings_lock);
	LIST_FOREACH(m, &mappings[place(address)], next) {
		if (m->address == address)
			break;
	}
	if (m != NULL && take)
		LIST_REMOVE(m, next);
	raw_unlock(&mappings_lock);
	return m;
}
static int caching(vm_memattr_t attr)
{
	return attr == VM_MEMATTR_WRITE_BACK ? AK_CACHED :
	    attr == VM_MEMATTR_WRITE_COMBINING ? AK_COMBINED : AK_UNCACHED;
}
void *_ioremap_attr(vm_paddr_t physical, unsigned long size, int attr)
{
	return remember(ak_map_range(physical, size, caching(attr)), size);
}
void iounmap(void *address)
{
	struct mapping *m = find(address, true);
	if (m != NULL) {
		ak_unmap(address, m->bytes);
		ak_free(m);
	}
}
void vunmap(void *address) { iounmap(address); }
void *vmap(struct page **pages, unsigned count, unsigned long flags, int prot)
{
	uint64_t *list = ak_alloc(count * sizeof(*list));
	if (list == NULL)
		return NULL;
	vm_memattr_t attr = pgprot2cachemode(prot);
	if (attr == VM_MEMATTR_WRITE_BACK && count != 0)
		attr = pages[0]->md.pat_mode;
	for (unsigned i = 0; i < count; i++)
		list[i] = VM_PAGE_TO_PHYS(pages[i]);
	void *p = remember(ak_map_pages(list, count, caching(attr)), (size_t)count * PAGE_SIZE);
	ak_free(list);
	return p;
}

void *linuxkpi_vmap_pfn(unsigned long *numbers, unsigned count, int prot)
{
	uint64_t *list = ak_alloc(count * sizeof(*list));
	if (list == NULL)
		return NULL;
	for (unsigned i = 0; i < count; i++)
		list[i] = ptoa(numbers[i]);
	void *p = remember(ak_map_pages(list, count, caching(pgprot2cachemode(prot))), (size_t)count * PAGE_SIZE);
	ak_free(list);
	return p;
}
int is_vmalloc_addr(const void *address) { return find(address, false) != NULL; }

/* ---- heap ----
 * An item keeps its size and origin in front of itself. Runs of pages and
 * mappings start on a page, items of the heap never do. */

struct header { void *base; size_t bytes; };

static void *take_heap(size_t bytes, size_t align)
{
	align = MAX(align, 16);
	/* Once for the header with the way to the boundary, once to leave a page's start. */
	char *base = ak_alloc(bytes + 2 * align + sizeof(struct header));
	if (base == NULL)
		return NULL;
	uintptr_t p = roundup2((uintptr_t)base + sizeof(struct header), align);
	if ((p & PAGE_MASK) == 0)
		p += align;
	((struct header *)p)[-1] = (struct header){ base, bytes };
	return (void *)p;
}
static bool take_run(size_t pages, size_t align, vm_paddr_t limit, uint64_t *out)
{
	uint64_t at;
	size_t all = align > 1 ? pages + align - 1 : pages;
	if (!ak_pages_alloc(all, AK_PAGES_RUN, &at))
		return false;
	uint64_t first = roundup2(at, (uint64_t)align * PAGE_SIZE);
	size_t before = atop(first - at), after = all - pages - before;
	uint64_t end = first + ptoa(pages);
	if (before != 0)
		ak_pages_free(before, AK_PAGES_RUN, &at);
	if (after != 0)
		ak_pages_free(after, AK_PAGES_RUN, &end);
	if (end - 1 > limit) {
		ak_pages_free(pages, AK_PAGES_RUN, &first);
		return false;
	}
	*out = first;
	return true;
}
static void *take_pages(size_t bytes, vm_paddr_t limit, size_t align)
{
	uint64_t at;
	size_t pages = atop(round_page(bytes));
	if (!take_run(pages, MAX(atop(align), 1), limit, &at))
		return NULL;
	PHYS_TO_VM_PAGE(at)->pindex = pages;
	return ak_ram(at);
}
/* Too large for one run: single pages in a mapping. */
static void *take_mapped(size_t bytes)
{
	size_t pages = atop(round_page(bytes));
	uint64_t *list = take_heap(pages * sizeof(*list), 16);
	if (list == NULL)
		return NULL;
	void *p = NULL;
	if (ak_pages_alloc(pages, 0, list)) {
		p = remember(ak_map_pages(list, pages, AK_CACHED), pages * PAGE_SIZE);
		if (p == NULL)
			ak_pages_free(pages, 0, list);
	}
	ak_free(((struct header *)list)[-1].base);
	return p;
}
static void *must(void *p, size_t bytes, int flags)
{
	if (p == NULL && (flags & M_WAITOK))
		panic("no memory for %zu bytes", bytes);
	return p;
}

void *malloc(size_t bytes, struct malloc_type *type, int flags)
{
	return must(bytes >= 64 * PAGE_SIZE ? take_mapped(bytes) : take_heap(bytes, 16), bytes, flags);
}
void *malloc_domainset(size_t bytes, struct malloc_type *type, struct domainset *ds, int flags)
{
	return malloc(bytes, type, flags);
}
void *mallocarray(size_t n, size_t bytes, struct malloc_type *type, int flags)
{
	if (WOULD_OVERFLOW(n, bytes))
		panic("mallocarray: %zu * %zu", n, bytes);
	return malloc(n * bytes, type, flags);
}
void *contigmalloc(unsigned long bytes, struct malloc_type *type, int flags, vm_paddr_t low,
    vm_paddr_t high, unsigned long align, vm_paddr_t boundary)
{
	void *p = take_pages(bytes, high, align);
	/* Without an address limit nobody relies on one run of this size. */
	if (p == NULL && high == -1UL)
		p = take_mapped(bytes);
	return must(p, bytes, flags);
}
void *contigmalloc_domainset(unsigned long bytes, struct malloc_type *type, struct domainset *ds,
    int flags, vm_paddr_t low, vm_paddr_t high, unsigned long align, vm_paddr_t boundary)
{
	return contigmalloc(bytes, type, flags, low, high, align, boundary);
}
size_t malloc_usable_size(const void *p)
{
	if (p == NULL)
		return 0;
	if ((uintptr_t)p & PAGE_MASK)
		return ((const struct header *)p)[-1].bytes;
	struct mapping *m = find(p, false);
	return m != NULL ? m->bytes : ptoa(PHYS_TO_VM_PAGE(ak_physical(p))->pindex);
}
size_t malloc_size(size_t bytes) { return bytes; }
void free(void *p, struct malloc_type *type)
{
	if (p == NULL)
		return;
	if ((uintptr_t)p & PAGE_MASK) {
		ak_free(((struct header *)p)[-1].base);
		return;
	}
	struct mapping *m = find(p, true);
	if (m == NULL) {
		uint64_t at = ak_physical(p);
		ak_pages_free(PHYS_TO_VM_PAGE(at)->pindex, AK_PAGES_RUN, &at);
		return;
	}
	size_t pages = atop(m->bytes);
	uint64_t *list = must(take_heap(pages * sizeof(*list), 16), pages, M_WAITOK);
	for (size_t i = 0; i < pages; i++)
		list[i] = ak_physical((char *)p + ptoa(i));
	ak_unmap(p, m->bytes);
	ak_pages_free(pages, 0, list);
	ak_free(((struct header *)list)[-1].base);
	ak_free(m);
}
void zfree(void *p, struct malloc_type *type)
{
	if (p != NULL)
		explicit_bzero(p, malloc_usable_size(p));
	free(p, type);
}
void *realloc(void *old, size_t bytes, struct malloc_type *type, int flags)
{
	void *p = malloc(bytes, type, flags);
	if (p != NULL && old != NULL) {
		memcpy(p, old, MIN(bytes, malloc_usable_size(old)));
		free(old, type);
	}
	return p;
}
void malloc_init(void *type) {}
void malloc_uninit(void *type) {}
void explicit_bzero(void *p, size_t n)
{
	memset(p, 0, n);
	__compiler_membar();
}

struct uma_zone {
	const char *name;
	size_t bytes, align;
	uma_ctor ctor;
	uma_dtor dtor;
	uma_init init;
	uma_fini fini;
};
u_int uma_get_cache_align_mask(void) { return CACHE_LINE_SIZE - 1; }
uma_zone_t uma_zcreate(const char *name, size_t bytes, uma_ctor ctor, uma_dtor dtor,
    uma_init init, uma_fini fini, int align, uint32_t flags)
{
	struct uma_zone *z = malloc(sizeof(*z), M_TEMP, M_WAITOK);
	*z = (struct uma_zone){ name, bytes, (align == UMA_ALIGN_CACHE ? CACHE_LINE_SIZE - 1 : align) + 1,
		ctor, dtor, init, fini };
	return z;
}
void uma_zdestroy(uma_zone_t z) { free(z, M_TEMP); }
void uma_zfree_arg(uma_zone_t z, void *p, void *arg)
{
	if (p == NULL)
		return;
	if (z->dtor != NULL)
		z->dtor(p, z->bytes, arg);
	if (z->fini != NULL)
		z->fini(p, z->bytes);
	free(p, M_TEMP);
}
void *uma_zalloc_arg(uma_zone_t z, void *arg, int flags)
{
	void *p = z->align < PAGE_SIZE ? take_heap(z->bytes, z->align) : take_pages(z->bytes, -1UL, z->align);
	must(p, z->bytes, flags);
	if (p == NULL)
		return NULL;
	if ((z->init != NULL && z->init(p, z->bytes, flags) != 0) ||
	    (z->ctor != NULL && z->ctor(p, z->bytes, arg, flags) != 0)) {
		free(p, M_TEMP);
		return NULL;
	}
	return p;
}

/* ---- pages ----
 * Page descriptors are made in blocks of 4 MiB when first asked for. That is
 * also the largest order, so descriptors of one allocation are neighbours. */

#define BLOCK_SHIFT 22
#define BLOCK_PAGES (1ul << (BLOCK_SHIFT - PAGE_SHIFT))
#define HALF 13
static struct vm_page **blocks[1 << HALF];

static struct vm_page *page_block(vm_paddr_t physical, bool make)
{
	uint64_t n = physical >> BLOCK_SHIFT;
	if (n >> (2 * HALF) != 0)
		return NULL;
	struct vm_page ***outer = &blocks[n >> HALF];
	if (*outer == NULL) {
		if (!make)
			return NULL;
		void *new = ak_alloc(sizeof(void *) << HALF);
		if (new == NULL)
			return NULL;
		if (!__sync_bool_compare_and_swap(outer, NULL, new))
			ak_free(new);
	}
	struct vm_page **slot = &(*outer)[n & ((1 << HALF) - 1)];
	if (*slot == NULL && make) {
		struct vm_page *new = ak_alloc(BLOCK_PAGES * sizeof(*new));
		if (new == NULL)
			return NULL;
		for (size_t i = 0; i < BLOCK_PAGES; i++) {
			new[i].phys_addr = (n << BLOCK_SHIFT) + ptoa(i);
			new[i].md.pat_mode = VM_MEMATTR_WRITE_BACK;
			new[i].oflags = VPO_UNMANAGED;
		}
		if (!__sync_bool_compare_and_swap(slot, NULL, new))
			ak_free(new);
	}
	return *slot;
}
vm_page_t PHYS_TO_VM_PAGE(vm_paddr_t physical)
{
	struct vm_page *block = page_block(physical, false);
	if (block == NULL && ak_ram(physical) != NULL)
		block = page_block(physical, true);
	return block != NULL ? &block[atop(physical) % BLOCK_PAGES] : NULL;
}
int vm_phys_fictitious_reg_range(vm_paddr_t start, vm_paddr_t end, vm_memattr_t attr)
{
	for (vm_paddr_t at = start; at < end; at += PAGE_SIZE) {
		struct vm_page *block = page_block(at, true);
		if (block == NULL)
			return ENOMEM;
		struct vm_page *page = &block[atop(at) % BLOCK_PAGES];
		page->md.pat_mode = attr;
		page->flags = PG_FICTITIOUS;
		page->ref_count = 1;
	}
	return 0;
}
void vm_phys_fictitious_unreg_range(vm_paddr_t start, vm_paddr_t end) {}

struct page *linux_alloc_pages(gfp_t flags, unsigned order)
{
	uint64_t at;
	size_t pages = 1ul << order;
	if (pages > BLOCK_PAGES || !take_run(pages, pages, flags & GFP_DMA32 ? UINT32_MAX : -1ul, &at))
		return NULL;
	struct page *page = PHYS_TO_VM_PAGE(at);
	if (page == NULL) {
		ak_pages_free(pages, AK_PAGES_RUN, &at);
		return NULL;
	}
	for (size_t i = 0; i < pages; i++) {
		page[i].ref_count = 1;
		page[i].md.pat_mode = VM_MEMATTR_WRITE_BACK;
	}
	return page;
}
void linux_free_pages(struct page *page, unsigned order)
{
	for (size_t i = 0; i < 1ul << order; i++) {
		uint64_t at = page[i].phys_addr;
		if (atomic_fetchadd_int(&page[i].ref_count, -1) == 1 && (page[i].flags & PG_FICTITIOUS) == 0)
			ak_pages_free(1, AK_PAGES_RUN, &at);
	}
}
void linux_release_pages(release_pages_arg arg, int count)
{
	for (int i = 0; i < count; i++)
		linux_free_pages(arg.pages[i], 0);
}
void *linux_page_address(const struct page *page) { return ak_ram(page->phys_addr); }
vm_offset_t linux_alloc_kmem(gfp_t flags, unsigned order)
{
	struct page *page = linux_alloc_pages(flags, order);
	return page != NULL ? (vm_offset_t)linux_page_address(page) : 0;
}
void linux_free_kmem(vm_offset_t address, unsigned order)
{
	linux_free_pages(PHYS_TO_VM_PAGE(ak_physical((void *)address)), order);
}

/* Shared memory: pages that appear on first use. There is no swap space, they
 * stay until the owner gives them up. */
struct shared {
	struct vm_object object;
	struct sx lock;
	size_t count;
	struct page *pages[];
};
struct linux_file *linux_shmem_file_setup(const char *name, loff_t bytes, unsigned long flags)
{
	if (bytes < 0)
		return ERR_PTR(-EINVAL);
	size_t count = howmany((size_t)bytes, PAGE_SIZE);
	struct linux_file *file = kzalloc(sizeof(*file), GFP_KERNEL);
	struct shared *s = malloc(sizeof(*s) + count * sizeof(s->pages[0]), M_TEMP, M_NOWAIT);
	if (file == NULL || s == NULL) {
		kfree(file);
		free(s, M_TEMP);
		return ERR_PTR(-ENOMEM);
	}
	memset(s, 0, sizeof(*s) + count * sizeof(s->pages[0]));
	s->object.type = OBJT_SWAP;
	s->object.size = s->count = count;
	sx_init(&s->lock, "shared memory");
	file->f_count = 1;
	file->f_shmem = &s->object;
	return file;
}
struct linux_file *linux_shmem_file_setup_with_mnt(struct vfsmount *mount, const char *name,
    loff_t bytes, unsigned long flags)
{
	return linux_shmem_file_setup(name, bytes, flags);
}
/* The caller gets a reference of its own. */
struct page *linux_shmem_read_mapping_page_gfp(vm_object_t object, int index, gfp_t flags)
{
	struct shared *s = (struct shared *)object;
	if (index < 0 || (size_t)index >= s->count)
		return ERR_PTR(-EINVAL);
	sx_xlock(&s->lock);
	struct page *page = s->pages[index];
	if (page == NULL) {
		page = linux_alloc_pages(flags, 0);
		if (page != NULL) {
			memset(linux_page_address(page), 0, PAGE_SIZE);
			s->pages[index] = page;
		}
	}
	if (page != NULL)
		atomic_add_int(&page->ref_count, 1);
	sx_xunlock(&s->lock);
	return page != NULL ? page : ERR_PTR(-ENOMEM);
}
void linux_shmem_truncate_range(vm_object_t object, loff_t from, loff_t to)
{
	struct shared *s = (struct shared *)object;
	size_t first = howmany((uint64_t)from, PAGE_SIZE);
	size_t end = to == -1 ? s->count : MIN(s->count, ((uint64_t)to + 1) / PAGE_SIZE);
	sx_xlock(&s->lock);
	for (size_t i = first; i < end; i++) {
		if (s->pages[i] != NULL)
			linux_free_pages(s->pages[i], 0);
		s->pages[i] = NULL;
	}
	sx_xunlock(&s->lock);
}
void vm_object_deallocate(vm_object_t object)
{
	/* Only shared memory makes objects. */
	if (object == NULL)
		return;
	linux_shmem_truncate_range(object, 0, -1);
	sx_destroy(&((struct shared *)object)->lock);
	free(object, M_TEMP);
}
void swap_pager_status(int *total, int *used) { *total = *used = 0; }

void vm_page_dirty_KBI(vm_page_t page) {}
void vm_page_reference(vm_page_t page) {}
/* Drivers lock a page only to mark it as written, which has no effect here. */
int vm_page_tryxbusy(vm_page_t page) { return 0; }
void vm_page_xunbusy_hard(vm_page_t page) {}
void vm_wait(vm_object_t object) { ak_sleep_us(10000); }

static void write_back(const void *p, size_t bytes)
{
	const char *end = (const char *)p + bytes;
	for (const char *at = p; at < end; at += CACHE_LINE_SIZE)
		clflush((u_long)at);
	mb();
}
/* The permanent mapping of RAM stays cached. It is only clean from here on,
 * which is enough as long as nobody uses it while the page is not cached. */
void pmap_page_set_memattr(vm_page_t page, vm_memattr_t attr)
{
	void *p = ak_ram(page->phys_addr);
	if (attr != page->md.pat_mode && p != NULL)
		write_back(p, PAGE_SIZE);
	page->md.pat_mode = attr;
}
int lkpi_set_pages_attr(struct page *page, int count, vm_memattr_t attr)
{
	for (int i = 0; i < count; i++)
		pmap_page_set_memattr(&page[i], attr);
	return 0;
}
int pmap_change_attr(void *p, vm_size_t bytes, int attr)
{
	for (vm_size_t i = 0; i < bytes; i += PAGE_SIZE) {
		struct page *page = PHYS_TO_VM_PAGE(ak_physical((char *)p + i));
		if (page != NULL)
			pmap_page_set_memattr(page, attr);
	}
	return 0;
}
void pmap_invalidate_cache(void) { wbinvd(); }
void pmap_zero_page(vm_page_t page) { memset(linux_page_address(page), 0, PAGE_SIZE); }
void pmap_copy_page(vm_page_t from, vm_page_t to)
{
	memcpy(linux_page_address(to), linux_page_address(from), PAGE_SIZE);
}
vm_paddr_t pmap_kextract(vm_offset_t address) { return ak_physical((void *)address); }

int lkpi_arch_phys_wc_add(unsigned long base, unsigned long bytes) { return 0; }
void lkpi_arch_phys_wc_del(int reg) {}

struct kva_layout_s kva_layout;
long physmem;
vm_paddr_t dmaplimit;

void si_meminfo(struct sysinfo *si)
{
	uint64_t total, unused;
	ak_memory(&total, &unused);
	*si = (struct sysinfo){ .totalram = atop(total), .freeram = atop(unused), .mem_unit = PAGE_SIZE };
}

/* ---- device addresses ---- */

int linux_dma_tag_init(struct device *dev, u64 mask) { return 0; }
int linux_dma_tag_init_coherent(struct device *dev, u64 mask) { return 0; }
void *linux_dma_alloc_coherent(struct device *dev, size_t bytes, dma_addr_t *address, gfp_t flags)
{
	size_t whole = PAGE_ALIGN(bytes);
	void *p = take_pages(whole, -1ul, whole <= 4 << 20 ? PAGE_SIZE << get_order(whole) : PAGE_SIZE);
	*address = p != NULL ? ak_physical(p) : 0;
	return p;
}
void kmem_free(void *p, vm_size_t bytes) { free(p, M_TEMP); }
dma_addr_t lkpi_dma_map_phys(struct device *dev, vm_paddr_t at, size_t bytes,
    enum dma_data_direction direction, unsigned long attrs)
{
	return at;
}
dma_addr_t linux_dma_map_phys(struct device *dev, vm_paddr_t at, size_t bytes) { return at; }
void lkpi_dma_unmap(struct device *dev, dma_addr_t at, size_t bytes,
    enum dma_data_direction direction, unsigned long attrs) {}
void linux_dma_unmap(struct device *dev, dma_addr_t at, size_t bytes) {}
int linux_dma_map_sg_attrs(struct device *dev, struct scatterlist *list, int count,
    enum dma_data_direction direction, unsigned long attrs)
{
	struct scatterlist *sg;
	int i;
	for_each_sg(list, sg, count, i) {
		sg_dma_address(sg) = sg_phys(sg);
		sg_dma_len(sg) = sg->length;
	}
	return count;
}
void linux_dma_unmap_sg_attrs(struct device *dev, struct scatterlist *list, int count,
    enum dma_data_direction direction, unsigned long attrs) {}

/* ---- plain memory ---- */

#undef memcpy
#undef memmove
#undef memset
#undef memcmp
void *memcpy(void *to, const void *from, size_t n)
{
	void *at = to;
	__asm __volatile("rep movsb" : "+D"(at), "+S"(from), "+c"(n) : : "memory");
	return to;
}
void *memmove(void *to, const void *from, size_t n)
{
	if ((uintptr_t)to - (uintptr_t)from >= n)
		return memcpy(to, from, n);
	char *d = (char *)to + n - 1;
	const char *s = (const char *)from + n - 1;
	__asm __volatile("std; rep movsb; cld" : "+D"(d), "+S"(s), "+c"(n) : : "memory", "cc");
	return to;
}
void *memset(void *to, int c, size_t n)
{
	void *at = to;
	__asm __volatile("rep stosb" : "+D"(at), "+c"(n) : "a"(c) : "memory");
	return to;
}
int memcmp(const void *a, const void *b, size_t n)
{
	const unsigned char *x = a, *y = b;
	for (; n != 0; n--, x++, y++) {
		if (*x != *y)
			return *x - *y;
	}
	return 0;
}

void memory_start(void)
{
	uint64_t total, unused;
	ak_memory(&total, &unused);
	physmem = atop(total);
	kva_layout.dmap_low = (vm_offset_t)ak_ram(PAGE_SIZE) - PAGE_SIZE;
}
