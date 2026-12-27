/* SPDX-License-Identifier: MIT
 * Cards before Sandy Bridge have their page table in the chipset, behind a
 * driver of its own. anyOS has none, so i915 has to refuse those cards. */
#include "i915_drv.h"
#include "display/intel_acpi.h"
#include "soc/intel_gmch.h"
#include <drm/intel/intel-gtt.h>
#include <acpi/video.h>

int intel_gmch_probe(struct pci_dev *bridge, struct pci_dev *card, struct agp_bridge_data *agp)
{
	return 0; /* means no */
}

bool intel_gmch_enable_gtt(void)
{
	return false;
}

void intel_gmch_remove(void) {}
void intel_gmch_gtt_flush(void) {}
void intel_gmch_gtt_clear_range(unsigned int first, unsigned int count) {}
void intel_gmch_gtt_insert_page(dma_addr_t address, unsigned int entry, unsigned int flags) {}
void intel_gmch_gtt_insert_sg_entries(struct sg_table *pages, unsigned int entry, unsigned int flags) {}

void intel_gmch_gtt_get(u64 *total, phys_addr_t *base, resource_size_t *end)
{
	*total = *base = *end = 0;
}

/* Registers of the memory controller that the firmware left without an
 * address stay so. The driver only reads the speed of the memory there. */
void *bsd_intel_pci_bus_alloc_mem(device_t dev, int *rid, uintmax_t size, resource_size_t *start, resource_size_t *end)
{
	return NULL;
}

void bsd_intel_pci_bus_release_mem(device_t dev, int rid, void *memory) {}

void intel_acpi_video_register(struct intel_display *display)
{
	acpi_video_register();
}
