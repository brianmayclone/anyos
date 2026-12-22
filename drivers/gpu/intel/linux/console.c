/* SPDX-License-Identifier: MIT
 * Takes the place of the driver's console for Linux and shows the first
 * picture instead, as amdgpu does. */
#include <drm/clients/drm_client_setup.h>
#include "i915_drv.h"
#include "intel_fbdev.h"

void intel_fbdev_setup(struct drm_i915_private *i915)
{
	if (HAS_DISPLAY(i915))
		drm_client_setup(&i915->drm, NULL);
}
void intel_fbdev_set_suspend(struct drm_device *dev, int state, bool synchronous) {}
struct intel_framebuffer *intel_fbdev_framebuffer(struct intel_fbdev *fbdev) { return NULL; }
