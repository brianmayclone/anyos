/* SPDX-License-Identifier: MIT
 * Declarations of devices.c under the name that the drivers include. */
#pragma once
#include <sys/param.h>
#include <sys/bus.h>
#include <sys/malloc.h>
#include <linux/types.h>

#define DRM_DEV_UID UID_ROOT
#define DRM_DEV_GID GID_VIDEO
#define DRM_DEV_MODE (S_IRUSR | S_IWUSR | S_IRGRP | S_IWGRP)
#define EREMOTEIO EIO /* FreeBSD has no such number */
#define KTR_DRM KTR_DEV

struct device;
struct drm_device;
struct drm_minor;

MALLOC_DECLARE(DRM_MEM_DRIVER);
int drm_dev_alias(struct device *dev, struct drm_minor *minor, const char *pattern);
void drm_dev_alias_free(struct drm_minor *minor);
int register_fictitious_range(struct drm_device *drm, vm_paddr_t base, size_t bytes);
void unregister_fictitious_range(struct drm_device *drm, vm_paddr_t base, size_t bytes);
void cancel_reset_debug_log(void);
