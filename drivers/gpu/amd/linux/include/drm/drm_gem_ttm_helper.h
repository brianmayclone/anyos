/* SPDX-License-Identifier: MIT */
#pragma once
#include <drm/drm_gem.h>
#include <drm/ttm/ttm_bo.h>
struct iosys_map;
int drm_gem_ttm_vmap(struct drm_gem_object *, struct iosys_map *);
void drm_gem_ttm_vunmap(struct drm_gem_object *, struct iosys_map *);
int drm_gem_ttm_mmap(struct drm_gem_object *, struct vm_area_struct *);
