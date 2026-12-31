/* SPDX-License-Identifier: MIT */
#pragma once
#include "../../../../module/include/anyos_module.h"

const struct ak_pci *pci_function(void *device); /* drivers/linuxkpi/bus.c */

/* Called under pm.mutex after an existing sensor request. Never request a
 * sample here: even a runtime power check may be a stub on this platform. */
static inline void anyos_report_edge(struct amdgpu_device *adev,
    enum amd_pp_sensors sensor, int ret, const void *data, const uint32_t *size)
{
	if (ret || sensor != AMDGPU_PP_SENSOR_EDGE_TEMP || !data || !size ||
	    *size != sizeof(uint32_t) || !adev->pm.dpm_enabled ||
	    adev->in_suspend || adev->shutdown || !adev->pdev || amdgpu_in_reset(adev))
		return;

	uint32_t millidegrees;
	__builtin_memcpy(&millidegrees, data, sizeof(millidegrees));
	/* Some backends return zero for an unavailable reading. */
	if (!millidegrees || millidegrees > 150000)
		return;

	uint64_t now = ak_time_ns();
	if (now < adev->pm.anyos_next_edge_ns)
		return;
	const struct ak_pci *pci = pci_function(adev->pdev->dev.bsddev);
	if (!pci)
		return;
	adev->pm.anyos_next_edge_ns = now + 5000000000ULL;
	ak_gpu_temperature((pci->bus << 8) | (pci->slot << 3) | pci->function,
	    millidegrees / 100);
}
