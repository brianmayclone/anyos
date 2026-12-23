/* SPDX-License-Identifier: MIT
 * What FreeBSD's drm_gem_framebuffer_helper.c offers. The header from Linux
 * has no licence text and is left out. */
#pragma once
#include <drm/drm_framebuffer.h>
#include <drm/drm_gem.h>
struct drm_mode_fb_cmd2;
struct drm_gem_object *drm_gem_fb_get_obj(struct drm_framebuffer *, unsigned int plane);
void drm_gem_fb_destroy(struct drm_framebuffer *);
int drm_gem_fb_create_handle(struct drm_framebuffer *, struct drm_file *, unsigned int *handle);
int drm_gem_fb_init_with_funcs(struct drm_device *, struct drm_framebuffer *, struct drm_file *,
    const struct drm_mode_fb_cmd2 *, const struct drm_framebuffer_funcs *);
