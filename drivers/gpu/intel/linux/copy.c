/* SPDX-License-Identifier: MIT
 * Copies for the desktop with the copy engine of Gen8 to Gen12 graphics. */
#include "gem/i915_gem_domain.h"
#include "gem/i915_gem_object.h"
#include "gt/intel_context.h"
#include "gt/intel_engine_pm.h"
#include "gt/intel_gpu_commands.h"
#include "gt/intel_gt.h"
#include "gt/intel_ring.h"
#include "i915_drv.h"
#include "i915_request.h"
#include "i915_vma.h"
#include "desktop.h"

struct copies {
	struct intel_context *context;
	struct i915_vma *from, *to;
	struct i915_request *last;
};

static struct i915_vma *place(struct drm_i915_gem_object *object, struct i915_address_space *space)
{
	struct i915_vma *vma = i915_vma_instance(object, space, NULL);
	if (IS_ERR(vma))
		return vma;
	int error = i915_vma_pin(vma, 0, 0, i915_is_ggtt(space) ? PIN_GLOBAL : PIN_USER);
	return error != 0 ? ERR_PTR(error) : vma;
}
/* The picture is in the computer's memory, and its mapping holds it there. But a
 * screen can only show what does not wait in the processor's caches, and once the
 * copies have started that cannot change any more. So a picture that no screen
 * shows yet gets this now, for a monitor that is connected later. */
int card_hold_picture(struct drm_gem_object *picture, bool hold)
{
	if (!hold)
		return 0;
	struct drm_i915_gem_object *object = to_intel_bo(picture);
	int error = i915_gem_object_lock_interruptible(object, NULL);
	if (error != 0)
		return error;
	error = i915_gem_object_set_cache_level(object, HAS_WT(to_i915(picture->dev)) ? I915_CACHE_WT : I915_CACHE_NONE);
	i915_gem_object_unlock(object);
	return error;
}

int card_copy_start(struct drm_gem_object *picture, struct drm_gem_object *source, void **state)
{
	struct drm_i915_private *i915 = to_i915(source->dev);
	struct intel_engine_cs *engine = to_gt(i915)->engine[BCS0];
	/* The processor's caches have to be visible to the engine, and later
	 * generations have another command. */
	if (engine == NULL || GRAPHICS_VER(i915) < 8 || GRAPHICS_VER_FULL(i915) >= IP_VER(12, 50) || !HAS_LLC(i915))
		return -ENODEV;
	/* An engine that already failed at the start has no address space. */
	if (intel_gt_is_wedged(engine->gt))
		return -EIO;
	struct copies *c = kzalloc(sizeof(*c), GFP_KERNEL);
	if (c == NULL)
		return -ENOMEM;
	int error = 0;
	c->context = intel_context_create(engine);
	if (IS_ERR(c->context)) {
		error = PTR_ERR(c->context);
		goto no_context;
	}
	c->from = place(to_intel_bo(source), c->context->vm);
	if (IS_ERR(c->from)) {
		error = PTR_ERR(c->from);
		goto no_source;
	}
	c->to = place(to_intel_bo(picture), c->context->vm);
	if (IS_ERR(c->to)) {
		error = PTR_ERR(c->to);
		goto no_picture;
	}
	*state = c;
	return 0;
no_picture:
	i915_vma_unpin(c->from);
no_source:
	intel_context_put(c->context);
no_context:
	kfree(c);
	return error;
}

static int wait(struct copies *c)
{
	if (c->last == NULL)
		return 0;
	long left = i915_request_wait(c->last, 0, CARD_COPY_WAIT);
	if (left < 0)
		return left == -ETIME ? -ETIMEDOUT : left;
	int error = c->last->fence.error;
	i915_request_put(c->last);
	c->last = NULL;
	return error;
}

int card_copy(void *state, const struct card_copy *r)
{
	struct copies *c = state;
	/* The engine takes signed 16-bit pitches and sizes. */
	if (r->from_pitch > S16_MAX || r->to_pitch > S16_MAX || r->rows > S16_MAX || (r->from | r->to | r->bytes) & 3)
		return -EINVAL;
	struct i915_request *rq = intel_context_create_request(c->context);
	if (IS_ERR(rq))
		return PTR_ERR(rq);
	u64 from = i915_vma_offset(c->from) + r->from, to = i915_vma_offset(c->to) + r->to;
	u32 *cs = intel_ring_begin(rq, 10);
	int error = 0;
	if (IS_ERR(cs)) {
		error = PTR_ERR(cs);
		i915_request_set_error_once(rq, error);
	} else {
		*cs++ = XY_SRC_COPY_BLT_CMD | BLT_WRITE_RGBA | (10 - 2);
		*cs++ = BLT_DEPTH_32 | BLT_ROP_SRC_COPY | r->to_pitch;
		*cs++ = 0;
		*cs++ = r->rows << 16 | r->bytes / 4;
		*cs++ = lower_32_bits(to);
		*cs++ = upper_32_bits(to);
		*cs++ = 0;
		*cs++ = r->from_pitch;
		*cs++ = lower_32_bits(from);
		*cs++ = upper_32_bits(from);
		intel_ring_advance(rq, cs);
	}
	c->last = i915_request_get(rq);
	i915_request_add(rq);
	int waited = wait(c);
	return error != 0 ? error : waited;
}

int card_copy_stop(void *state)
{
	struct copies *c = state;
	if (wait(c) == -ETIMEDOUT)
		return -EBUSY;
	i915_vma_unpin(c->to);
	i915_vma_unpin(c->from);
	intel_context_put(c->context);
	kfree(c);
	return 0;
}
