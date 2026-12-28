/* SPDX-License-Identifier: MIT
 * A Linux program that has a GeForce copy memory through /dev/dri with the calls
 * that Mesa's Vulkan driver NVK makes. No C library, so it runs in a bare guest. */
#include "linux_program.h"
#include <drm/drm.h>
#include <drm/nouveau_drm.h>

#define SIZE (4u << 20)
#define WORDS (SIZE / 4)
#define SECONDS 1000000000ull
#define COPY_CHANNEL 0x30 /* NOUVEAU_FIFO_ENGINE_CE */
enum { COMMANDS = 0x10000000, CARD = 0x20000000, HOST = 0x30000000, SECOND = 0x40000000 };

static int card;
static uint32_t channel;
static long request(unsigned long number, void *p) { return SYS(ioctl, card, number, p); }

struct buffer { uint32_t handle; uint32_t *p; };

static long place(const struct buffer *b, uint64_t address, uint32_t operation)
{
	struct drm_nouveau_vm_bind_op op = {.op = operation, .handle = b->handle, .addr = address, .range = SIZE};
	struct drm_nouveau_vm_bind bind = {.op_count = 1, .op_ptr = (uintptr_t)&op};
	if (operation == DRM_NOUVEAU_VM_BIND_OP_UNMAP)
		op.handle = 0;
	return request(DRM_IOCTL_NOUVEAU_VM_BIND, &bind);
}
static struct buffer create(uint32_t domain, uint64_t address)
{
	struct buffer b = {0};
	struct drm_nouveau_gem_new c = {.info = {.size = SIZE, .domain = domain | NOUVEAU_GEM_DOMAIN_MAPPABLE}, .align = 4096};
	if (OK("create buffer", request(DRM_IOCTL_NOUVEAU_GEM_NEW, &c)) < 0)
		finish();
	b.handle = c.info.handle;
	long p = map_file(SIZE, PROT_READ | PROT_WRITE, card, c.info.map_handle);
	if (check("map", FAILED(p) ? p : 0, !FAILED(p)) < 0)
		finish();
	b.p = (uint32_t *)p;
	OK("give it an address", place(&b, address, DRM_NOUVEAU_VM_BIND_OP_MAP));
	return b;
}

/* The structures of nouveau's object calls (nvif/ioctl.h), which its public
 * header leaves out. */
struct object_call {
	uint8_t version, type, pad[4], owner, route;
	uint64_t token, object;
	uint8_t new_version, new_pad[6], new_route;
	uint64_t new_token, new_object;
	uint32_t handle;
	int32_t class;
};
/* The copy engine has another number in each generation. */
static uint32_t find_engine(void)
{
	static const uint16_t classes[] = {0xc7b5, 0xc6b5, 0xc5b5, 0xc3b5, 0xc1b5, 0xc0b5, 0xb0b5, 0xa0b5};
	for (unsigned i = 0; i < sizeof(classes) / sizeof(*classes); i++) {
		struct object_call c = {.type = 2, .owner = 0xff, .route = 0xff, .token = channel,
			.new_object = 0x1000 + i, .handle = classes[i], .class = classes[i]};
		if (request(DRM_IOWR(DRM_COMMAND_BASE + DRM_NOUVEAU_NVIF, struct object_call), &c) >= 0)
			return classes[i];
	}
	return 0;
}
static void open_channel(void)
{
	struct drm_nouveau_vm_init space = {.kernel_managed_addr = 1ull << 38, .kernel_managed_size = 1ull << 38};
	OK("address space", request(DRM_IOCTL_NOUVEAU_VM_INIT, &space));
	struct drm_nouveau_channel_alloc c = {.fb_ctxdma_handle = ~0u, .tt_ctxdma_handle = COPY_CHANNEL};
	if (OK("channel", request(DRM_IOCTL_NOUVEAU_CHANNEL_ALLOC, &c)) < 0)
		finish();
	channel = c.channel;
}

/* Commands for the copy engine, here in subchannel 4. */
#define METHOD(at, words) (1u << 29 | (words) << 16 | 4 << 13 | (at) >> 2)
static int add_copy(uint32_t *p, int n, uint64_t from, uint64_t to, uint32_t bytes)
{
	const uint32_t words[] = {METHOD(0x400, 8), from >> 32, from, to >> 32, to, bytes, bytes, bytes, 1,
		/* without a pipeline, flush, both sides linear and virtual */
		METHOD(0x300, 1), 2 | 1 << 2 | 1 << 7 | 1 << 8};
	for (unsigned i = 0; i < sizeof(words) / 4; i++)
		p[n++] = words[i];
	return n;
}
/* Has the card carry out n words and waits. */
static void run(uint32_t n)
{
	struct drm_syncobj_create done = {0};
	OK("create a signal", request(DRM_IOCTL_SYNCOBJ_CREATE, &done));
	struct drm_nouveau_sync signal = {.flags = DRM_NOUVEAU_SYNC_SYNCOBJ, .handle = done.handle};
	struct drm_nouveau_exec_push push = {.va = COMMANDS, .va_len = n * 4};
	struct drm_nouveau_exec exec = {.channel = channel, .push_count = 1, .push_ptr = (uintptr_t)&push,
		.sig_count = 1, .sig_ptr = (uintptr_t)&signal};
	if (OK("run commands", request(DRM_IOCTL_NOUVEAU_EXEC, &exec)) >= 0) {
		struct { long s, ns; } now;
		SYS(clock_gettime, 1, &now, 0);
		struct drm_syncobj_wait wait = {.handles = (uintptr_t)&done.handle, .count_handles = 1,
			.timeout_nsec = (now.s + 5) * SECONDS + now.ns};
		if (OK("wait for the card", request(DRM_IOCTL_SYNCOBJ_WAIT, &wait)) < 0)
			finish();
	}
	struct drm_syncobj_destroy gone = {.handle = done.handle};
	request(DRM_IOCTL_SYNCOBJ_DESTROY, &gone);
}
static void fill(uint32_t *p, uint32_t factor)
{
	for (uint32_t i = 0; i < WORDS; i++)
		p[i] = i * factor + 1;
}
static long wrong(const uint32_t *p, uint32_t factor)
{
	long n = 0;
	for (uint32_t i = 0; i < WORDS; i++)
		n += p[i] != i * factor + 1;
	return n;
}

__attribute__((force_align_arg_pointer)) void _start(void)
{
	card = open_device("/dev/dri/renderD128");
	char name[16] = "";
	struct drm_version version = {.name = name, .name_len = sizeof(name) - 1};
	OK("version", request(DRM_IOCTL_VERSION, &version));
	check("driver is nouveau", version.version_major, name[0] == 'n' && name[6] == 'u' && name[7] == 0);
	struct drm_nouveau_getparam chip = {.param = NOUVEAU_GETPARAM_CHIPSET_ID};
	OK("ask for the chip", request(DRM_IOCTL_NOUVEAU_GETPARAM, &chip));
	say("chip", chip.value);

	open_channel();
	uint32_t engine = find_engine();
	if (check("copy engine", engine, engine != 0) == 0)
		finish();

	struct buffer commands = create(NOUVEAU_GEM_DOMAIN_GART, COMMANDS);
	struct buffer on_card = create(NOUVEAU_GEM_DOMAIN_VRAM, CARD);
	struct buffer host = create(NOUVEAU_GEM_DOMAIN_GART, HOST);
	struct buffer second = create(NOUVEAU_GEM_DOMAIN_VRAM, SECOND);
	long r;

	/* The computer's memory to the card, on to a second buffer, and back. */
	commands.p[0] = METHOD(0, 1);
	commands.p[1] = engine;
	for (uint32_t turn = 0; turn < 2; turn++) {
		uint32_t factor = 2654435761u + 2 * turn;
		fill(host.p, factor);
		run(add_copy(commands.p, 2, HOST, CARD, SIZE));
		r = wrong(on_card.p, factor);
		check("wrong words on the card", r, r == 0);
		fill(host.p, 0);
		int n = add_copy(commands.p, 2, CARD, SECOND, SIZE);
		run(add_copy(commands.p, n, SECOND, HOST, SIZE));
		r = wrong(host.p, factor);
		check("wrong words back in the computer", r, r == 0);
	}

	/* Crooked places and sizes, and nothing beside them. */
	for (uint32_t i = 0; i < WORDS; i++)
		on_card.p[i] = 0;
	run(add_copy(commands.p, 2, HOST + 4092, CARD + 8188, 8200));
	r = 0;
	for (uint32_t i = 0; i < WORDS; i++)
		r += on_card.p[i] != (i >= 2047 && i < 2047 + 2050 ? host.p[i - 2047 + 1023] : 0);
	check("wrong words around a small copy", r, r == 0);

	/* The same address with another buffer behind it. */
	OK("take the address away", place(&on_card, CARD, DRM_NOUVEAU_VM_BIND_OP_UNMAP));
	OK("take the address away", place(&second, SECOND, DRM_NOUVEAU_VM_BIND_OP_UNMAP));
	OK("give it to another", place(&second, CARD, DRM_NOUVEAU_VM_BIND_OP_MAP));
	on_card.p[5000] = 7;
	fill(host.p, 12345);
	run(add_copy(commands.p, 2, HOST, CARD, SIZE));
	check("the old buffer", on_card.p[5000], on_card.p[5000] == 7);
	r = wrong(second.p, 12345);
	check("wrong words in the new one", r, r == 0);
	say("finished", 0);
	finish();
}
