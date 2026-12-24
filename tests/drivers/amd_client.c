/* SPDX-License-Identifier: MIT
 * A Linux program that has a Radeon copy and fill memory through /dev/dri the
 * way OpenGL and Vulkan drivers do. No C library, so it runs in a bare guest. */
#include "amd_program.h"

/* Has the card carry out n words and waits. */
static void run(const struct buffer *commands, int n, const struct buffer *list, int count, uint32_t engine)
{
	int64_t number = submit(commands, n, list, count, engine);
	if (OK("run commands", number) < 0)
		return;
	long r = wait_for(number, engine, 5);
	check("still busy", r, r == 0);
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

	if (OK("context", new_context()) < 0)
		finish();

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
		new_context();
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
