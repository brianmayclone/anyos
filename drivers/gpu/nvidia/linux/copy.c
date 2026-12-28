/* SPDX-License-Identifier: MIT
 * Nouveau desktop copy support for nouveau.mod (build_drm_module.py --driver nouveau).
 * Copies for the desktop with the engine that the driver moves buffers with. The
 * commands are those of nouveau_boa0b5.c. */
#include "nouveau_bo.h"
#include "nouveau_chan.h"
#include "nouveau_dma.h"
#include "nouveau_drv.h"
#include "nouveau_fence.h"
#include "nouveau_gem.h"
#include "nouveau_mem.h"
#include "nouveau_ttm.h"
#include <nvif/push906f.h>
#include <nvhw/class/cla0b5.h>
#include "desktop.h"

struct copies {
	struct nouveau_drm *drm;
	struct nouveau_bo *source;
	struct nvif_vma from, to;
	struct nouveau_fence *last;
};

static uint32_t domain(struct nouveau_bo *bo)
{
	return bo->bo.resource->mem_type == TTM_PL_VRAM ? NOUVEAU_GEM_DOMAIN_VRAM : NOUVEAU_GEM_DOMAIN_GART;
}

/* The screen holds it as well, but lets go when the computer sleeps. The driver
 * would move it out of the card's memory then, and back to any other place. */
int card_hold_picture(struct drm_gem_object *picture, bool hold)
{
	struct nouveau_bo *bo = nouveau_gem_object(picture);
	int error = ttm_bo_reserve(&bo->bo, false, false, NULL);
	if (error != 0)
		return error;
	if (hold)
		error = nouveau_bo_pin_locked(bo, domain(bo), false);
	else
		nouveau_bo_unpin_locked(bo);
	ttm_bo_unreserve(&bo->bo);
	return error;
}

/* A second address for a pinned buffer, for the driver's own channel. */
static int map(struct nouveau_drm *drm, struct nouveau_bo *bo, struct nvif_vma *at)
{
	struct nvif_vmm *vmm = &drm->client.vmm.vmm;
	struct nouveau_mem *mem = nouveau_mem(bo->bo.resource);
	int error = nvif_vmm_get(vmm, LAZY, false, mem->mem.page, 0, mem->mem.size, at);
	if (error != 0)
		return error;
	error = nouveau_mem_map(mem, vmm, at);
	if (error != 0)
		nvif_vmm_put(vmm, at);
	return error;
}

/* The target is pinned already. */
static int start(struct nouveau_bo *screen, struct nouveau_bo *bo, uint32_t where, struct copies **state)
{
	struct nouveau_drm *drm = nouveau_bdev(bo->bo.bdev);
	/* All cards since 2012 take the commands below. */
	if (drm->ttm.move != nve0_bo_move_copy)
		return -ENODEV;
	struct copies *c = kzalloc(sizeof(*c), GFP_KERNEL);
	if (c == NULL)
		return -ENOMEM;
	c->drm = drm;
	c->source = bo;
	int error = ttm_bo_reserve(&screen->bo, false, false, NULL);
	if (error == 0) {
		error = screen->bo.pin_count != 0 ? map(drm, screen, &c->to) : -EINVAL;
		ttm_bo_unreserve(&screen->bo);
	}
	if (error == 0) {
		error = nouveau_bo_pin(bo, where, false);
		if (error == 0) {
			error = map(drm, bo, &c->from);
			if (error != 0)
				nouveau_bo_unpin(bo);
		}
		if (error != 0)
			nvif_vmm_put(&drm->client.vmm.vmm, &c->to);
	}
	if (error != 0) {
		kfree(c);
		return error;
	}
	*state = c;
	return 0;
}

int card_copy_start(struct drm_gem_object *picture, struct drm_gem_object *source, void **state)
{
	return start(nouveau_gem_object(picture), nouveau_gem_object(source), NOUVEAU_GEM_DOMAIN_GART,
	    (struct copies **)state);
}

static int wait(struct copies *c)
{
	if (c->last == NULL)
		return 0;
	long left = dma_fence_wait_timeout(&c->last->base, false, CARD_COPY_WAIT);
	if (left <= 0)
		return left == 0 ? -ETIMEDOUT : left;
	int error = c->last->base.error;
	nouveau_fence_unref(&c->last);
	return error;
}

static int write_copy(struct nvif_push *push, u64 from, u64 to, const struct card_copy *r)
{
	int error = PUSH_WAIT(push, 10);
	if (error != 0)
		return error;
	PUSH_MTHD(push, NVA0B5, OFFSET_IN_UPPER,
		  NVVAL(NVA0B5, OFFSET_IN_UPPER, UPPER, upper_32_bits(from)),
				OFFSET_IN_LOWER, lower_32_bits(from),
				OFFSET_OUT_UPPER,
		  NVVAL(NVA0B5, OFFSET_OUT_UPPER, UPPER, upper_32_bits(to)),
				OFFSET_OUT_LOWER, lower_32_bits(to),
				PITCH_IN, r->from_pitch,
				PITCH_OUT, r->to_pitch,
				LINE_LENGTH_IN, r->bytes,
				LINE_COUNT, r->rows);
	PUSH_IMMD(push, NVA0B5, LAUNCH_DMA,
		  NVDEF(NVA0B5, LAUNCH_DMA, DATA_TRANSFER_TYPE, NON_PIPELINED) |
		  NVDEF(NVA0B5, LAUNCH_DMA, FLUSH_ENABLE, TRUE) |
		  NVDEF(NVA0B5, LAUNCH_DMA, SEMAPHORE_TYPE, NONE) |
		  NVDEF(NVA0B5, LAUNCH_DMA, INTERRUPT_TYPE, NONE) |
		  NVDEF(NVA0B5, LAUNCH_DMA, SRC_MEMORY_LAYOUT, PITCH) |
		  NVDEF(NVA0B5, LAUNCH_DMA, DST_MEMORY_LAYOUT, PITCH) |
		  NVDEF(NVA0B5, LAUNCH_DMA, MULTI_LINE_ENABLE, TRUE) |
		  NVDEF(NVA0B5, LAUNCH_DMA, REMAP_ENABLE, FALSE) |
		  NVDEF(NVA0B5, LAUNCH_DMA, BYPASS_L2, USE_PTE_SETTING) |
		  NVDEF(NVA0B5, LAUNCH_DMA, SRC_TYPE, VIRTUAL) |
		  NVDEF(NVA0B5, LAUNCH_DMA, DST_TYPE, VIRTUAL));
	return 0;
}

int card_copy(void *state, const struct card_copy *r)
{
	struct copies *c = state;
	struct nouveau_channel *channel = c->drm->ttm.chan;
	if (c->last != NULL) /* the one before hangs */
		return -EBUSY;
	mutex_lock(&channel->cli->mutex);
	int error = write_copy(&channel->chan.push, c->from.addr + r->from, c->to.addr + r->to, r);
	if (error == 0)
		error = nouveau_fence_new(&c->last, channel);
	mutex_unlock(&channel->cli->mutex);
	return error != 0 ? error : wait(c);
}

int card_copy_stop(void *state)
{
	struct copies *c = state;
	if (wait(c) == -ETIMEDOUT)
		return -EBUSY;
	struct nvif_vmm *vmm = &c->drm->client.vmm.vmm;
	nvif_vmm_put(vmm, &c->from);
	nvif_vmm_put(vmm, &c->to);
	int error = nouveau_bo_unpin(c->source);
	kfree(c);
	return error;
}

/* From the computer's memory to the card and back to another place there, before
 * anybody else uses the card. The log tells whether every word arrived. */
#define TEST_BYTES (4u << 20)
#define TEST_WORDS (TEST_BYTES / 4)
static int move(struct nouveau_bo *from, struct nouveau_bo *to, uint32_t where)
{
	const struct card_copy all = { .from_pitch = 4096, .to_pitch = 4096, .bytes = 4096, .rows = TEST_BYTES / 4096 };
	struct copies *c;
	int error = start(to, from, where, &c);
	if (error != 0)
		return error;
	error = card_copy(c, &all);
	int stopped = card_copy_stop(c);
	return error != 0 ? error : stopped;
}
void nouveau_test_copies(struct nouveau_drm *drm)
{
	static const uint32_t places[3] = { NOUVEAU_GEM_DOMAIN_GART, NOUVEAU_GEM_DOMAIN_VRAM, NOUVEAU_GEM_DOMAIN_GART };
	struct nouveau_bo *bo[3] = {};
	bool pinned[3] = {}, mapped[3] = {};
	int error = 0;
	for (int i = 0; i < 3 && error == 0; i++) {
		error = nouveau_bo_new(&drm->client, TEST_BYTES, 0, places[i], 0, 0, NULL, NULL, &bo[i]);
		if (error == 0)
			error = nouveau_bo_pin(bo[i], places[i], false);
		pinned[i] = error == 0;
		if (error == 0 && i != 1) {
			error = nouveau_bo_map(bo[i]);
			mapped[i] = error == 0;
		}
	}
	for (u32 i = 0; error == 0 && i < TEST_WORDS; i++) {
		nouveau_bo_wr32(bo[0], i, i * 2654435761u + 1);
		nouveau_bo_wr32(bo[2], i, 0);
	}
	u64 begin = ktime_get_ns();
	if (error == 0)
		error = move(bo[0], bo[1], places[0]);
	u64 there = ktime_get_ns();
	if (error == 0)
		error = move(bo[1], bo[2], places[1]);
	u64 back = ktime_get_ns();
	u32 wrong = 0;
	for (u32 i = 0; error == 0 && i < TEST_WORDS; i++)
		wrong += nouveau_bo_rd32(bo[2], i) != i * 2654435761u + 1;
	printf("copy engine: result %d, %u of %u words wrong, to the card in %llu us, back in %llu us\n", error,
	    wrong, TEST_WORDS, (there - begin) / 1000, (back - there) / 1000);
	if (error == -EBUSY || error == -ETIMEDOUT)
		return; /* the card may still write there */
	for (int i = 0; i < 3; i++) {
		if (mapped[i])
			nouveau_bo_unmap(bo[i]);
		if (pinned[i])
			nouveau_bo_unpin(bo[i]);
		if (bo[i] != NULL)
			nouveau_bo_fini(bo[i]);
	}
}
