/* SPDX-License-Identifier: MIT
 * Memory the firmware set aside for Intel graphics. The driver expects to find
 * its place and size before it starts. Both are in the configuration space of
 * the graphics device, at places that depend on the generation. */
#include <linux/pci.h>
#include <linux/kernel.h>
#include <drm/intel/pciids.h>

#undef MB
#define MB (1ull << 20)
#define CONTROL 0x50
#define BASE 0x5c	/* 32 bits, up to Gen10 */
#define BASE_64 0xc0	/* from Gen11 on */

vm_paddr_t intel_graphics_stolen_base;
vm_paddr_t intel_graphics_stolen_size;

enum layout { OLD = 1, GEN6, GEN8, CHERRY, GEN9, GEN11 };
#define ID(id, layout) { id, layout }
static const struct { u16 device; u16 layout; } chips[] = {
	INTEL_SNB_IDS(ID, GEN6), INTEL_IVB_IDS(ID, GEN6), INTEL_HSW_IDS(ID, GEN6), INTEL_VLV_IDS(ID, GEN6),
	INTEL_BDW_IDS(ID, GEN8), INTEL_CHV_IDS(ID, CHERRY),
	INTEL_SKL_IDS(ID, GEN9), INTEL_BXT_IDS(ID, GEN9), INTEL_GLK_IDS(ID, GEN9), INTEL_KBL_IDS(ID, GEN9),
	INTEL_CFL_IDS(ID, GEN9), INTEL_WHL_IDS(ID, GEN9), INTEL_CML_IDS(ID, GEN9), INTEL_CNL_IDS(ID, GEN9),
	INTEL_ICL_IDS(ID, GEN11), INTEL_EHL_IDS(ID, GEN11), INTEL_JSL_IDS(ID, GEN11), INTEL_TGL_IDS(ID, GEN11),
	INTEL_RKL_IDS(ID, GEN11), INTEL_ADLS_IDS(ID, GEN11), INTEL_ADLP_IDS(ID, GEN11), INTEL_ADLN_IDS(ID, GEN11),
	INTEL_RPLS_IDS(ID, GEN11), INTEL_RPLU_IDS(ID, GEN11), INTEL_RPLP_IDS(ID, GEN11),
};

static u64 stolen_bytes(int layout, u16 control)
{
	unsigned int n = control >> 8;

	switch (layout) {
	case GEN6:
		return (control >> 3 & 0x1f) * 32 * MB;
	case GEN8:
		return n * 32 * MB;
	case CHERRY:
		n = control >> 3 & 0x1f;
		return n < 0x11 ? n * 32 * MB : n < 0x17 ? (n - 0x11) * 4 * MB + 8 * MB : (n - 0x17) * 4 * MB + 36 * MB;
	default:
		return n < 0xf0 ? n * 32 * MB : (n - 0xf0) * 4 * MB + 4 * MB;
	}
}

static void find_stolen(void *arg)
{
	struct pci_dev *pdev = pci_get_domain_bus_and_slot(0, 0, PCI_DEVFN(2, 0));
	u32 low, high = 0;
	u16 control;
	int i;

	for (i = 0; pdev != NULL && pdev->vendor == PCI_VENDOR_ID_INTEL && i < ARRAY_SIZE(chips); i++) {
		if (chips[i].device != pdev->device)
			continue;
		pci_read_config_word(pdev, CONTROL, &control);
		if (chips[i].layout == GEN11)
			pci_read_config_dword(pdev, BASE_64 + 4, &high);
		pci_read_config_dword(pdev, chips[i].layout == GEN11 ? BASE_64 : BASE, &low);
		intel_graphics_stolen_size = stolen_bytes(chips[i].layout, control);
		if (intel_graphics_stolen_size != 0)
			intel_graphics_stolen_base = (u64)high << 32 | (low & 0xfff00000);
		break;
	}
	pci_dev_put(pdev);
}
SYSINIT(find_stolen, SI_SUB_KLD, SI_ORDER_ANY, find_stolen, NULL);
