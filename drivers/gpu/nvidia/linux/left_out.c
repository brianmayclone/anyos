/* SPDX-License-Identifier: MIT
 * Stubs linked into nouveau.mod by build_drm_module.py --driver nouveau.
 * What nouveau refers to and anyOS leaves out: displays of cards before 2006,
 * the graphics part of Tegra processors and sensors on an I2C bus. */
#include <sys/param.h>
#include <sys/sysctl.h>
#include <linux/dma-mapping.h>
#include "nouveau_drv.h"
#include "dispnv04/disp.h"
#include "dispnv04/hw.h"
#include <core/tegra.h>
#include <subdev/clk.h>
#include <subdev/instmem.h>
#include <subdev/ltc.h>
#include <subdev/volt.h>

SYSCTL_NODE(_hw, OID_AUTO, nouveau, CTLFLAG_RW | CTLFLAG_MPSAFE, 0, "nouveau parameters");

/* Only compared with, no bus uses it. */
const struct i2c_algorithm i2c_bit_algo;

int nv04_display_create(struct drm_device *dev) { return -ENODEV; }
int nv04_tv_identify(struct drm_device *dev, int bus) { return -ENODEV; }
void nv04_dfp_bind_head(struct drm_device *dev, struct dcb_output *output, int head, bool link) {}

int nvkm_device_tegra_new(const struct nvkm_device_tegra_func *func, struct platform_device *pdev,
    const char *config, const char *debug, struct nvkm_device **out)
{
	return -ENODEV;
}
#define NO_TEGRA(name, type)								\
	int name(struct nvkm_device *device, enum nvkm_subdev_type kind, int number,	\
	    struct type **out)								\
	{										\
		return -ENODEV;								\
	}
NO_TEGRA(gk20a_clk_new, nvkm_clk)
NO_TEGRA(gm20b_clk_new, nvkm_clk)
NO_TEGRA(gk20a_instmem_new, nvkm_instmem)
NO_TEGRA(gk20a_volt_new, nvkm_volt)
NO_TEGRA(gm20b_volt_new, nvkm_volt)
NO_TEGRA(gp10b_ltc_new, nvkm_ltc)

/* On a PC the card sees what the processor has written, and the reverse. */
void *linuxkpi_dma_alloc_noncoherent(struct device *dev, size_t bytes, dma_addr_t *address,
    enum dma_data_direction direction, gfp_t flags)
{
	return dma_alloc_coherent(dev, bytes, address, flags);
}
void linuxkpi_dma_free_noncoherent(struct device *dev, size_t bytes, void *p, dma_addr_t address,
    enum dma_data_direction direction)
{
	dma_free_coherent(dev, bytes, p, address);
}
void linuxkpi_dma_sync(struct device *dev, dma_addr_t address, size_t bytes, bus_dmasync_op_t op)
{
	mb();
}
