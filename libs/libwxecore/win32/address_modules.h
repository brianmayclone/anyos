// SPDX-License-Identifier: MIT
// KernelBase and its synchronization contract share a provider. Keep
// kernel32's image handle for callers that inspect the PE headers.
static const u32 kernelbase_module = 8;
static const char kernelbase_path[] = "C:\\Windows\\SysWOW64\\KernelBase.dll";

static int address_wait(const char *name) {
    return U(name) > 65535 && (equals(name, "WaitOnAddress") || equals(name, "WakeByAddressSingle") ||
                               equals(name, "WakeByAddressAll"));
}

static int starts(const char *, const char *);
// Restrict the fibers contract to the revisions implemented here.
static int unknown_fibers(const char *name) {
    return starts(name, "api-ms-win-core-fibers-l1-1-") && !equals(name, "api-ms-win-core-fibers-l1-1-0.dll") &&
           !equals(name, "api-ms-win-core-fibers-l1-1-1.dll") && !equals(name, "api-ms-win-core-fibers-l1-1-2.dll");
}
