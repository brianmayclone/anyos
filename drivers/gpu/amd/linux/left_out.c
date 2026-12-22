/* SPDX-License-Identifier: MIT
 * Stands in for the virtual display of amdgpu, whose licence is only the GPL. */
#include "amdgpu.h"
#include "amdgpu_vkms.h"

static int idle(struct amdgpu_ip_block *block) { return 0; }
static bool is_idle(void *handle) { return true; }
static int clocks(struct amdgpu_ip_block *block, enum amd_clockgating_state state) { return 0; }
static int power(struct amdgpu_ip_block *block, enum amd_powergating_state state) { return 0; }
static const struct amd_ip_funcs no_display = {
	.name = "no display",
	.early_init = idle,
	.sw_init = idle,
	.sw_fini = idle,
	.hw_init = idle,
	.hw_fini = idle,
	.suspend = idle,
	.resume = idle,
	.is_idle = is_idle,
	.set_clockgating_state = clocks,
	.set_powergating_state = power,
};
const struct amdgpu_ip_block_version amdgpu_vkms_ip_block = {
	.type = AMD_IP_BLOCK_TYPE_DCE,
	.major = 1,
	.funcs = &no_display,
};
