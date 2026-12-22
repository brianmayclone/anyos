/* SPDX-License-Identifier: MIT
 * Stands in for shared parts of the Linux graphics code whose licence is only
 * the GPL and which anyOS therefore leaves out: copying the picture back to
 * memory (writeback), copy protection (HDCP) and a list of notebook panels
 * with special brightness limits. The small functions that connect buffer
 * objects with the memory manager are written anew. */
#include <drm/drm_connector.h>
#include <drm/drm_device.h>
#include <drm/drm_file.h>
#include <drm/drm_gem.h>
#include <drm/drm_gem_ttm_helper.h>
#include <drm/drm_print.h>
#include <drm/drm_utils.h>
#include <drm/drm_writeback.h>
#include <drm/display/drm_hdcp_helper.h>
#include <drm/ttm/ttm_bo.h>

static struct ttm_buffer_object *buffer(struct drm_gem_object *gem)
{
	return container_of(gem, struct ttm_buffer_object, base);
}
int drm_gem_ttm_vmap(struct drm_gem_object *gem, struct iosys_map *map)
{
	return ttm_bo_vmap(buffer(gem), map);
}
void drm_gem_ttm_vunmap(struct drm_gem_object *gem, struct iosys_map *map)
{
	ttm_bo_vunmap(buffer(gem), map);
}
/* The mapping holds a reference to the buffer, the one of the caller ends. */
int drm_gem_ttm_mmap(struct drm_gem_object *gem, struct vm_area_struct *vma)
{
	int error = ttm_bo_mmap_obj(vma, buffer(gem));
	if (error == 0)
		drm_gem_object_put(gem);
	return error;
}

int drm_get_panel_min_brightness_quirk(const struct drm_edid *edid) { return -ENODATA; }

int drm_connector_attach_content_protection_property(struct drm_connector *connector, bool type)
{
	return -EOPNOTSUPP;
}
int drm_hdcp_check_ksvs_revoked(struct drm_device *dev, u8 *ksvs, u32 count) { return 0; }
void drm_hdcp_update_content_protection(struct drm_connector *connector, u64 value) {}

int drm_writeback_connector_init(struct drm_device *dev, struct drm_writeback_connector *connector,
    const struct drm_connector_funcs *funcs, const struct drm_encoder_helper_funcs *helpers,
    const u32 *formats, int count, u32 crtcs)
{
	return -EOPNOTSUPP;
}
/* Without such a connector there are no jobs. */
int drm_writeback_set_fb(struct drm_connector_state *state, struct drm_framebuffer *fb) { return -EOPNOTSUPP; }
int drm_writeback_prepare_job(struct drm_writeback_job *job) { return -EOPNOTSUPP; }
void drm_writeback_queue_job(struct drm_writeback_connector *connector, struct drm_connector_state *state) {}
void drm_writeback_cleanup_job(struct drm_writeback_job *job) {}
void drm_writeback_signal_completion(struct drm_writeback_connector *connector, int status) {}
struct dma_fence *drm_writeback_get_out_fence(struct drm_writeback_connector *connector) { return NULL; }
