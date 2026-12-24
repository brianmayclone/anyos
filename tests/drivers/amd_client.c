/* SPDX-License-Identifier: MIT
 * A Linux program that has a Radeon copy and fill memory through /dev/dri the
 * way OpenGL and Vulkan drivers do. No C library, so it runs in a bare guest. */
#include "linux_program.h"
#include <drm/drm.h>
#include <drm/amdgpu_drm.h>

#define SIZE (4u << 20)
#define WORDS (SIZE / 4)
#define SECONDS 1000000000ull
enum { COMMANDS = 0x10000000, CARD = 0x20000000, HOST = 0x30000000, SECOND = 0x40000000 };

static int card;
static uint32_t context;
static long request(unsigned long number, void *p) { return SYS(ioctl, card, number, p); }

struct buffer { uint32_t handle; uint64_t place; uint32_t *p; };

static long place(struct buffer *b, uint64_t address, uint32_t operation)
{
	struct drm_amdgpu_gem_va va = {.handle = b->handle, .operation = operation, .va_address = address,
		.flags = AMDGPU_VM_PAGE_READABLE | AMDGPU_VM_PAGE_WRITEABLE, .map_size = SIZE};
	return request(DRM_IOCTL_AMDGPU_GEM_VA, &va);
}
static struct buffer create(uint64_t domain, uint64_t flags, uint64_t address)
{
	struct buffer b = {.place = address};
	union drm_amdgpu_gem_create c = {.in = {.bo_size = SIZE, .alignment = 4096, .domains = domain, .domain_flags = flags}};
	if (OK("create buffer", request(DRM_IOCTL_AMDGPU_GEM_CREATE, &c)) < 0)
		finish();
	b.handle = c.out.handle;
	union drm_amdgpu_gem_mmap m = {.in = {.handle = b.handle}};
	OK("offset for mapping", request(DRM_IOCTL_AMDGPU_GEM_MMAP, &m));
	long p = map_file(SIZE, PROT_READ | PROT_WRITE, card, m.out.addr_ptr);
	check("map", FAILED(p) ? p : 0, !FAILED(p));
	if (FAILED(p))
		finish();
	b.p = (uint32_t *)p;
	OK("give it an address", place(&b, address, AMDGPU_VA_OP_MAP));
	return b;
}
static int add_copy(uint32_t *c, int n, uint64_t from, uint64_t to, uint32_t bytes)
{
	c[n++] = 1;
	c[n++] = bytes - 1;
	c[n++] = 0;
	c[n++] = from;
	c[n++] = from >> 32;
	c[n++] = to;
	c[n++] = to >> 32;
	return n;
}
static int add_fill(uint32_t *c, int n, uint64_t to, uint32_t word, uint32_t bytes)
{
	c[n++] = 2u << 30 | 11;
	c[n++] = to;
	c[n++] = to >> 32;
	c[n++] = word;
	c[n++] = bytes - 1;
	return n;
}
/* Has the card carry out n words and waits. */
static void run(const struct buffer *commands, int n, const struct buffer *list, int count, uint32_t engine)
{
	struct drm_amdgpu_bo_list_entry entries[4];
	for (int i = 0; i < count; i++)
		entries[i] = (struct drm_amdgpu_bo_list_entry){list[i].handle, 0};
	while (n % 8)
		commands->p[n++] = 0;
	struct drm_amdgpu_bo_list_in buffers = {.operation = ~0u, .list_handle = ~0u, .bo_number = count,
		.bo_info_size = sizeof(entries[0]), .bo_info_ptr = (uintptr_t)entries};
	struct drm_amdgpu_cs_chunk_ib ib = {.va_start = commands->place, .ib_bytes = n * 4,
		.ip_type = AMDGPU_HW_IP_DMA, .ring = engine};
	struct drm_amdgpu_cs_chunk chunks[] = {
		{AMDGPU_CHUNK_ID_BO_HANDLES, sizeof(buffers) / 4, (uintptr_t)&buffers},
		{AMDGPU_CHUNK_ID_IB, sizeof(ib) / 4, (uintptr_t)&ib},
	};
	uint64_t pointers[] = {(uintptr_t)&chunks[0], (uintptr_t)&chunks[1]};
	union drm_amdgpu_cs cs = {.in = {.ctx_id = context, .num_chunks = 2, .chunks = (uintptr_t)pointers}};
	if (OK("run commands", request(DRM_IOCTL_AMDGPU_CS, &cs)) < 0)
		return;
	struct { long s, ns; } now;
	SYS(clock_gettime, 1, &now, 0);
	union drm_amdgpu_wait_cs wait = {.in = {.handle = cs.out.handle, .timeout = (now.s + 5) * SECONDS,
		.ip_type = AMDGPU_HW_IP_DMA, .ring = engine, .ctx_id = context}};
	OK("wait", request(DRM_IOCTL_AMDGPU_WAIT_CS, &wait));
	check("still busy", wait.out.status, wait.out.status == 0);
}
static long wrong(const uint32_t *p, uint32_t factor)
{
	long n = 0;
	for (uint32_t i = 0; i < WORDS; i++)
		n += p[i] != i * factor;
	return n;
}

__attribute__((force_align_arg_pointer)) void _start(void)
{
	card = open_device("/dev/dri/renderD128");
	char name[16] = "";
	struct drm_version version = {.name = name, .name_len = sizeof(name) - 1};
	OK("version", request(DRM_IOCTL_VERSION, &version));
	check("driver is amdgpu", version.version_major, name[0] == 'a' && name[5] == 'u' && name[6] == 0);

	struct drm_amdgpu_info_hw_ip engines = {0};
	struct drm_amdgpu_info ask = {.return_pointer = (uintptr_t)&engines, .return_size = sizeof(engines),
		.query = AMDGPU_INFO_HW_IP_INFO, .query_hw_ip = {.type = AMDGPU_HW_IP_DMA}};
	OK("ask for the copy engines", request(DRM_IOCTL_AMDGPU_INFO, &ask));
	check("copy engines", engines.available_rings, engines.available_rings == 3);

	union drm_amdgpu_ctx c = {.in = {.op = AMDGPU_CTX_OP_ALLOC_CTX}};
	if (OK("context", request(DRM_IOCTL_AMDGPU_CTX, &c)) < 0)
		finish();
	context = c.out.alloc.ctx_id;

	struct buffer commands = create(AMDGPU_GEM_DOMAIN_GTT, 0, COMMANDS);
	struct buffer on_card = create(AMDGPU_GEM_DOMAIN_VRAM, AMDGPU_GEM_CREATE_CPU_ACCESS_REQUIRED, CARD);
	struct buffer host = create(AMDGPU_GEM_DOMAIN_GTT, 0, HOST);
	struct buffer second = create(AMDGPU_GEM_DOMAIN_VRAM,
		AMDGPU_GEM_CREATE_CPU_ACCESS_REQUIRED | AMDGPU_GEM_CREATE_VRAM_CLEARED, SECOND);
	const struct buffer list[] = {commands, on_card, host, second};
	long r = 0;
	for (uint32_t i = 0; i < WORDS; i++)
		r += second.p[i] != 0;
	check("words not cleared by the card", r, r == 0);

	/* The computer's memory to the card, on to a second buffer, and back. */
	for (uint32_t engine = 0; engine < 2; engine++) {
		uint32_t factor = 2654435761u + 2 * engine;
		for (uint32_t i = 0; i < WORDS; i++)
			host.p[i] = i * factor;
		run(&commands, add_copy(commands.p, 0, HOST, CARD, SIZE), list, 4, engine);
		r = wrong(on_card.p, factor);
		check("wrong words on the card", r, r == 0);
		run(&commands, add_fill(commands.p, 0, HOST, 0x12345678, SIZE), list, 4, engine);
		r = 0;
		for (uint32_t i = 0; i < WORDS; i++)
			r += host.p[i] != 0x12345678;
		check("wrong words after filling", r, r == 0);
		int n = add_copy(commands.p, 0, CARD, SECOND, SIZE);
		run(&commands, add_copy(commands.p, n, SECOND, HOST, SIZE), list, 4, engine);
		r = wrong(host.p, factor);
		check("wrong words back in the computer", r, r == 0);
	}

	/* Crooked places and sizes, and nothing beside them. */
	run(&commands, add_fill(commands.p, 0, CARD, 0, SIZE), list, 4, 0);
	run(&commands, add_copy(commands.p, 0, HOST + 4092, CARD + 8188, 8200), list, 4, 0);
	r = 0;
	for (uint32_t i = 0; i < WORDS; i++)
		r += on_card.p[i] != (i >= 2047 && i < 2047 + 2050 ? host.p[i - 2047 + 1023] : 0);
	check("wrong words around a small copy", r, r == 0);

	/* The same address with another buffer behind it. */
	OK("take the address away", place(&on_card, CARD, AMDGPU_VA_OP_UNMAP));
	OK("take the address away", place(&second, SECOND, AMDGPU_VA_OP_UNMAP));
	OK("give it to another", place(&second, CARD, AMDGPU_VA_OP_MAP));
	run(&commands, add_fill(commands.p, 0, CARD, 7, SIZE), list, 4, 0);
	r = on_card.p[5000] == 7;
	check("written to the old buffer", r, r == 0);
	r = 0;
	for (uint32_t i = 0; i < WORDS; i++)
		r += second.p[i] != 7;
	check("wrong words in the new one", r, r == 0);

	/* Another program has other addresses and does not reach these. */
	int status = -1, parent = card;
	uint32_t before = context;
	long child = SYS(fork, 0, 0, 0);
	if (child == 0) {
		card = SYS(open, "/dev/dri/renderD128", O_RDWR, 0);
		union drm_amdgpu_ctx own = {.in = {.op = AMDGPU_CTX_OP_ALLOC_CTX}};
		request(DRM_IOCTL_AMDGPU_CTX, &own);
		context = own.out.alloc.ctx_id;
		struct buffer orders = create(AMDGPU_GEM_DOMAIN_GTT, 0, COMMANDS);
		struct buffer mine = create(AMDGPU_GEM_DOMAIN_GTT, 0, CARD);
		const struct buffer both[] = {orders, mine};
		run(&orders, add_fill(orders.p, 0, CARD, 9, SIZE), both, 2, 0);
		SYS(exit_group, failures || mine.p[WORDS - 1] != 9, 0, 0);
	}
	OK("child", SYS(wait4, child, &status, 0));
	check("child's result", status, status == 0 && card == parent && context == before);
	check("the parent's memory", second.p[WORDS - 1], second.p[WORDS - 1] == 7);

	/* Again and again: more than the card has, if anything stays behind. */
	for (int i = 0; i < 150 && failures == 0; i++) {
		union drm_amdgpu_gem_create one = {.in = {.bo_size = SIZE, .alignment = 4096,
			.domains = AMDGPU_GEM_DOMAIN_VRAM, .domain_flags = AMDGPU_GEM_CREATE_VRAM_CLEARED}};
		r = request(DRM_IOCTL_AMDGPU_GEM_CREATE, &one);
		struct drm_gem_close gone = {.handle = one.out.handle};
		if (r < 0 || request(DRM_IOCTL_GEM_CLOSE, &gone) < 0)
			check("round", i, 0);
	}
	say("finished", 0);
	finish();
}
