/* SPDX-License-Identifier: MIT
 * A Linux program that keeps the copy engine of the desktop busy, then uses
 * addresses that lead nowhere, and then hangs both engines. After each of that it
 * has to work again. */
#include "amd_program.h"

enum { NOWHERE = 0x50000000, ROUNDS = 400 };

/* Copies there and back on both engines at once. Returns wrong words. */
static long round_trip(const struct buffer *b, uint32_t factor)
{
	const struct buffer *host = &b[2];
	for (uint32_t i = 0; i < WORDS; i += 512)
		host->p[i] = i * factor;
	int n = add_copy(b[0].p, 0, HOST, CARD, SIZE);
	n = add_fill(b[0].p, n, HOST, 0x12345678, SIZE);
	int64_t number = submit(&b[0], add_copy(b[0].p, n, CARD, HOST, SIZE), b, 3, 0);
	if (number < 0)
		return number;
	long r = wait_for(number, 0, 8);
	if (r != 0)
		return r < 0 ? r : -1000;
	for (uint32_t i = 0; i < WORDS; i += 512)
		r += host->p[i] != i * factor;
	return r;
}

__attribute__((force_align_arg_pointer)) void _start(void)
{
	card = open_device("/dev/dri/renderD128");
	if (OK("context", new_context()) < 0)
		finish();
	struct buffer commands = create(AMDGPU_GEM_DOMAIN_GTT, 0, COMMANDS);
	struct buffer on_card = create(AMDGPU_GEM_DOMAIN_VRAM, AMDGPU_GEM_CREATE_CPU_ACCESS_REQUIRED, CARD);
	struct buffer host = create(AMDGPU_GEM_DOMAIN_GTT, 0, HOST);
	const struct buffer list[] = {commands, on_card, host};
	long r = 0;

	say("load", 0);
	for (uint32_t i = 0; i < ROUNDS && r == 0; i++)
		r = round_trip(list, 2654435761u + 2 * i);
	check("wrong words under load", r, r == 0);

	/* Nothing arrives, nothing else suffers, and the work ends. */
	say("nowhere", 0);
	for (int i = 0; i < 20 && failures == 0; i++) {
		int n = add_fill(commands.p, 0, NOWHERE, 5, 65536);
		n = add_copy(commands.p, n, NOWHERE, HOST, 4096);
		r = wait_for(submit(&commands, add_fill(commands.p, n, HOST + 4096, 77, 4096), list, 3, 0), 0, 8);
		check("result of addresses that lead nowhere", r, r == 0);
		check("the work after them", host.p[1024], host.p[1024] == 77);
	}
	r = round_trip(list, 99991);
	check("wrong words after them", r, r == 0);

	/* It waits for a word that nobody writes. */
	say("hang", 0);
	host.p[0] = 0;
	uint32_t never[] = {8 | 3u << 28 | 1u << 31, HOST, 0, 1, ~0u, 0xfff << 16 | 10};
	for (int i = 0; i < 6; i++)
		commands.p[i] = never[i];
	/* The driver picks a free engine for each, so this hangs both, and with
	 * them the one of the desktop. */
	uint32_t contexts[2];
	int64_t numbers[2];
	for (int i = 0; i < 2; i++) {
		OK("context", new_context());
		contexts[i] = context;
		OK("run commands that hang", numbers[i] = submit(&commands, 6, list, 3, 0));
	}
	for (int i = 0; i < 2; i++) {
		context = contexts[i];
		r = wait_for(numbers[i], 0, 40);
		check("result of the hang", r, r < 0);
	}
	OK("another context", new_context());
	for (uint32_t i = 0; i < 20 && failures == 0; i++) {
		r = round_trip(list, 7919 + 2 * i);
		check("wrong words after the hang", r, r == 0);
	}
	finish();
}
