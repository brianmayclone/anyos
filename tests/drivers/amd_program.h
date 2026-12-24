/* SPDX-License-Identifier: MIT
 * What the test programs for a Radeon share: buffers, and work for its copy engines. */
#pragma once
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
/* Hands n words to the card. Returns the number to wait for, or an error. */
static int64_t submit(const struct buffer *commands, int n, const struct buffer *list, int count, uint32_t engine)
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
	long r = request(DRM_IOCTL_AMDGPU_CS, &cs);
	return r < 0 ? r : (int64_t)cs.out.handle;
}
/* 0 finished, 1 still busy, or the error of the work */
static long wait_for(int64_t number, uint32_t engine, int seconds)
{
	struct { long s, ns; } now;
	SYS(clock_gettime, 1, &now, 0);
	union drm_amdgpu_wait_cs wait = {.in = {.handle = number, .timeout = (now.s + seconds) * SECONDS,
		.ip_type = AMDGPU_HW_IP_DMA, .ring = engine, .ctx_id = context}};
	long r = request(DRM_IOCTL_AMDGPU_WAIT_CS, &wait);
	return r < 0 ? r : (long)wait.out.status;
}
static long new_context(void)
{
	union drm_amdgpu_ctx c = {.in = {.op = AMDGPU_CTX_OP_ALLOC_CTX}};
	long r = request(DRM_IOCTL_AMDGPU_CTX, &c);
	context = c.out.alloc.ctx_id;
	return r;
}
