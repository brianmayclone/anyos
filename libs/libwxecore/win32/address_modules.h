// SPDX-License-Identifier: MIT
// KernelBase and its synchronization contract share a provider. Keep
// kernel32's image handle for callers that inspect the PE headers.
static const u32 kernelbase_module = 8;
static const char kernelbase_path[] = "C:\\Windows\\SysWOW64\\KernelBase.dll";

static int address_wait(const char *name) {
    return U(name) > 65535 && (equals(name, "WaitOnAddress") || equals(name, "WakeByAddressSingle") ||
                               equals(name, "WakeByAddressAll"));
}
