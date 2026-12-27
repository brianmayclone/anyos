/* SPDX-License-Identifier: MIT
 * What the graphics core expects of the system around it: names for its
 * device files and the graphics memory as pages. */
#include <sys/param.h>
#include <sys/conf.h>
#include <sys/kernel.h>
#include <sys/malloc.h>
#include <sys/sysctl.h>
#include <linux/cdev.h>
#include <linux/device.h>
#undef cdev
#include <drm/drm_device.h>
#include <drm/drm_file.h>
#include <drm/drm_ioctl.h>
#include <drm/drm_os_freebsd.h>
#include <vm/vm.h>
#include <vm/vm_phys.h>

MALLOC_DEFINE(DRM_MEM_DRIVER, "drm_driver", "graphics driver");
SYSCTL_NODE(_hw, OID_AUTO, dri, CTLFLAG_RW, 0, "graphics");
SYSCTL_NODE(_dev, OID_AUTO, drm, CTLFLAG_RW, 0, "graphics");

/* The core registers its files by number. Programs look for /dev/dri/card0. */
int drm_dev_alias(struct device *dev, struct drm_minor *minor, const char *pattern)
{
	struct linux_cdev *file = linux_find_cdev("drm", DRM_MAJOR, minor->index);
	char name[32];
	int error;

	if (!file)
		return -ENXIO;
	file->cdev->si_drv2 = dev->parent->bsddev; /* make_dev_alias_p describes the card in /sys */
	snprintf(name, sizeof(name), "dri/%s", pattern);
	error = make_dev_alias_p(MAKEDEV_CHECKNAME, &minor->bsd_alias, file->cdev, name, minor->index);
	if (error) {
		minor->bsd_alias = NULL;
		return -error;
	}
	minor->bsd_device = file->cdev;
	return 0;
}

void drm_dev_alias_free(struct drm_minor *minor)
{
	if (minor && minor->bsd_alias) {
		destroy_dev(minor->bsd_alias);
		minor->bsd_alias = NULL;
	}
}

int register_fictitious_range(struct drm_device *drm, vm_paddr_t base, size_t bytes)
{
	int error = vm_phys_fictitious_reg_range(base, base + bytes, VM_MEMATTR_WRITE_COMBINING);

	drm->fictitious_range_registered = !error;
	return error;
}

void unregister_fictitious_range(struct drm_device *drm, vm_paddr_t base, size_t bytes)
{
	if (drm->fictitious_range_registered)
		vm_phys_fictitious_unreg_range(base, base + bytes);
	drm->fictitious_range_registered = false;
}

/* Debug messages stay as they were set. */
void cancel_reset_debug_log(void) {}
