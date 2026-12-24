/* SPDX-License-Identifier: MIT
 * Copies for the desktop with the engine that the driver moves buffers with. */
#include "amdgpu.h"
#include "amdgpu_job.h"
#include "amdgpu_object.h"
#include "amdgpu_ttm.h"
#include "desktop.h"

struct copies {
	struct amdgpu_device *adev;
	struct amdgpu_bo *source;
	u64 from, to;
	struct dma_fence *last;
};

/* The screen holds it as well, but lets go when the computer sleeps. The driver
 * would move it out of the card's memory then, and back to any other place. */
int card_hold_picture(struct drm_gem_object *picture, bool hold)
{
	struct amdgpu_bo *bo = gem_to_amdgpu_bo(picture);
	int error = amdgpu_bo_reserve(bo, true);
	if (error != 0)
		return error;
	if (hold)
		error = amdgpu_bo_pin(bo, amdgpu_mem_type_to_domain(bo->tbo.resource->mem_type));
	else
		amdgpu_bo_unpin(bo);
	amdgpu_bo_unreserve(bo);
	return error;
}

int card_copy_start(struct drm_gem_object *picture, struct drm_gem_object *source, void **state)
{
	struct amdgpu_bo *screen = gem_to_amdgpu_bo(picture), *bo = gem_to_amdgpu_bo(source);
	struct amdgpu_device *adev = amdgpu_ttm_adev(bo->tbo.bdev);
	if (!adev->mman.buffer_funcs_enabled)
		return -ENODEV;
	struct copies *c = kzalloc(sizeof(*c), GFP_KERNEL);
	if (c == NULL)
		return -ENOMEM;
	c->adev = adev;
	c->source = bo;
	int error = amdgpu_bo_reserve(screen, true);
	if (error == 0) {
		/* On the screen, so it is pinned in one piece. */
		error = screen->tbo.pin_count != 0 ? 0 : -EINVAL;
		if (error == 0)
			c->to = amdgpu_bo_gpu_offset(screen);
		amdgpu_bo_unreserve(screen);
	}
	if (error == 0)
		error = amdgpu_bo_reserve(bo, true);
	if (error == 0) {
		error = amdgpu_bo_pin(bo, AMDGPU_GEM_DOMAIN_GTT);
		if (error == 0) {
			error = amdgpu_ttm_alloc_gart(&bo->tbo);
			if (error == 0)
				c->from = amdgpu_bo_gpu_offset(bo);
			else
				amdgpu_bo_unpin(bo);
		}
		amdgpu_bo_unreserve(bo);
	}
	if (error != 0) {
		kfree(c);
		return error;
	}
	*state = c;
	return 0;
}

static int wait(struct copies *c)
{
	if (c->last == NULL)
		return 0;
	long left = dma_fence_wait_timeout(c->last, false, CARD_COPY_WAIT);
	if (left <= 0)
		return left == 0 ? -ETIMEDOUT : left;
	int error = c->last->error;
	dma_fence_put(c->last);
	c->last = NULL;
	return error;
}

int card_copy(void *state, const struct card_copy *r)
{
	struct copies *c = state;
	const struct amdgpu_buffer_funcs *f = c->adev->mman.buffer_funcs;
	bool whole = r->bytes == r->from_pitch && r->from_pitch == r->to_pitch;
	u64 bytes = whole ? (u64)r->bytes * r->rows : r->bytes;
	unsigned rows = whole ? 1 : r->rows, pieces = DIV_ROUND_UP_ULL(bytes, f->copy_max_bytes);
	unsigned words = ALIGN(rows * pieces * f->copy_num_dw, 8);
	struct amdgpu_job *job;
	if (!c->adev->mman.buffer_funcs_enabled)
		return -ENODEV;
	int error = amdgpu_job_alloc_with_ib(c->adev, &c->adev->mman.high_pr, AMDGPU_FENCE_OWNER_UNDEFINED,
	    words * 4, AMDGPU_IB_POOL_DELAYED, &job);
	if (error != 0)
		return error;
	for (unsigned row = 0; row < rows; row++)
		for (u64 done = 0; done < bytes; done += f->copy_max_bytes)
			amdgpu_emit_copy_buffer(c->adev, &job->ibs[0], c->from + r->from + (u64)row * r->from_pitch + done,
			    c->to + r->to + (u64)row * r->to_pitch + done, min_t(u64, bytes - done, f->copy_max_bytes), 0);
	amdgpu_ring_pad_ib(c->adev->mman.buffer_funcs_ring, &job->ibs[0]);
	c->last = amdgpu_job_submit(job);
	return wait(c);
}

int card_copy_stop(void *state)
{
	struct copies *c = state;
	if (wait(c) == -ETIMEDOUT)
		return -EBUSY;
	int error = amdgpu_bo_reserve(c->source, true);
	if (error != 0)
		return error;
	amdgpu_bo_unpin(c->source);
	amdgpu_bo_unreserve(c->source);
	kfree(c);
	return 0;
}
