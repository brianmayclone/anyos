/* SPDX-License-Identifier: MIT
 * Takes the place of the driver's console for Linux. Fills and copies memory
 * with the copy engine, then shows the first picture, as amdgpu does. */
#include <drm/clients/drm_client_setup.h>
#include "gem/i915_gem_internal.h"
#include "i915_gem_ww.h"
#include "gt/intel_gt.h"
#include "gt/intel_migrate.h"
#include "i915_drv.h"
#include "i915_request.h"
#include "intel_fbdev.h"

#define TEST_BYTES (4u << 20)
#define TEST_VALUE 0x5AC3F00Du

/* Fills from, or copies from to to, and waits. */
static int blit(struct intel_gt *gt, struct drm_i915_gem_object *from, struct drm_i915_gem_object *to)
{
	struct i915_gem_ww_ctx ww;
	struct i915_request *rq = NULL;
	int error;

	for_i915_gem_ww(&ww, error, true) {
		error = i915_gem_object_lock(from, &ww);
		if (error == 0 && to != NULL)
			error = i915_gem_object_lock(to, &ww);
		if (error != 0)
			continue;
		if (to == NULL)
			error = intel_migrate_clear(&gt->migrate, &ww, NULL, from->mm.pages->sgl,
			    from->pat_index, false, TEST_VALUE, &rq);
		else
			error = intel_migrate_copy(&gt->migrate, &ww, NULL, from->mm.pages->sgl,
			    from->pat_index, false, to->mm.pages->sgl, to->pat_index, false, &rq);
		if (rq != NULL) {
			if (error == 0 && i915_request_wait(rq, 0, 2 * HZ) < 0)
				error = -ETIME;
			i915_request_put(rq);
			rq = NULL;
		}
	}
	return error;
}
static void test_copy_engine(struct intel_gt *gt)
{
	struct drm_i915_gem_object *object[2] = {};
	u32 *map[2] = {};
	int error = 0;

	for (int i = 0; i < 2 && error == 0; i++) {
		object[i] = i915_gem_object_create_internal(gt->i915, TEST_BYTES);
		if (IS_ERR(object[i])) {
			error = PTR_ERR(object[i]);
			object[i] = NULL;
			break;
		}
		map[i] = i915_gem_object_pin_map_unlocked(object[i],
		    intel_gt_coherent_map_type(gt, object[i], true));
		if (IS_ERR(map[i])) {
			error = PTR_ERR(map[i]);
			map[i] = NULL;
		} else {
			memset(map[i], 0, TEST_BYTES);
			i915_gem_object_flush_map(object[i]);
		}
	}
	u64 start = ktime_get_ns(), filled = 0, copied = 0;
	if (error == 0)
		error = blit(gt, object[0], NULL);
	filled = ktime_get_ns();
	if (error == 0) {
		map[0][12345] = 1; /* shows that the copy is one of this buffer */
		i915_gem_object_flush_map(object[0]);
		error = blit(gt, object[0], object[1]);
	}
	copied = ktime_get_ns();
	u32 wrong = 0;
	for (u32 i = 0; error == 0 && i < TEST_BYTES / 4; i++)
		wrong += map[1][i] != (i == 12345 ? 1 : TEST_VALUE);
	printf("copy engine: result %d, %u of %u words wrong, filled in %llu us, copied in %llu us\n", error,
	    wrong, TEST_BYTES / 4, (filled - start) / 1000, (copied - filled) / 1000);
	for (int i = 0; i < 2; i++) {
		if (map[i] != NULL)
			i915_gem_object_unpin_map(object[i]);
		if (object[i] != NULL)
			i915_gem_object_put(object[i]);
	}
}

void intel_fbdev_setup(struct drm_i915_private *i915)
{
	if (!intel_gt_is_wedged(to_gt(i915)))
		test_copy_engine(to_gt(i915));
	if (HAS_DISPLAY(i915))
		drm_client_setup(&i915->drm, NULL);
}
void intel_fbdev_set_suspend(struct drm_device *dev, int state, bool synchronous) {}
struct intel_framebuffer *intel_fbdev_framebuffer(struct intel_fbdev *fbdev) { return NULL; }
