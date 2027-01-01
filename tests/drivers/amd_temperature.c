/* SPDX-License-Identifier: MIT
 * Host model of the result from amdgpu_dpm_read_sensor. */
#include <assert.h>
#include <stdbool.h>
#include <stdio.h>
#include "../../drivers/module/include/anyos_module.h"

enum amd_pp_sensors {
	AMDGPU_PP_SENSOR_GPU_TEMP = 10,
	AMDGPU_PP_SENSOR_EDGE_TEMP = AMDGPU_PP_SENSOR_GPU_TEMP,
	AMDGPU_PP_SENSOR_HOTSPOT_TEMP,
	AMDGPU_PP_SENSOR_MEM_TEMP,
};

struct pci_dev {
	struct { void *bsddev; } dev;
};

struct amdgpu_device {
	struct pci_dev *pdev;
	bool shutdown, in_suspend, reset;
	struct {
		bool dpm_enabled;
		uint64_t anyos_next_edge_ns;
	} pm;
};

static int amdgpu_in_reset(struct amdgpu_device *adev)
{
	return adev->reset;
}

const struct ak_pci *pci_function(void *device)
{
	return device;
}

static uint64_t now;
uint64_t ak_time_ns(void)
{
	return now;
}

#include "../../drivers/gpu/amd/linux/include/anyos_temperature.h"

#if defined(TEST_THERMAL_INVENTORY)
/* Rust provides the module callback and reads the resulting inventory. */
void sample_card(uint8_t function, uint32_t value, uint64_t millis)
{
	static struct ak_pci pci[2];
	static struct pci_dev dev[2];
	static struct amdgpu_device cards[2];
	assert(function < 2);
	pci[function].vendor = 0x1002;
	pci[function].bus = 3;
	pci[function].function = function;
	dev[function].dev.bsddev = &pci[function];
	cards[function].pdev = &dev[function];
	cards[function].pm.dpm_enabled = true;
	now = millis * 1000000ULL;
	uint32_t size = sizeof(value);
	anyos_report_edge(&cards[function], AMDGPU_PP_SENSOR_EDGE_TEMP, 0, &value, &size);
}
#else
static unsigned reports;
static uint32_t last_pci;
static int32_t last_temp;

void ak_gpu_temperature(uint32_t pci, int32_t decicelsius)
{
	reports++;
	last_pci = pci;
	last_temp = decicelsius;
}

static void edge(struct amdgpu_device *adev, uint32_t value)
{
	uint32_t size = sizeof(value);
	anyos_report_edge(adev, AMDGPU_PP_SENSOR_GPU_TEMP, 0, &value, &size);
}

int main(void)
{
	struct ak_pci first = { .bus = 0xc3, .slot = 19, .function = 5, .vendor = 0x1002 };
	struct ak_pci second = { .bus = 2, .vendor = 0x1002 };
	struct pci_dev p = { .dev.bsddev = &first }, q = { .dev.bsddev = &second };
	struct amdgpu_device a = { .pdev = &p, .pm.dpm_enabled = true };
	struct amdgpu_device b = { .pdev = &q, .pm.dpm_enabled = true };
	uint32_t value = 61299, size = sizeof(value);
	const enum amd_pp_sensors sensor = AMDGPU_PP_SENSOR_EDGE_TEMP;

	anyos_report_edge(&a, AMDGPU_PP_SENSOR_HOTSPOT_TEMP, 0, &value, &size);
	anyos_report_edge(&a, AMDGPU_PP_SENSOR_MEM_TEMP, 0, &value, &size);
	anyos_report_edge(&a, sensor, -5, &value, &size);
	anyos_report_edge(&a, sensor, 0, NULL, &size);
	anyos_report_edge(&a, sensor, 0, &value, NULL);
	anyos_report_edge(&a, sensor, 0, &value, &(uint32_t){2});
	anyos_report_edge(&a, sensor, 0, &value, &(uint32_t){8});
	edge(&a, 0);
	edge(&a, UINT32_MAX);
	edge(&a, 150001);
	assert(reports == 0);

	a.pm.dpm_enabled = false;
	edge(&a, value);
	a.pm.dpm_enabled = true;
	a.shutdown = true;
	edge(&a, value);
	a.shutdown = false;
	a.in_suspend = true;
	edge(&a, value);
	a.in_suspend = false;
	a.reset = true;
	edge(&a, value);
	a.reset = false;
	a.pdev = NULL;
	edge(&a, value);
	a.pdev = &p;
	p.dev.bsddev = NULL;
	edge(&a, value);
	p.dev.bsddev = &first;
	assert(reports == 0);

	/* Invalid samples must leave the first reporting interval available. */
	edge(&a, value);
	assert(reports == 1 && last_pci == 0xc39d && last_temp == 612);
	now = 1000000000ULL;
	edge(&b, 150000);
	assert(reports == 2 && last_pci == 0x0200 && last_temp == 1500);
	now = 4999999999ULL;
	edge(&a, 75000);
	assert(reports == 2);
	now++;
	edge(&a, 1);
	assert(reports == 3 && last_pci == 0xc39d && last_temp == 0);
	edge(&b, 43000);
	assert(reports == 3);
	now = 6000000000ULL;
	edge(&b, 43000);
	assert(reports == 4 && last_pci == 0x0200 && last_temp == 430);
	puts("PASS AMD edge temperature filtering and per-card interval");
	return 0;
}
#endif
